// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.ContentResolver
import android.content.Context
import android.content.SharedPreferences
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.res.ColorStateList
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import android.util.Log
import android.graphics.Typeface
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.method.LinkMovementMethod
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.text.util.Linkify
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.widget.SeekBar
import android.widget.FrameLayout
import android.widget.CheckBox
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.addCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.constraintlayout.widget.ConstraintLayout
import androidx.annotation.PluralsRes
import androidx.annotation.StringRes
import androidx.documentfile.provider.DocumentFile
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import com.sikkatu.sikkatucad.databinding.ActivityMainBinding
import androidx.core.view.doOnLayout
import androidx.core.view.updateLayoutParams
import androidx.core.widget.addTextChangedListener
import java.io.File
import org.json.JSONObject
import java.nio.charset.Charset
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.roundToInt
import kotlin.math.sin

class MainActivity : AppCompatActivity(), DxfCanvasView.Listener, DrawPanel.Callbacks, MeasureBar.Callbacks {

    private lateinit var binding: ActivityMainBinding
    private val parser by lazy { DocumentParser(this) }
    private val libraryStore by lazy { FileLibraryStore(this) }

    // The open drawing, its edits and the thread that works on it belong to [OpenDrawing]: this screen may be made anew
    // over them.
    private val worker get() = OpenDrawing.worker
    private var currentParsed by OpenDrawing::parsed
    private var currentUri by OpenDrawing::uri
    private var currentFileName by OpenDrawing::fileName
    private var currentPreviewDocument by OpenDrawing::document
    private var currentSession by OpenDrawing::session
    private var editor by OpenDrawing::editor
    private var dirty by OpenDrawing::dirty
    private var lastRev by OpenDrawing::lastRev
    private var ignoredSha by OpenDrawing::ignoredSha
    private var drawLayer by OpenDrawing::drawLayer
    private var sketchStorey by OpenDrawing::sketchStorey
    private var translationItems by OpenDrawing::translationItems
    private val translations get() = OpenDrawing.translations
    private var pendingExport by OpenDrawing::export
    private val layers get() = OpenDrawing.layers

    /** This screen as the owner of the drawing (see [OpenDrawing.owner]). */
    private var owner = 0

    /** The element a program asked to show (`show`): selected once the file is on the screen. */
    private var pendingSelect: String? = null
    /** What a `show` asked the 3D view to highlight or isolate; used when the file opens in the 3D viewer. */
    private var pendingFilter = ViewFilter.NONE

    /** The colours that a `show` asks for in the 3D viewer ([ShowRequest.look]). */
    private var pendingLook: String? = null
    private val inboxBadge by lazy { InboxBadge(this) }
    private var currentPanelTab = FilePanelTab.IMPORT
    private var lastSearchQuery = ""
    private var measureMode = MeasureMode.NONE
    private var areaAutoClose = true
    private var measureBar: MeasureBar? = null
    private var currentSelection: Picked? = null
    private var expandedHistoryContent: View? = null
    private val openDocument = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri?.let { importAndOpenUri(it, persistPermission = true) }
    }

    private val pickUnderlay = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> uri?.let { underlay.add(it) } }

    /** An answer of the worker, for this screen while it is there: a screen made anew over the same drawing draws its own. */
    private fun onScreen(block: () -> Unit) = runOnUiThread { if (!isDestroyed) block() }

    private val openDocumentTree = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        uri?.let {
            runCatching {
                contentResolver.takePersistableUriPermission(
                    it,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                )
            }
            libraryStore.setTreeRootUri(it)
            libraryStore.setBrowsePath(emptyList())
            currentPanelTab = FilePanelTab.ALL_FILES
            renderFilePanel()
        }
    }

    private val exportDocument = registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri ->
        val export = pendingExport
        pendingExport = null
        if (uri == null) {
            export?.discard()
            binding.statusText.text = getString(R.string.save_cancelled)
            tellEditsLost()
            return@registerForActivityResult
        }
        writing = true
        worker.execute {
            val done = runCatching {
                if (export == null) {
                    PendingExport.removeEmpty(this, uri)
                    error(getString(R.string.s0041))
                }
                export.writeTo(this, uri)
            }
            export?.discard()
            runOnUiThread {
                writing = false
                if (done.isSuccess) export?.holds?.let {
                    editsLost = false // if the edits of a process that is gone had no copy, they are in this file
                    heldByFile(it)
                }
                if (isDestroyed) return@runOnUiThread
                binding.statusText.text = done.fold(
                    { getString(R.string.s0039) },
                    { getString(R.string.s0040, it.message ?: getString(R.string.s0475)) },
                )
                tellEditsLost()
            }
        }
    }

    /** Hands [export] over to the person: the system asks where the file goes, [exportDocument] gets the answer. */
    private fun askWhere(export: PendingExport, name: String) {
        pendingExport = export
        exportDocument.launch(name)
    }

    /** The state of the drawing on the screen: an agent may have changed it since a file was written. */
    private fun shownRevision(): PendingExport.Revision? = currentSession?.let { PendingExport.Revision(it, lastRev) }

    /** Whether the drawing has edits that no file has. As long as it does, a copy of it is kept ([Backups]). */
    private fun edited(yes: Boolean) {
        dirty = yes
        // a drawing that the app made is written into its own file after every edit
        if (!yes) OpenDrawing.dropCopy() else if (ownDrawingFile() == null) OpenDrawing.keepCopy(this)
    }

    private var written = Written()

    /** A file of the person's holds the drawing in this state: saved, if it is the one on the screen. */
    private fun heldByFile(state: PendingExport.Revision?) {
        written.to(state ?: return)
        if (written.holds(shownRevision())) edited(false)
    }

    /** The file that the person has chosen a place for is being written. */
    private var writing = false

    /** The process was taken out of memory with edits that no file had, and no copy either: the person is told, once. */
    private var editsLost = false

    /** The process was taken out of memory with edits: the drawing comes back with them, if there is a copy. */
    private var editsAway = false

    companion object {
        /** Notes that were not finished, and that the person wants to be asked about another time. */
        private val notesForLater = HashSet<String>()

        /** Set (true) on an intent that opens one of the recent files: no new import, as the recent list opens them. */
        const val EXTRA_OPEN_STORED = "com.sikkatu.sikkatucad.OPEN_STORED"
        private const val PREFS_NAME = "cad_prefs"
        private const val KEY_LINE_WEIGHTS = "line_weights_on"
        private const val STATE_URI = "main.uri"
        private const val STATE_DIRTY = "main.dirty"
        private const val STATE_EXPORT = "main.export"

        /** The name of the files that wait for "Save as" of this screen (see [PendingExport]). */
        private const val EXPORT_NAME = "drawing"

        /** A `lastRev` that no drawing has: what is on the screen is not known to be the drawing as it is. */
        private const val NOT_SHOWN = -1L

        /** From the top of the canvas to a strip under the row of buttons that lies over the sheet, dp. */
        private const val UNDER_THE_ROW = 54
        /** "" = system default, "ru", "en", "zh", "es", "th" */
        fun savedLanguage(context: Context): String = AppLanguageContext.saved(context)
        private fun prefs(context: Context): SharedPreferences =
            context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    }
    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLanguageContext.wrap(newBase))
    }
    /** Interface language picker. */
    private fun showLanguageDialog() {
        // 1.3.5 (А5): the names of the languages each in its own words; the rest in the language of the interface and,
        // second, in English, so a person who switched to a language by mistake finds the way back
        val labels = arrayOf("English", "Русский", "中文", "Español (México)", "ไทย", AppLanguage.withEnglish(getString(R.string.lang_system), "System default"))
        val codes = arrayOf("en", "ru", "zh", "es", "th", "")
        val current = savedLanguage(this)
        val checked = codes.indexOf(current).coerceAtLeast(0)
        AlertDialog.Builder(this)
            .setTitle(AppLanguage.withEnglish(getString(R.string.lang_title), "Interface language"))
            .setSingleChoiceItems(CadUi.dialogChoices(this, labels.toList()), checked) { dialog, which ->
                val code = codes[which]
                dialog.dismiss()
                if (code != current) changeLanguage(code)
            }
            .setNegativeButton(AppLanguage.withEnglish(getString(R.string.lang_cancel), "Cancel"), null)
            .show()
    }

    /** The screen is made anew in the new language; the drawing with its edits stays open under it ([OpenDrawing]). */
    private fun changeLanguage(code: String) {
        AppLanguageContext.save(this, code)
        recreate()
    }

    /** This is a second main screen: it goes at once and has nothing of its own. */
    private var passing = false

    override fun onCreate(savedInstanceState: Bundle?) {
        installSplashScreen()
        super.onCreate(savedInstanceState)
        passing = savedInstanceState == null && MainScreens.passOn(this)
        if (passing) return
        binding = ActivityMainBinding.inflate(layoutInflater)
        setContentView(binding.root)
        libraryStore.pruneMissingManagedFiles()
        binding.dxfCanvasView.listener = this
        binding.dxfCanvasView.lineWeightsOn = prefs(this).getBoolean(KEY_LINE_WEIGHTS, true)

        binding.panelClose.setOnClickListener { hideSidePanel() }
        binding.sidePanel.setOnClickListener { /* consume panel clicks: browsing files should never close it */ }
        for (behind in listOf(binding.viewerHost, binding.emptyContent)) {
            behind.setOnClickListener { if (binding.sidePanel.visibility == View.VISIBLE) hideSidePanel() }
        }
        binding.viewerHost.addOnLayoutChangeListener { _, _, top, _, bottom, _, oldTop, _, oldBottom ->
            if (bottom - top != oldBottom - oldTop) binding.startPicture.post { fitStartPicture(bottom - top) }
        }
        binding.root.addOnLayoutChangeListener { _, left, _, right, _, oldLeft, _, oldRight, _ ->
            if (right - left != oldRight - oldLeft) binding.sidePanel.post { fitSidePanel(right - left) }
        }
        binding.dxfCanvasView.setOnTouchListener { _, event ->
            if (event.actionMasked == MotionEvent.ACTION_DOWN && binding.sidePanel.visibility == View.VISIBLE) {
                hideSidePanel()
            }
            false
        }
        binding.openButton.setOnClickListener { openDocument.launch(arrayOf("*/*")) }
        binding.btnOpen3d.setOnClickListener {
            val uri = currentUri
            val name = currentFileName
            if (uri != null && name != null && currentParsed != null) start3dViewer(uri, name)
        }
        binding.languageButton.setOnClickListener { showLanguageDialog() }
        binding.dxfCanvasView.scaleCorner = binding.scaleCorner
        CadUi.tip(binding.btnScaleCorner, getString(R.string.tip_scale_corner))
        binding.btnScaleCorner.setOnClickListener {
            ScaleCornerPrefs.set(this, !ScaleCornerPrefs.isOn(this))
            updateChips()
        }
        binding.btnUndo.setOnClickListener { stepOnSheet(R.string.ed_undo) { it.undo() } }
        binding.btnRedo.setOnClickListener { stepOnSheet(R.string.ed_redo) { it.redo() } }
        binding.autoDimensionChip.setOnClickListener {
            val doc = currentPreviewDocument
            if (doc == null) {
                binding.statusText.text = getString(R.string.s0045)
                return@setOnClickListener
            }
            val enabled = !binding.dxfCanvasView.isAutoDimensionEnabled()
            binding.dxfCanvasView.setAutoDimensionEnabled(enabled)
            updateChips()
            binding.statusText.text = if (enabled) {
                getString(R.string.s0046, binding.dxfCanvasView.autoDimensionSummary().orEmpty())
            } else {
                getString(R.string.s0047)
            }
        }
        binding.actionFile.setOnClickListener {
            currentPanelTab = FilePanelTab.IMPORT
            renderFilePanel()
        }
        binding.actionLayers.setOnClickListener { showLayerPanel() }
        binding.actionMeasure.setOnClickListener { showMeasurePanel() }
        binding.actionMeasure.setOnLongClickListener {
            showCadEditPanel()
            true
        }
        binding.actionTexts.setOnClickListener {
            if (currentUri != null) showTranslationPanel() else binding.statusText.text = getString(R.string.s0045)
        }
        binding.actionSettings.setOnClickListener { showSettingsPanel() }
        CadUi.tooltipsIn(binding.root)
        CadUi.tip(binding.btnUndo, getString(R.string.tip_undo))
        CadUi.tip(binding.btnRedo, getString(R.string.tip_redo))
        CadUi.tip(binding.actionFile, getString(R.string.tip_nav_files))
        CadUi.tip(binding.actionLayers, getString(R.string.tip_nav_view))
        CadUi.tip(binding.actionMeasure, getString(R.string.tip_nav_tools))
        CadUi.tip(binding.actionTexts, getString(R.string.tip_nav_texts))
        CadUi.tip(binding.actionSettings, getString(R.string.tip_nav_settings))
        updateBottomNavState(binding.actionFile)
        onBackPressedDispatcher.addCallback(this) {
            when {
                underlay.putBack != null -> underlay.putBack?.invoke()
                tools.isOn -> tools.back()
                binding.dxfCanvasView.isMoving -> endFingerMove()
                placeAsked != null -> noPlace()
                drawing != null -> onDrawCancel()
                measureMode != MeasureMode.NONE -> setMeasureMode(MeasureMode.NONE)
                binding.sidePanel.visibility == View.VISIBLE -> {
                    hideSidePanel()
                }
                currentParsed != null || currentPreviewDocument != null -> guardUnsaved { returnToHome() }
                else -> finish()
            }
        }

        takeDrawing(savedInstanceState)
        updateChips()
        ApiRuntime.resumeIfEnabled(this) // the HTTP server comes back if the user left it switched on
        ForegroundTracker.install(application) // tells the core the screen is on and takes the requests of `show`
        inboxBadge.attach(binding.topBar, binding.openButton) // the number of new files, in the header
        // the pictures of drawings that are gone, wherever these were deleted
        val kept = libraryStore.getRecentFiles().map { it.uri }.toSet()
        worker.execute { underlays.clean { uri -> uri in kept || Uri.parse(uri).let { it.scheme == "file" && File(it.path.orEmpty()).isFile } } }
    }

    // ---- the parts of this screen that live in files of their own

    private val sheetHost = object : SheetHost {
        override val screen get() = this@MainActivity
        override val canvas get() = binding.dxfCanvasView
        override val over get() = binding.viewerHost
        override val live get() = livePanel ?: LivePanel(screen, binding.viewerHost).also { livePanel = it }

        override fun panel(title: String, again: () -> Unit): SideColumn {
            showSidePanel(null, title)
            panelAgain = again
            return binding.sideContent.apply { removeAllViews() }
        }

        override fun closePanel() = hideSidePanel()

        override fun showPlace(area: RectBounds) {
            val covered = binding.sidePanel.takeIf { it.visibility == View.VISIBLE }?.width ?: 0
            val hides = covered > 0.7f * canvas.width
            if (hides) hideSidePanel()
            canvas.showArea(area, if (hides) 0 else covered)
        }

        override fun say(text: String) {
            binding.statusText.text = text
        }

        override fun <T> work(task: () -> T, then: (Result<T>) -> Unit) = worker.execute {
            val done = runCatching(task)
            onScreen { then(done) }
        }

        override fun ask(title: String, fields: List<FormField>, ok: String, onOk: (JSONObject) -> Unit) = askForm(title, fields, ok, onOk)

        override fun edit(label: String, select: Boolean, then: (JSONObject) -> Unit, what: (DrawingEditor) -> Result<JSONObject>) {
            var reply = JSONObject()
            runEdit(label, reselect = select, onDone = { then(reply) }) { ed -> what(ed).onSuccess { reply = it } }
        }

        override fun carry(handle: String, how: Carry) = startFingerMove(handle, how)
        override fun openAsObject(handle: String) = showObject(handle, asObject = true)
        override fun letGo() = this@MainActivity.letGo()

        override fun draw(kind: String, words: DrawWords, then: (List<Point2>?) -> Unit) = beginDrawing(kind, null, words, then)
        override fun askPlace(hint: String, then: (Point2?) -> Unit) = this@MainActivity.askPlace(hint, then)
        override fun modeChanged() {
            updateStepButtons()
            showScaleCorner()
        }

        override fun makeRoom() {
            stopDrawing()
            noPlace()
            setMeasureMode(MeasureMode.NONE)
            if (canvas.isMoving) endFingerMove()
            selectedHandle = null
            currentSelection = null
            canvas.clearSelection(notify = false)
            hideSidePanel()
        }

        override fun change(label: String, then: (JSONObject) -> Unit, failed: (String) -> Unit, what: (DrawingEditor) -> Result<JSONObject>) {
            var reply = JSONObject()
            runEdit(label, reselect = false, onDone = { then(reply) }, stay = true) { ed ->
                what(ed).onSuccess { reply = it }.onFailure { e -> onScreen { failed(DrawingEditor.message(e)) } }
            }
        }
    }

    // ---- the tools of the sheet

    private val tools: SheetTools by lazy { SheetTools(sheetHost) }
    private val textPanel: TextPanel by lazy { TextPanel(sheetHost) }
    private val blocksPanel: BlocksPanel by lazy {
        BlocksPanel(sheetHost, choose = { name -> chooseMany { it.take(add = false) { put("block", name) } } }, save = ::saveTable)
    }

    private val groupLook = object : GroupTool.GroupLook {
        override fun type(type: String) = typeLabel(type)
        override fun length(v: Double) = DrawingUnits.length(v, currentPreviewDocument?.units, say)
        override fun area(v: Double) = DrawingUnits.area(v, currentPreviewDocument?.units, say)
        override fun row(key: String, value: String): View = infoLine(key, value)
        override val layers get() = drawLayers().ifEmpty { listOf("0") }
        override fun askColor(then: (JSONObject) -> Unit) = ColorPicker.show(this@MainActivity, getString(R.string.ed_set_color), null) { then(it.params()) }
        override fun askLinetype(then: (String) -> Unit) = withLinetypes { entries -> LinetypePicker.show(this@MainActivity, getString(R.string.ed_set_linetype), "", entries, onPick = then) }
    }

    /** A tool of the sheet takes the finger; a drawing has to be open, and its model on the screen. */
    private fun openTool(make: (SheetTools) -> SheetTool) {
        when {
            editor == null -> binding.statusText.text = getString(R.string.ed_no_doc)
            sheet != null -> binding.statusText.text = getString(R.string.c30_view_only)
            else -> tools.open(make(tools))
        }
    }

    /** Many objects are chosen: [first] to begin with, or what [find] finds. */
    private fun chooseMany(first: List<String> = emptyList(), find: ((GroupTool) -> Unit)? = null) = openTool { t ->
        GroupTool(t, first, groupLook).also { tool -> find?.let { f -> binding.root.post { if (t.active === tool) f(tool) } } }
    }

    /** A finger rests on the sheet: the object under it is the first of many, and the same finger may go on with a frame. */
    override fun onCanvasHold(x: Double, y: Double, tolerance: Double) {
        if (editor == null || sheet != null || isSketch() || isBusy || tools.isOn) return
        val ed = editor ?: return
        binding.dxfCanvasView.performHapticFeedback(android.view.HapticFeedbackConstants.LONG_PRESS)
        val tool = GroupTool(tools, emptyList(), groupLook)
        tools.open(tool)
        tool.from(Point2(x, y))
        val hidden = layers.hidden
        worker.execute {
            val h = ed.pickAt(x, y, tolerance, hidden).getOrNull()?.optJSONArray("hits")?.optJSONObject(0)?.optString("h")
            onScreen { if (tools.active === tool && !h.isNullOrBlank()) tool.also(h) }
        }
    }

    /** A table on its way to a file, in the open format or in that of Excel. */
    private fun saveTable(name: String, table: Table.Sheet) {
        val formats = listOf(R.string.takeoff_format_ods to Table.Format.ODS, R.string.takeoff_format_xlsx to Table.Format.XLSX)
        AlertDialog.Builder(this)
            .setTitle(R.string.takeoff_save)
            .setAdapter(CadUi.dialogItems(this, formats.map { getString(it.first) })) { _, i ->
                val format = formats[i].second
                val bytes = java.io.ByteArrayOutputStream().also { format.write(listOf(table), it) }.toByteArray()
                export(bytes, "${(currentFileName ?: name).substringBeforeLast('.')}_$name.${format.extension}")
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private val underlays by lazy { UnderlayStore(File(filesDir, "underlays")) }
    private val underlay: UnderlayPanel by lazy { UnderlayPanel(sheetHost, underlays) { pickUnderlay.launch(arrayOf("image/*", "application/pdf")) } }
    private val rooms: RoomPanel by lazy { RoomPanel(sheetHost) { then -> askRoomName(left = {}, onPicked = then) } }
    private val answers: AnswerPanel by lazy { AnswerPanel(sheetHost, AnswerDrafts(File(filesDir, "answers")), ::sendAnswer, ::shareAnswer) }

    private val notes: NotesPanel by lazy {
        NotesPanel(
            sheetHost,
            open = { book, n -> startActivity(NoteActivity.open(this, book, n.guid)) },
            make = { book, at, on, shapes -> startActivity(NoteActivity.at(this, book, at, on, shapes)) },
            report = { makePdf(PlotAsk(sheets = emptyList(), notes = PlotAsk.Notes.ALL)) },
            share = ::shareNotes,
            turnTo = { name, then ->
                when {
                    name == sheet -> then()
                    name == null -> {
                        leaveSheet()
                        then()
                    }
                    else -> openSheet(name, then)
                }
            },
            tools = { tools },
        )
    }

    /** The notes of the open drawing, over its model or over the paper sheet that is shown; none when nothing is open. */
    private fun dressNotes() {
        val (session, uri, name) = Triple(currentSession, currentUri, currentFileName)
        val open = editor != null && session != null && uri != null && name != null
        if (!open) return notes.on(null, null)
        val book = NoteBook(session!!, NoteBook.fileOf(this, uri!!, name!!), ScaleBar.mmPerUnit(currentPreviewDocument?.units) ?: 1.0)
        worker.execute { NoteBook.tell(session, book.file) }
        notes.on(book, sheet)
    }

    /** What lies under and over the model of the open drawing: the picture of its storey, the answer to a sheet of Sikkatu. */
    private fun dressSheet(document: DxfDocument? = currentPreviewDocument) {
        underlay.on(currentUri?.toString().takeIf { document != null && editor != null }, sketchStorey, isSketch(), document?.units)
        answers.on(document)
    }

    /** The notes as a file for another program. */
    private fun shareNotes(book: NoteBook) = NotesOut.ask(this, worker, book, ::askWhere) { binding.statusText.text = DrawingEditor.message(it) }

    // ---- the drawing on paper

    /** What the person sees goes on paper: the model at a scale, or the sheets that the drawing has itself. */
    private fun printOut() {
        val ed = editor ?: run {
            binding.statusText.text = getString(R.string.ed_no_doc)
            return
        }
        worker.execute {
            val got = ed.plot(JSONObject().put("about", true)).map { PlotAbout(it) }
            onScreen {
                if (editor !== ed) return@onScreen
                got.onSuccess { about ->
                    val kept = PlotAsk.kept(this).copy(hidden = printedNot())
                    if (about.framed && sheet == null) return@onSuccess makePdf(PlotAsk(colors = PlotAsk.Colors.BLACK, hidden = kept.hidden))
                    val model = { openModel { openTool { PlotTool(it, kept, about, notes.notes.any { n -> n.sheet == null }) { ask -> makePdf(ask) } } } }
                    if (about.sheets.isEmpty()) return@onSuccess model()
                    // the sheet on the screen first, then all of them, then the model
                    val own = PlotAsk(colors = kept.colors, hidden = kept.hidden)
                    val names = listOfNotNull(sheet?.takeIf { it in about.sheets }) + about.sheets.filter { it != sheet }
                    val items = ArrayList<Pair<String, () -> Unit>>()
                    if (sheet == null) items += getString(R.string.pl_model) to model
                    if (names.size > 1) items += getString(R.string.pl_all_sheets, names.size) to { makePdf(own.copy(sheets = about.sheets)) }
                    names.forEach { n -> items += n to { makePdf(own.copy(sheets = listOf(n))) } }
                    if (sheet != null) items += getString(R.string.pl_model) to model
                    AlertDialog.Builder(this)
                        .setTitle(R.string.pl_what)
                        .setAdapter(CadUi.dialogItems(this, items.map { it.first })) { _, i -> items[i].second() }
                        .setNegativeButton(R.string.s0134, null)
                        .show()
                }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
            }
        }
    }

    /** The model is on the screen, and not one of the paper sheets; then [then]. */
    private fun openModel(then: () -> Unit) {
        if (sheet != null) leaveSheet()
        then()
    }

    /** The layers that are not seen on the screen, the other storeys of a house sketch among them. */
    private fun printedNot(): List<String> =
        (layers.hidden + if (isSketch()) HouseSketch.otherStoreys(currentPreviewDocument?.layers.orEmpty(), sketchStorey) else emptyList()).toList()

    private fun makePdf(ask: PlotAsk) {
        val id = currentSession ?: return
        val file = PdfActivity.fileOf(this, currentFileName.orEmpty(), ask)
        val any = notes.notes.isNotEmpty()
        binding.statusText.text = getString(R.string.pl_busy)
        worker.execute {
            val done = PdfActivity.write(this, id, ask, file)
            onScreen {
                done.onSuccess {
                    binding.statusText.text = getString(R.string.pl_open)
                    PdfActivity.start(this, file, id, ask, any)
                }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
            }
        }
    }

    /** The next touch of the sheet is not for the drawing: it is told to this. */
    private var placeAsked: ((Point2?) -> Unit)? = null
    private var placeStrip: View? = null

    private fun askPlace(hint: String, then: (Point2?) -> Unit) {
        noPlace()
        tools.close()
        setMeasureMode(MeasureMode.NONE)
        placeAsked = then
        placeStrip = CadUi.strip(binding.viewerHost, hint, getString(R.string.s0134), ButtonGlyphs.of(R.string.s0134), CadUi.Look.DANGER) { noPlace() }
        updateStepButtons()
    }

    /** The place that was asked for is [at], or the person does something else (null). */
    private fun noPlace(at: Point2? = null) {
        val then = placeAsked ?: return
        placeAsked = null
        placeStrip?.let { binding.viewerHost.removeView(it) }
        placeStrip = null
        updateStepButtons()
        then(at)
    }

    /**
     * What this screen starts with. A screen that takes the place of another ([state] is what that one wrote down) goes on
     * with the open drawing; the intent that opened its file long ago is not carried out again. When the process was gone
     * too, the file is read again; the edits that no file had are gone with the process ([editsLost]).
     */
    private fun takeDrawing(state: Bundle?) {
        owner = OpenDrawing.take()
        if (state != null && pendingExport == null) pendingExport = PendingExport.decode(state.getString(STATE_EXPORT))
        if (pendingExport == null) worker.execute { PendingExport.clean(this, EXPORT_NAME) }
        if (currentParsed != null) bringBack() else offerLast()
        when {
            state == null -> {
                handleIntent(intent)
                if (currentUri == null && intent?.data == null && ForegroundTracker.requestOf(intent) == null) offerCopies()
            }
            currentParsed == null -> {
                if (currentUri == null && OpenDrawing.next == null) {
                    currentUri = state.getString(STATE_URI)?.let { Uri.parse(it) }
                    editsAway = currentUri != null && state.getBoolean(STATE_DIRTY)
                }
                // after what the screen before this one still has the worker do: it may be bringing a file in
                worker.execute { onScreen { openUnfinished() } }
                // the launcher brings this screen back alone, without the viewer that was above it
                if (ViewerMemory.toReopen(true) == null) offerCopies()
            }
        }
    }

    /** The file that was named, and that no screen has shown yet. */
    private fun openUnfinished() {
        if (currentParsed != null) return
        val uri = OpenDrawing.next ?: currentUri ?: return
        OpenDrawing.next = null
        openUri(uri, persistPermission = false)
    }

    /** The open drawing on this new screen: the canvas, the names, the place of the sheet. Nothing of the drawing changes. */
    private fun bringBack() {
        binding.fileNameText.text = currentFileName
        present()
        OpenDrawing.view?.let { binding.dxfCanvasView.showView(it) }
        OpenDrawing.view = null
        watchEditor()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        // A 3D viewer that the system has closed comes back, unless the user left it himself (ViewerMemory).
        val back = ViewerMemory.toReopen(MainScreens.isIcon(intent))
        if (back != null) {
            Log.i("SikkatuCAD", "launcher start: bringing the 3D viewer back for ${back.title}")
            binding.root.post { start3dViewer(Uri.parse(back.uri), back.title) }
            return
        }
        handleIntent(intent)
    }

    override fun onResume() {
        super.onResume()
        inboxBadge.start()
        tellEditsLost()
        offerNote()
    }

    private var noteQuestion: AlertDialog? = null

    /**
     * A note that was begun is not lost with its screen: whoever is at this screen is at no note, so one that is written down
     * was swept away with the app, or closed when another file was opened. Asked once; "Later" waits for the next start.
     */
    private fun offerNote() {
        if (noteQuestion?.isShowing == true) return
        val left = NoteDraft.left(NoteActivity.drafts(this)).firstOrNull { it.draft.dir.name !in notesForLater } ?: return
        val d = left.draft
        val more = listOfNotNull(
            d.photos.size.takeIf { it > 0 }?.let { getString(R.string.nt_photos_n, it) },
            d.voice.takeIf { it.isNotEmpty() }?.let { getString(R.string.nt_voice) },
        ).joinToString(", ")
        val said = listOf(d.text.trim().take(200), more).filter { it.isNotEmpty() }.joinToString("\n")
        noteQuestion = AlertDialog.Builder(this)
            .setTitle(R.string.nt_left_title)
            .setMessage(getString(R.string.nt_left_text, NoteActivity.fileOf(left).name, AppLanguage.formatHistoryTime(left.at), said))
            .setPositiveButton(R.string.nt_left_go_on) { _, _ -> startActivity(NoteActivity.goOn(this, left)) }
            .setNegativeButton(R.string.nt_leave) { _, _ -> d.dir.deleteRecursively() }
            .setNeutralButton(R.string.nt_left_later) { q, _ -> q.cancel() }
            .setOnCancelListener { notesForLater += d.dir.name }
            .show()
    }

    /** Says so, once; not before the person has chosen: a file that waits for its place may hold the edits. */
    private fun tellEditsLost() {
        if (!editsLost || pendingExport != null || writing || !seen) return
        editsLost = false
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.ed_unsaved_title))
            .setMessage(getString(R.string.viewer_edits_lost))
            .setPositiveButton(android.R.string.ok, null)
            .show()
    }

    override fun onPause() {
        inboxBadge.stop()
        super.onPause()
    }

    override fun onStart() {
        super.onStart()
        seen = true
        if (editor != null) look()
    }

    override fun onStop() {
        super.onStop()
        seen = false
        uiHandler.removeCallbacks(pollAgent)
        Keeper.hurry() // Android may take the app away from now on
    }

    /** The screen is seen (another one may be beside it, or a question over it). */
    private var seen = false

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        currentUri?.let { outState.putString(STATE_URI, it.toString()) }
        outState.putBoolean(STATE_DIRTY, dirty)
        pendingExport?.let { outState.putString(STATE_EXPORT, it.encode()) }
    }

    override fun onDestroy() {
        super.onDestroy()
        if (passing) return
        inboxBadge.release()
        uiHandler.removeCallbacks(pollAgent)
        if (isFinishing) ViewerMemory.closedByUser() // the app is closed: a session parked for the viewer is let go
        if (owner != OpenDrawing.owner) return // the drawing is on the next screen already
        // the next screen opens on the model: the place on a paper sheet means nothing there
        if (isFinishing) OpenDrawing.close() else OpenDrawing.view = if (sheet == null) binding.dxfCanvasView.sheetView() else null
    }

    private fun handleIntent(intent: Intent?) {
        ForegroundTracker.requestOf(intent)?.let { openApiFile(it); return }
        val data = intent?.data ?: return
        if (intent?.getBooleanExtra(EXTRA_OPEN_STORED, false) == true) {
            openUri(data, persistPermission = false)
        } else {
            importAndOpenUri(data, persistPermission = true)
        }
    }

    /**
     * A file of an exchange folder (from the Inbox, or a `show` request of a program): opened where it lies, with no
     * copy, so the core knows its real name and the passport of an edit names it.
     */
    private fun openApiFile(req: ShowRequest) {
        val dir = ApiRuntime.apiDir(this)
        val file = ExchangeInbox.fileOf(dir, req.file)
        if (file == null) {
            binding.statusText.text = getString(R.string.inbox_missing)
            return
        }
        ExchangeInbox.markSeen(dir, req.file, ApiRuntime.seen(this))
        pendingSelect = req.select
        pendingFilter = ViewFilter.of(req)
        pendingLook = req.look
        openUri(Uri.fromFile(file), persistPermission = false)
    }

    /** `FOLDER/NAME` when [uri] is a file of the API directory (it was opened by [openApiFile]), else null. */
    private fun apiNameOf(uri: Uri?): String? {
        val f = uri?.let { SceneLoader.apiFileOf(this, it) } ?: return null
        return ExchangeInbox.nameOf(ApiRuntime.apiDir(this), f)
    }

    /**
     * What the open side panel tells about the drawing, to tell it again when a step of the history changes the drawing
     * under it ([stepOnSheet]); null when the panel tells nothing of the kind.
     */
    private var panelAgain: (() -> Unit)? = null

    private fun showSidePanel(active: View?, title: String) {
        fileTask.stop = true // the panel shows something else now
        panelAgain = null
        notes.closed()
        if (!tools.opensPanel) tools.close()
        if (drawing != null) stopDrawing()
        if (binding.dxfCanvasView.isMoving) endFingerMove()
        noPlace()
        answers.covered(true)
        updateBottomNavState(active)
        binding.sideTitle.text = title
        binding.sidePanel.animate().cancel()
        if (binding.sidePanel.visibility != View.VISIBLE) {
            binding.sidePanel.translationX = resources.displayMetrics.widthPixels.toFloat()
            binding.sidePanel.alpha = 0f
            binding.sidePanel.visibility = View.VISIBLE
        }
        binding.sidePanel.animate()
            .translationX(0f)
            .alpha(1f)
            .setDuration(140L)
            .start()
    }

    private fun hideSidePanel() {
        fileTask.stop = true
        notes.closed()
        if (binding.sidePanel.visibility != View.VISIBLE) return
        answers.covered(isBusy || tools.isOn)
        tools.panelGone()
        binding.sidePanel.animate().cancel()
        binding.sidePanel.animate()
            .translationX(resources.displayMetrics.widthPixels.toFloat())
            .alpha(0f)
            .setDuration(120L)
            .withEndAction {
                binding.sidePanel.visibility = View.GONE
                binding.sidePanel.translationX = 0f
                binding.sidePanel.alpha = 1f
                updateBottomNavState(null)
            }
            .start()
    }

    private fun updateBottomNavState(active: View?) {
        val navItems = listOf(
            binding.actionFile,
            binding.actionLayers,
            binding.actionMeasure,
            binding.actionTexts,
            binding.actionSettings
        )
        val normalBg = ColorStateList.valueOf(getColor(R.color.navItemBg))
        val selectedText = getColor(R.color.textOnDark)
        val normalText = getColor(R.color.textMutedOnDark)
        navItems.forEach { item ->
            val selected = item == active
            if (selected) {
                item.setBackgroundResource(R.drawable.bg_nav_selected)
                item.backgroundTintList = null
            } else {
                item.setBackgroundResource(0)
                item.backgroundTintList = normalBg
            }
            item.setTextColor(if (selected) selectedText else normalText)
            item.iconTint = ColorStateList.valueOf(if (selected) selectedText else normalText)
            item.alpha = if (selected) 1f else 0.78f
            item.animate().scaleX(if (selected) 1.04f else 1f).scaleY(if (selected) 1.04f else 1f).setDuration(120L).start()
        }
    }

    /**
     * The picture of the start screen leaves room for what is under it (what the app is, the language, the way back to the
     * last drawing): it takes at most 45 % of the height, and on a low screen it is not there.
     */
    private fun fitStartPicture(height: Int) {
        val picture = binding.startPicture
        picture.visibility = if (height < 400.dp) View.GONE else View.VISIBLE
        picture.maxHeight = (height * 0.45f).toInt()
        picture.requestLayout()
    }

    /** The side panel takes 54 % of the width, and on a phone what its buttons need: 300 dp, as in the 3D viewer. */
    private fun fitSidePanel(width: Int) {
        binding.sidePanel.updateLayoutParams<ConstraintLayout.LayoutParams> {
            matchConstraintPercentWidth = (300.dp / width.toFloat()).coerceIn(0.54f, 0.95f)
        }
    }

    private fun updateChips() {
        val hasDocument = currentPreviewDocument != null
        // the row over the sheet belongs to a drawing: without one it lay on the words of the start screen and of a message
        binding.overlayPanelScroll.visibility = if (hasDocument) View.VISIBLE else View.GONE
        updateStepButtons()
        val has3d = currentParsed != null && currentUri != null
        binding.btnOpen3d.isEnabled = has3d
        binding.btnOpen3d.alpha = if (has3d) 1f else 0.45f
        binding.autoDimensionChip.isEnabled = hasDocument
        binding.autoDimensionChip.alpha = when {
            !hasDocument -> 0.45f
            binding.dxfCanvasView.isAutoDimensionEnabled() -> 1f
            else -> 0.65f
        }
        binding.autoDimensionChip.text = if (binding.dxfCanvasView.isAutoDimensionEnabled()) getString(R.string.s0056) else getString(R.string.s0057)
        val cornerOn = ScaleCornerPrefs.isOn(this)
        binding.btnScaleCorner.alpha = if (cornerOn) 1f else 0.55f
        showScaleCorner()
    }

    /** The scale of the screen in the corner. It is away while paper lies on the sheet: then the scale of the paper counts. */
    private fun showScaleCorner() {
        val seen = ScaleCornerPrefs.isOn(this) && currentPreviewDocument != null && tools.active !is PlotTool
        binding.scaleCorner.visibility = if (seen) View.VISIBLE else View.GONE
    }

    /**
     * A file from outside: a copy of it joins the app's own files and is opened. An IFC model opens in the 3D viewer above
     * this screen, so the drawing here stays as it is; for another drawing the person is asked first about unsaved edits.
     */
    private fun importAndOpenUri(uri: Uri, persistPermission: Boolean) {
        val sourceName = nameOf(uri)
        if (isPicture(uri, sourceName)) {
            offerPicture(uri, sourceName)
        } else if (isModelName(sourceName)) {
            importNow(uri, sourceName, persistPermission)
        } else {
            guardUnsaved {
                showEmpty()
                importNow(uri, sourceName, persistPermission)
            }
        }
    }

    private fun nameOf(uri: Uri): String =
        queryFileName(uri) ?: uri.lastPathSegment?.substringAfterLast('/') ?: getString(R.string.s0033)

    /** An IFC file has no 2D drawing: it goes to the 3D viewer. */
    private fun isModelName(name: String): Boolean = name.substringAfterLast('.', "").equals("ifc", ignoreCase = true)

    /** Some apps hand a photo over without the end of its name: then its type says what it is. */
    private fun isPicture(uri: Uri, name: String): Boolean {
        val type = if (uri.scheme == ContentResolver.SCHEME_CONTENT) contentResolver.getType(uri).orEmpty() else ""
        return UnderlayPictures.isPicture(name) || ('.' !in name && UnderlayPictures.isPictureType(type))
    }

    /**
     * A photo, a scan or a PDF is no drawing, but a plan on it can be drawn over: what is on the screen stays till then. A
     * page of a PDF with lines of its own can become a drawing as well ([PdfDrawing]).
     */
    private fun offerPicture(uri: Uri, name: String) {
        binding.statusText.text = getString(R.string.ul_reading)
        worker.execute {
            val file = runCatching { UnderlayPictures.copyOf(this, uri) }.getOrNull()
            val pages = file?.takeIf { UnderlayPictures.isPdf(it) }?.let { f -> runCatching { pdfDrawing.pages(f) } }
            onScreen {
                binding.statusText.text = ""
                val drawn = pages?.getOrNull().orEmpty()
                if (file == null || drawn.isEmpty()) {
                    file?.delete()
                    offerUnderlay(uri, name, getString(if (pages?.isSuccess == true) R.string.pdf_scan else R.string.ul_not_a_drawing))
                } else {
                    val dialog = AlertDialog.Builder(this)
                        .setTitle(name)
                        .setMessage(R.string.pdf_has_lines)
                        .setPositiveButton(R.string.pdf_drawing) { _, _ -> pdfDrawing.ask(name.substringBeforeLast('.').ifBlank { getString(R.string.ed_new_default) }, file, drawn) }
                        .setNeutralButton(R.string.pdf_underlay) { _, _ -> offerUnderlay(uri, name, getString(R.string.ul_not_a_drawing)) }
                        .setNegativeButton(R.string.s0134, null)
                    dialog.show()
                }
            }
        }
    }

    private val pdfDrawing: PdfDrawing by lazy {
        PdfDrawing(sheetHost) { p ->
            guardUnsaved {
                createDrawing(p.name, into = p.into, start = { DrawingEditor.fromPdf(p.file.path, p.page, p.scale) }) { currentUri?.path?.let { p.then(File(it)) } }
            }
        }
    }

    private fun offerUnderlay(uri: Uri, name: String, why: String) {
        val dialog = AlertDialog.Builder(this)
            .setTitle(name)
            .setMessage(why)
            .setPositiveButton(getString(R.string.ul_new_sketch)) { _, _ ->
                guardUnsaved { createDrawing(name.substringBeforeLast('.').ifBlank { getString(R.string.sk_new_default) }, "house_sketch") { underlay.add(uri) } }
            }
            .setNegativeButton(getString(R.string.s0134), null)
        if (editor != null && sheet == null) dialog.setNeutralButton(getString(R.string.ul_under_open)) { _, _ -> underlay.add(uri) }
        dialog.show()
    }

    private fun importNow(uri: Uri, sourceName: String, persistPermission: Boolean) {
        if (persistPermission && uri.scheme == ContentResolver.SCHEME_CONTENT) {
            runCatching {
                contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION
                )
            }
        }
        binding.statusText.text = if (libraryStore.isArchiveName(sourceName)) getString(R.string.s0058, sourceName) else getString(R.string.s0059, sourceName)
        worker.execute {
            val imported = runCatching {
                if (libraryStore.isArchiveName(sourceName)) {
                    libraryStore.importArchiveToManagedStorage(contentResolver, uri, sourceName)
                } else {
                    listOf(libraryStore.importToManagedStorage(contentResolver, uri, sourceName))
                }
            }
            runOnUiThread {
                if (isDestroyed) {
                    // the screen was made anew meanwhile: the new one opens the file
                    if (!isFinishing) OpenDrawing.next = imported.fold({ refs -> refs.firstOrNull()?.let { Uri.parse(it.uri) } }, { uri })
                    return@runOnUiThread
                }
                imported.onSuccess { refs ->
                    val firstRef = refs.firstOrNull()
                    if (firstRef == null) {
                        binding.statusText.text = getString(R.string.s0060)
                        renderFilePanel()
                    } else {
                        val suffix = if (refs.size > 1) getString(R.string.s0061, refs.size) else ""
                        binding.statusText.text = if (libraryStore.isArchiveName(sourceName)) {
                            getString(R.string.s0062, firstRef.name, suffix)
                        } else {
                            getString(R.string.s0063, firstRef.name)
                        }
                        openUri(Uri.parse(firstRef.uri), persistPermission = false)
                        currentPanelTab = FilePanelTab.RECENT
                        renderFilePanel()
                    }
                }.onFailure { error ->
                    binding.statusText.text = getString(R.string.s0064, error.message ?: getString(R.string.s0475))
                    openUri(uri, persistPermission = false)
                }
            }
        }
    }

    private fun openUri(uri: Uri, persistPermission: Boolean) {
        val name = nameOf(uri)
        when {
            isPicture(uri, name) -> offerPicture(uri, name) // the lists of earlier versions still hold some
            // a model opens above this screen: nothing here is closed, so there is nothing to ask
            isModelName(name) -> openUriNow(uri, persistPermission)
            else -> guardUnsaved { openUriNow(uri, persistPermission) }
        }
    }

    /**
     * [copy]: the edits of this file that the app could not save the last time ([Backups]), taken back or not; null: ask.
     * [name]: what the file is called, when that is known.
     */
    private fun openUriNow(uri: Uri, persistPermission: Boolean, copy: Boolean? = null, name: String? = null) {
        ViewerMemory.closedByUser() // another file: the old viewer must not come back
        if (apiNameOf(uri) == null) {
            pendingSelect = null // a `show` that was never carried out must not select in this file
            pendingFilter = ViewFilter.NONE
            pendingLook = null
        }
        if (persistPermission && uri.scheme == "content") {
            runCatching {
                contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION
                )
            }
        }
        val fileName = name ?: nameOf(uri)
        if (isModelName(fileName)) {
            // IFC has no 2D drawing: it goes straight to the 3D viewer (phase 4B).
            if (apiNameOf(uri) == null) libraryStore.addRecentFile(uri, fileName) // exchange files: the Inbox lists them
            start3dViewer(uri, fileName)
            return
        }
        // С26: highlight and isolation of a drawing go by the GlobalIds of XDATA `SKT` (rule 9 of Sikkatu's sheets)
        pendingEmphasis = emphasisOf(pendingFilter)
        pendingFilter = ViewFilter.NONE
        pendingLook = null // the colours are for a model
        currentUri = uri
        currentFileName = fileName
        if (apiNameOf(uri) == null) libraryStore.addRecentFile(uri, fileName)
        binding.fileNameText.text = fileName
        binding.statusText.text = getString(R.string.s0065, fileName)
        showEmpty()
        val exchangeName = apiNameOf(uri)
        val away = editsAway // Android took the app away with the edits, and brings the screen back: nobody is asked
        editsAway = false
        if (!away) written = Written()
        worker.execute {
            Keeper.finish() // it may be the file that is being written
            val kept = if (copy == false) null else Backups.of(this, uri.toString())
            if (copy == false) Backups.drop(this, uri.toString())
            if (kept != null && copy == null && !away) {
                onScreen { if (currentUri == uri && currentParsed == null) CopyQuestion.ask(this, kept) { take -> openUriNow(uri, false, take) } }
                return@execute
            }
            // before the file is read: a change after that shows
            val known = exchangeName?.let { ExchangeInbox.Known.of(ApiRuntime.apiDir(this), it) }
            val restored = kept?.let { runCatching { parser.restored(it) }.getOrNull() }
            val read = if (restored != null) Result.success(restored) else runCatching { parser.parse(uri, fileName) }
            if (kept != null && restored == null) Backups.drop(this, uri.toString()) // it is no good
            runOnUiThread {
                if (isDestroyed) {
                    // the screen was made anew meanwhile: the new one reads the file ([openUnfinished])
                    read.getOrNull()?.sessionId?.let { OpenDrawing.closeSession(it) }
                    return@runOnUiThread
                }
                if (restored == null && (away || kept != null) && !written.any) {
                    editsLost = true
                    tellEditsLost()
                }
                if (restored != null) { // the file itself may not tell its name any more
                    currentFileName = kept.name
                    binding.fileNameText.text = kept.name
                }
                read.onSuccess { parsed ->
                    render(parsed)
                    OpenDrawing.known = known
                    if (restored != null) takenBack(kept.was)
                }.onFailure { error ->
                    binding.statusText.text = getString(R.string.s0066, fileName)
                    renderMessageCard(
                        // a file that is damaged (the core said why) can be saved anew where it comes from
                        body = listOfNotNull(error.message ?: getString(R.string.s0475), getString(R.string.s0068).takeIf { error.cause != null }).joinToString("\n\n"),
                        resetDrawingState = true
                    )
                }
            }
        }
    }

    /**
     * The app was started anew: the edits that it could not save before it was taken away, one document after the other. Over
     * an open drawing only those of models, which have a screen of their own.
     */
    private fun offerCopies(): Unit = worker.execute {
        val copies = Backups.all(this)
        onScreen {
            val copy = copies.firstOrNull { it.isModel || currentUri == null } ?: return@onScreen
            CopyQuestion.ask(this, copy) { take ->
                when {
                    !take -> {
                        Backups.drop(this, copy.uri.toString())
                        worker.execute { Keeper.finish() }
                        offerCopies()
                    }
                    copy.isModel -> start3dViewer(copy.uri, copy.name, takeCopy = true)
                    else -> openUriNow(copy.uri, persistPermission = false, copy = true, name = copy.name)
                }
            }
        }
    }

    /** The drawing on the screen has come from a copy of its edits, where it was in the state [was]. */
    private fun takenBack(was: PendingExport.Revision) {
        written.cameBack(was, shownRevision() ?: return)
        if (written.holds(shownRevision())) return Backups.drop(this, currentUri.toString()) // the person has just saved it
        edited(true)
        binding.statusText.text = getString(R.string.copy_taken)
    }

    /** The 3D viewer opens its own session on a copy of the file: nothing is shared with this activity. */
    private fun start3dViewer(uri: Uri, fileName: String, takeCopy: Boolean = false) {
        ViewerMemory.opened(uri.toString(), fileName)
        val select = pendingSelect
        val filter = pendingFilter
        val look = pendingLook
        pendingSelect = null
        pendingFilter = ViewFilter.NONE
        pendingLook = null
        startActivity(
            Intent(this, Viewer3dActivity::class.java)
                .setData(uri)
                .putExtra(Viewer3dActivity.EXTRA_TITLE, fileName)
                .putExtra(Viewer3dActivity.EXTRA_TAKE_COPY, takeCopy)
                .putExtra(ShowRequest.EXTRA_SELECT, select)
                .putStringArrayListExtra(ShowRequest.EXTRA_HIGHLIGHT, ArrayList(filter.highlight))
                .putStringArrayListExtra(ShowRequest.EXTRA_ISOLATE, ArrayList(filter.isolate))
                .putExtra(ShowRequest.EXTRA_LOOK, look)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        )
    }

    /** The 3D viewer on [model] (`FOLDER/NAME` of an exchange folder) with the element [guid] selected; this drawing stays open. */
    private fun showInModel(model: String, guid: String) {
        val dir = ApiRuntime.apiDir(this)
        val file = ExchangeInbox.fileOf(dir, model)
        if (file == null) {
            binding.statusText.text = getString(R.string.inbox_missing)
            return
        }
        ExchangeInbox.markSeen(dir, model, ApiRuntime.seen(this))
        pendingSelect = guid
        start3dViewer(Uri.fromFile(file), file.name)
    }

    private fun reloadCurrentFile() {
        val uri = currentUri ?: return
        val name = currentFileName ?: queryFileName(uri) ?: getString(R.string.s0033)
        openUri(uri, persistPermission = false)
        binding.statusText.text = getString(R.string.s0070, name)
    }

    /** A file was read: it becomes the open drawing and comes on the screen. */
    private fun render(source: ParsedCadFile) {
        val parsed = blankSheet(source)
        adoptSession(parsed.sessionId)
        currentParsed = parsed
        currentPreviewDocument = when (parsed) {
            is ParsedCadFile.Dxf -> parsed.document
            is ParsedCadFile.Dwg -> parsed.document
        }
        editor?.has(currentPreviewDocument)
        lastRev = currentPreviewDocument?.rev ?: 0L
        layers.reset(switchedOff(currentPreviewDocument))
        currentSelection = null
        present()
    }

    /** The layers that are off or frozen in the drawing itself. */
    private fun switchedOff(document: DxfDocument?): List<String> =
        document?.layerInfos.orEmpty().filter { it.isOff || it.isFrozen }.map { it.name }

    /** Puts the open drawing on this screen: a file that was just read, or the one that was open under another screen. */
    private fun present() {
        val parsed = currentParsed ?: return
        val document = currentPreviewDocument
        binding.sidePanel.visibility = View.GONE
        updateBottomNavState(null)
        if (document != null) {
            binding.fileTypeChip.chip(if (parsed is ParsedCadFile.Dwg) "DWG" else "DXF")
            showFileMeta()
            binding.emptyPanel.visibility = View.GONE
            binding.infoScrollView.visibility = View.GONE
            binding.dxfCanvasView.visibility = View.VISIBLE
            setMeasureMode(MeasureMode.NONE)
            binding.dxfCanvasView.setDocument(document)
            // a layer that is off in the file is not drawn from the start (it was drawn until the first edit)
            binding.dxfCanvasView.setHiddenLayers(layers.hidden)
            dressSheet()
            dressNotes()
            binding.statusText.text = whatOpened(document)
        } else if (parsed is ParsedCadFile.Dwg) {
            // the bridge refused the DWG: why, and what its header says
            val preview = parsed.preview
            binding.statusText.text = getString(R.string.s0066, preview.fileName)
            renderMessageCard(
                body = listOfNotNull(
                    preview.note,
                    getString(R.string.s0081, preview.readableVersion, preview.versionCode).takeIf { preview.versionCode.startsWith("AC") },
                    getString(R.string.s0068),
                ).joinToString("\n\n")
            )
        }
        updateChips()
        applyPendingSelect()
    }

    /** The status line over a drawing that came on the screen: how many objects it has, or why there are none to see. */
    private fun whatOpened(document: DxfDocument): String {
        val objects = objectsByType(document)
        if (document.entities.isNotEmpty()) {
            val opened = counted(R.plurals.objects_count, objects.values.sum().takeIf { it > 0 } ?: document.entities.size)
            val left = document.notShown()
            return if (left.isEmpty()) getString(R.string.drawing_opened, opened) else getString(R.string.drawing_opened_part, opened, listed(left))
        }
        if (objects.isEmpty()) return getString(R.string.drawing_empty)
        return getString(R.string.drawing_not_shown, listed(objects))
    }

    /** "Picture × 1, Mask × 2". */
    private fun listed(objects: Map<String, Int>): String = objects.entries.joinToString(", ") { (type, n) -> "${typeLabel(type)} × $n" }

    /** How many objects of each type the drawing has (`counts` of the core), those that cannot be shown too. */
    private fun objectsByType(document: DxfDocument): Map<String, Int> {
        return document.numbersOf("counts")
    }

    /** "52 objects", in the plural forms of the language and with its grouping of thousands. */
    private fun counted(@PluralsRes what: Int, n: Int): String =
        resources.getQuantityString(what, n, AppLanguage.formatNumber(n.toDouble(), 0))

    /** The words for the parts of the app that are plain Kotlin ([ObjectText], [DrawingUnits]). */
    private val say: Say = { id, args -> getString(id, *args) }

    /** С26: what a `show` asked to highlight or isolate on the drawing that opens; set once it is on the screen. */
    private var pendingEmphasis: DxfCanvasView.Emphasis? = null
    private var emphasisBar: View? = null

    // С30: a paper sheet shown in place of the model (view, measure, pick; edits only in the model)
    private var sheet: String? = null
    private var sheetOwn: Set<String> = emptySet()
    private var sheetModel: DxfDocument? = null
    private var sheetBar: View? = null

    /** С30: the list of the sheets of the drawing, the model first. */
    private fun askSheet() {
        val ed = editor ?: run {
            binding.statusText.text = getString(R.string.ed_no_doc)
            return
        }
        worker.execute {
            val list = ed.sheets()
            onScreen {
                list.onSuccess { sheets ->
                    if (sheets.isEmpty()) {
                        binding.statusText.text = getString(R.string.c30_no_sheets)
                        return@onSuccess
                    }
                    val names = listOf(getString(R.string.c30_model)) + sheets.map { s ->
                        if (s.scales.isEmpty()) s.name else getString(R.string.c30_sheet_item, s.name, s.scales.joinToString(", ") { DrawingEditor.scaleText(it) })
                    }
                    AlertDialog.Builder(this)
                        .setTitle(R.string.c30_sheets)
                        .setAdapter(CadUi.dialogItems(this, names)) { _, i -> if (i == 0) leaveSheet() else openSheet(sheets[i - 1].name) }
                        .setNegativeButton(android.R.string.cancel, null)
                        .show()
                }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
            }
        }
    }

    private fun openSheet(name: String, then: () -> Unit = {}) {
        val ed = editor ?: return
        worker.execute {
            val got = ed.sheetScene(currentFileName ?: "drawing", name)
            onScreen {
                if (editor !== ed) return@onScreen
                got.onSuccess { (doc, own) ->
                    if (sheet == null) sheetModel = currentPreviewDocument
                    sheet = name
                    sheetOwn = own
                    // picks and snaps go by what the canvas shows, not by the model of the session
                    binding.dxfCanvasView.core = null
                    binding.dxfCanvasView.emphasis = null
                    binding.dxfCanvasView.notes = null
                    dressSheet(null) // both belong to the model
                    binding.dxfCanvasView.setDocument(doc, keepView = false)
                    binding.dxfCanvasView.setHiddenLayers(layers.hidden)
                    binding.dxfCanvasView.clearSelection(notify = false)
                    updateStepButtons()
                    hideSidePanel()
                    showSheetBar(name)
                    binding.statusText.text = getString(R.string.c30_sheet_bar, name)
                    dressNotes()
                    then()
                }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
            }
        }
    }

    /** Back to the model; [select] is an entity of the model to show there (picked on the sheet). */
    private fun leaveSheet(select: String? = null) {
        if (sheet == null) return
        sheet = null
        sheetOwn = emptySet()
        sheetBar?.let { binding.viewerHost.removeView(it) }
        sheetBar = null
        binding.dxfCanvasView.core = editor
        sheetModel?.let {
            binding.dxfCanvasView.setDocument(it, keepView = false)
            binding.dxfCanvasView.setHiddenLayers(layers.hidden)
        }
        sheetModel = null
        dressSheet()
        dressNotes()
        refreshSketch()
        binding.dxfCanvasView.clearSelection(notify = false)
        updateStepButtons()
        binding.statusText.text = getString(R.string.c30_model)
        if (select != null) {
            pendingSelect = select
            applyPendingSelect()
        }
    }

    private fun showSheetBar(name: String) {
        sheetBar?.let { binding.viewerHost.removeView(it) }
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundResource(R.drawable.bg_warning)
            setPadding(14.dp, 8.dp, 10.dp, 8.dp)
            addView(TextView(context).apply {
                text = getString(R.string.c30_sheet_bar, name)
                textSize = 13f
                setTextColor(context.getColor(R.color.textPrimary))
            })
            addView(
                CadUi.pill(context, getString(R.string.c30_model), CadUi.Look.PRIMARY, ButtonGlyphs.of(R.string.c30_model)) { leaveSheet() },
                LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { marginStart = 12.dp }
            )
        }
        binding.viewerHost.addView(
            bar,
            FrameLayout.LayoutParams(FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL)
                .apply { topMargin = UNDER_THE_ROW.dp }
        )
        sheetBar = bar
    }

    /** What was picked on a sheet: its own entity, or one of the model seen through a viewport (it can be shown there). */
    private fun showSheetPick(selection: Picked) {
        showSidePanel(null, getString(R.string.ed_selected))
        val sc = binding.sideContent
        sc.removeAllViews()
        sc.addView(infoLine(getString(R.string.s0213), typeLabel(selection.kind)))
        sc.addView(infoLine(getString(R.string.s0214), selection.layer ?: getString(R.string.s0215)))
        val top = selection.handle.substringBefore('/')
        sc.addView(infoLine(getString(R.string.ui_handle), top))
        if (top in sheetOwn || selection.kind == "VIEWPORT") {
            sc.addView(infoLine(getString(R.string.c30_where), getString(R.string.c30_on_sheet)))
        } else {
            sc.newGroup()
            sc.addView(actionRow(R.string.c30_show_in_model) { leaveSheet(top) })
        }
    }

    /** Isolation wins (the highlighted ones that are isolated too stay), else the highlight; null for none. */
    private fun emphasisOf(f: ViewFilter): DxfCanvasView.Emphasis? = when {
        f.isolate.isNotEmpty() -> DxfCanvasView.Emphasis((f.isolate + f.highlight).toSet(), isolate = true)
        f.highlight.isNotEmpty() -> DxfCanvasView.Emphasis(f.highlight.toSet(), isolate = false)
        else -> null
    }

    /** The highlight or isolation of a `show` on the drawing, with a strip whose "Show all" takes it away. */
    private fun applyPendingEmphasis() {
        val e = pendingEmphasis ?: return
        pendingEmphasis = null
        binding.dxfCanvasView.emphasis = e
        emphasisBar?.let { binding.viewerHost.removeView(it) }
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundResource(R.drawable.bg_warning)
            setPadding(14.dp, 8.dp, 10.dp, 8.dp)
            addView(TextView(context).apply {
                text = getString(if (e.isolate) R.string.c26_isolated else R.string.c26_highlighted, e.handles.size)
                textSize = 13f
                setTextColor(context.getColor(R.color.textPrimary))
            })
            addView(
                CadUi.pill(context, getString(R.string.sk_show_all), CadUi.Look.PRIMARY, ButtonGlyphs.of(R.string.sk_show_all)) {
                    binding.dxfCanvasView.emphasis = null
                    emphasisBar?.let { binding.viewerHost.removeView(it) }
                    emphasisBar = null
                },
                LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { marginStart = 12.dp }
            )
        }
        binding.viewerHost.addView(
            bar,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT,
                FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
            ).apply { bottomMargin = 12.dp }
        )
        emphasisBar = bar
    }

    /** The element a program asked to show (`show`): outlined on the canvas and opened in the side panel. */
    private fun applyPendingSelect() {
        applyPendingEmphasis()
        val handle = DrawingEditor.targetOf(pendingSelect) ?: return
        pendingSelect = null
        val ed = editor ?: return
        worker.execute {
            val info = ed.get(handle)
            onScreen {
                if (editor !== ed) return@onScreen
                info.onSuccess { o ->
                    val box = o.optJSONArray("bbox")
                    if (box != null && box.length() >= 4) {
                        binding.dxfCanvasView.selectBox(
                            handle, o.optString("ty"), o.optString("layer"),
                            box.optDouble(0), box.optDouble(1), box.optDouble(2), box.optDouble(3)
                        )
                    }
                    currentSelection = null
                    showObject(handle)
                }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
            }
        }
    }

    /** The file did not open: the whole screen says why ([body]). A panel or a button over it would hide the words. */
    private fun renderMessageCard(body: String, resetDrawingState: Boolean = false) {
        if (resetDrawingState) {
            currentParsed = null
            currentPreviewDocument = null
            currentSelection = null
        }
        binding.sidePanel.animate().cancel()
        binding.sidePanel.visibility = View.GONE
        updateBottomNavState(null)
        binding.dxfCanvasView.visibility = View.GONE
        binding.emptyPanel.visibility = View.GONE
        binding.infoScrollView.visibility = View.VISIBLE
        binding.infoContainer.removeAllViews()
        binding.infoContainer.addView(sectionTitle(getString(R.string.s0067)))
        binding.infoContainer.addView(entryView(getString(R.string.s0082), body))
        updateChips()
    }

    private fun showEmpty() {
        if (binding.dxfCanvasView.isMoving) endFingerMove()
        noPlace()
        adoptSession(null)   // E2: drop the previous file's bridge session and translation state
        dressSheet(null)
        dressNotes()
        sketchInfo = null
        binding.dxfCanvasView.notes = null
        currentParsed = null
        currentPreviewDocument = null
        currentSelection = null
        binding.dxfCanvasView.visibility = View.GONE
        binding.infoScrollView.visibility = View.GONE
        binding.emptyPanel.visibility = View.VISIBLE
        binding.sidePanel.visibility = View.GONE
        updateBottomNavState(null)
        // no file: the chips of its type and its facts are not there at all (they showed "-" next to "Scale")
        binding.fileTypeChip.chip(null)
        binding.metaChip.chip(null)
        updateChips()
        offerLast()
    }

    /** Button to return to the last drawing. */
    private fun offerLast() {
        val reopen = OpenDrawing.lastUri
        binding.reopenFileButton.visibility = if (reopen != null) View.VISIBLE else View.GONE
        binding.reopenFileButton.setOnClickListener {
            reopen?.let { uri -> openUri(uri, persistPermission = false) }
        }
    }

    private fun renderFilePanel() {
        showSidePanel(binding.actionFile, getString(R.string.action_file))
        binding.sideContent.removeAllViews()
        binding.sideContent.addView(tabRow())
        when (currentPanelTab) {
            FilePanelTab.IMPORT -> renderImportPanel()
            FilePanelTab.RECENT -> renderRecentFilesPanel()
            FilePanelTab.FAVORITES -> renderStoredRefs(libraryStore.getFavorites())
            FilePanelTab.ALL_FILES -> renderAllFiles()
            FilePanelTab.SEARCH -> renderSearchPanel()
        }
    }

    private fun renderImportPanel() {
        panelAgain = { renderFilePanel() }
        // Opening a file is the "Open" button of the header; this panel is for what the header does not do.
        binding.sideContent.addView(primaryActionRow(R.string.ed_new_title) { showNewDrawingDialog() })
        binding.sideContent.addView(actionRow(R.string.ifc_new_model) { showNewModelDialog() })
        if (editor != null) {
            if (OpenDrawing.known != null) binding.sideContent.addView(actionRow(R.string.save_next) { saveNext() })
            binding.sideContent.addView(actionRow(R.string.ed_save_dxf) { saveDrawing("dxf") })
            binding.sideContent.addView(actionRow(R.string.ed_save_dwg) { saveDrawing("dwg") })
        }
        binding.sideContent.newGroup()
        if (currentUri != null) {
            binding.sideContent.addView(actionRow(R.string.ui_translation_panel) { showTranslationPanel() })
        }
        binding.sideContent.addView(actionRow(R.string.s0092) { openDocumentTree.launch(null) })
        if (libraryStore.ownFiles().isNotEmpty()) binding.sideContent.addView(actionRow(R.string.export_mine) { exportOwnFiles() })

        currentUri?.let { uri ->
            val fileName = currentFileName ?: queryFileName(uri) ?: getString(R.string.s0093)
            binding.sideContent.addView(filePreviewRow(
                title = fileName,
                subtitle = currentFileSummary(),
                badge = fileTypeBadge(fileName),
                onOpen = null, // it is open
                onDetail = { showCurrentFileDetail() },
            ))
            binding.sideContent.addView(actionRow(if (libraryStore.isFavorite(uri)) R.string.s0094 else R.string.s0095) {
                val added = libraryStore.toggleFavorite(uri, fileName)
                binding.statusText.text = if (added) getString(R.string.s0096, fileName) else getString(R.string.s0097, fileName)
                renderFilePanel()
            })
        }

        val recentFiles = libraryStore.getRecentFiles()
        if (recentFiles.isNotEmpty()) {
            recentFiles.take(4).forEach { ref -> binding.sideContent.addView(recentRow(ref, deletesCopy = false)) }
            binding.sideContent.addView(actionRow(R.string.s0103) {
                currentPanelTab = FilePanelTab.RECENT
                renderFilePanel()
            })
        }
    }

    private fun renderRecentFilesPanel() {
        val recentFiles = libraryStore.getRecentFiles()
        if (recentFiles.isEmpty()) return
        binding.sideContent.addView(actionRow(R.string.s0107) {
            libraryStore.clearRecentFiles()
            binding.statusText.text = getString(R.string.s0108)
            renderFilePanel()
        })
        recentFiles.groupBy { fileTypeBadge(it.name) }.toSortedMap().forEach { (type, files) ->
            binding.sideContent.addView(sectionTitle(getString(R.string.s0109, type, files.size)))
            files.forEach { ref -> binding.sideContent.addView(recentRow(ref, deletesCopy = true)) }
        }
    }

    /**
     * A row of the recent files. Its last button says what it does: a drawing that the person made in the app is deleted
     * (after a question: there is no other copy), a copy of a file from elsewhere is deleted where [deletesCopy] is set,
     * and else only the entry of the list goes.
     */
    private fun recentRow(ref: StoredFileRef, deletesCopy: Boolean): View = filePreviewRow(
        title = ref.name,
        subtitle = if (ref.pinned) "${getString(R.string.s0364)} · ${formatHistoryTime(ref.openedAt)}" else formatHistoryTime(ref.openedAt),
        badge = fileTypeBadge(ref.name),
        onOpen = { openUri(Uri.parse(ref.uri), persistPermission = false) },
        onDetail = { showStoredFileDetail(ref, allowHistoryActions = true) },
        last = when {
            libraryStore.isOwn(ref) -> R.string.s0359 to { askDeleteOwn(ref) }
            deletesCopy && ref.managed -> R.string.s0359 to { deleteCopy(ref) }
            else -> R.string.files_remove to { forget(ref) }
        }
    )

    private fun forget(ref: StoredFileRef) {
        libraryStore.removeRecentFile(ref.uri)
        binding.statusText.text = getString(R.string.s0102)
        renderFilePanel()
    }

    private fun deleteCopy(ref: StoredFileRef) {
        binding.statusText.text = getString(if (libraryStore.deleteManagedFile(ref)) R.string.s0110 else R.string.s0111)
        renderFilePanel()
    }

    private fun askDeleteOwn(ref: StoredFileRef) {
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.files_delete))
            .setMessage(getString(R.string.files_delete_ask, ref.name))
            .setPositiveButton(getString(R.string.s0359)) { _, _ -> deleteOwn(ref) }
            .setNegativeButton(getString(R.string.s0134), null)
            .show()
    }

    private fun deleteOwn(ref: StoredFileRef) = worker.execute {
        // a save of the drawing that is under way would bring its file back
        ref.localPath?.let { Keeper.drop("own:$it") }
        Keeper.finish()
        val deleted = libraryStore.deleteManagedFile(ref)
        if (deleted) underlays.drop(ref.uri)
        onScreen {
            if (deleted) {
                val gone = Uri.parse(ref.uri)
                if (currentUri == gone) returnToHome()
                if (OpenDrawing.lastUri == gone) {
                    OpenDrawing.lastUri = null
                    offerLast()
                }
            }
            binding.statusText.text = if (deleted) getString(R.string.files_deleted, ref.name) else getString(R.string.s0111)
            renderFilePanel()
        }
    }

    /** What the person made in the app, as one archive: it lies in the app's own folder, and that goes when the app goes. */
    private fun exportOwnFiles() {
        val out = PendingExport.file(this, "$EXPORT_NAME.zip")
        worker.execute {
            Keeper.finish()
            val packed = runCatching { libraryStore.zipOwnFiles(out) }
            onScreen {
                packed.onSuccess { n ->
                    askWhere(PendingExport(out), "SikkatuCAD_${SimpleDateFormat("yyyy-MM-dd", Locale.US).format(Date())}.zip")
                    binding.statusText.text = getString(R.string.export_mine_ready, n)
                }.onFailure { binding.statusText.text = getString(R.string.s0040, it.message ?: getString(R.string.s0475)) }
            }
        }
    }

    private fun renderStoredRefs(refs: List<StoredFileRef>) {
        if (refs.isEmpty()) return
        refs.groupBy { fileTypeBadge(it.name) }.toSortedMap().forEach { (type, files) ->
            binding.sideContent.addView(sectionTitle(getString(R.string.s0109, type, files.size)))
            files.forEach { ref ->
                binding.sideContent.addView(filePreviewRow(
                    title = ref.name,
                    subtitle = formatHistoryTime(ref.openedAt),
                    badge = type,
                    onOpen = { openUri(Uri.parse(ref.uri), persistPermission = false) },
                    onDetail = { showStoredFileDetail(ref, allowHistoryActions = false) },
                ))
            }
        }
    }

    // ==================== Text translation (Rust bridge) ====================

    /** Adopt the session produced by the scene loader (B2): drop the stale
     *  one, clear translation state tied to the previous file. */
    private fun adoptSession(newSession: Long?) {
        stopDrawing()
        val old = currentSession
        if (old != null && old != newSession) OpenDrawing.dropCopy() // the person was asked, or there was nothing to lose
        currentSession = newSession
        attachEditor(newSession)
        translationItems = emptyList()
        translations.clear()
        if (old != null && old != newSession) OpenDrawing.closeSession(old)
    }
    private val translationLangs get() = OpenDrawing.translationLangs
    private var translationSourceLang: String = "auto"
    private lateinit var translationRowsContainer: LinearLayout

    private val translationImport = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@registerForActivityResult
        worker.execute {
            runCatching {
                val body = contentResolver.openInputStream(uri)?.use { it.readBytes() }
                    ?: error(getString(R.string.ui_cannot_read))
                CadBridge.parseTranslationJson(String(body, Charsets.UTF_8))
            }.onSuccess { rows ->
                onScreen {
                    var count = 0
                    rows.forEach { (id, byLang) ->
                        val store = translations.getOrPut(id) { linkedMapOf() }
                        byLang.forEach { (lang, value) ->
                            store[lang] = value
                            translationLangs.add(lang)
                            count++
                        }
                    }
                    renderTranslationRows()
                    binding.statusText.text = getString(R.string.ui_translation_loaded, count)
                }
            }.onFailure { error ->
                onScreen {
                    binding.statusText.text = getString(R.string.tr_json_error, error.message ?: "—")
                }
            }
        }
    }

    private fun extractTranslationTexts() {
        binding.statusText.text = getString(R.string.ui_extracting)
        worker.execute {
            runCatching {
                val sid = currentSession ?: error(getString(R.string.ui_no_file))
                CadBridge.extractTexts(sid).getOrThrow()
            }.onSuccess { items ->
                onScreen {
                    translationItems = items
                    renderTranslationRows()
                    binding.statusText.text = getString(R.string.texts_found, items.size)
                }
            }.onFailure { error ->
                onScreen {
                    binding.statusText.text = getString(R.string.tr_extract_failed, error.message ?: "—")
                }
            }
        }
    }

    private fun renderTranslationRows() {
        if (!::translationRowsContainer.isInitialized) return
        translationRowsContainer.removeAllViews()
        if (translationItems.isEmpty()) {
            translationRowsContainer.addView(
                entryView(getString(R.string.ui_texts), getString(R.string.ui_extract))
            )
            return
        }
        val items = translationItems
        GrowingRows(translationRowsContainer, items.size) { translationRowView(items[it]) }
    }

    private fun translationRowView(item: CadBridge.TextItem): View {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(12.dp, 10.dp, 12.dp, 10.dp)
            // H4: the texts below are light (panelTextPrimary/Secondary); bg_panel_compact is a
            // near-white gradient (white on white). bg_info_card is the dark card entryView uses.
            background = getDrawable(R.drawable.bg_info_card)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = 8.dp }
        }
        val header = TextView(this).apply {
            text = "${item.type} · ${item.layer.ifBlank { "-" }} · #${item.id}"
            textSize = 10f
            setTextColor(getColor(R.color.panelTextSecondary))
        }
        val original = TextView(this).apply {
            text = parser.plainTextForDisplay(item.text)
            textSize = 13f
            setTextColor(getColor(R.color.panelTextPrimary))
            setPadding(0, 2.dp, 0, 6.dp)
        }
        row.addView(header)
        row.addView(original)
        val store = translations.getOrPut(item.id) { linkedMapOf() }
        translationLangs.forEach { lang ->
            row.addView(fieldLabel(lang.uppercase()))
            row.addView(translationField(store, lang))
        }
        return row
    }

    private fun fieldLabel(text: String): TextView = TextView(this).apply {
        this.text = text
        textSize = 10f
        setTextColor(getColor(R.color.panelTextSecondary))
        setPadding(0, 4.dp, 0, 1.dp)
    }

    private fun translationField(
        store: MutableMap<String, String>,
        lang: String
    ): EditText {
        return EditText(this).apply {
            setText(store[lang].orEmpty())
            hint = getString(R.string.ui_no_translation)
            textSize = 13f
            setTextColor(getColor(R.color.textPrimary))
            setHintTextColor(getColor(R.color.textSecondary))
            background = getDrawable(R.drawable.bg_panel)
            setPadding(12.dp, 8.dp, 12.dp, 8.dp)
            addTextChangedListener { store[lang] = it?.toString().orEmpty() }
        }
    }

    private fun exportTranslationJson() {
        if (translationItems.isEmpty()) {
            binding.statusText.text = getString(R.string.ui_extract_first)
            return
        }
        val rows = translationItems.map {
            CadBridge.TranslationRowJson(
                id = it.id, type = it.type, text = it.text, layer = it.layer,
                tr = translations[it.id].orEmpty().toMap()
            )
        }
        export(CadBridge.buildTranslationJson(rows).toByteArray(Charsets.UTF_8), "translations.json")
    }

    /**
     * Save a copy of the drawing with translation: [format] = "dxf" | "dwg", [lang] = any language tag. The words go into
     * the copy only: the open drawing keeps its own. Empty translation field means "keep original".
     */
    private fun saveTranslated(format: String, lang: String, allowLoss: Boolean = false) {
        val ed = editor
        if (ed == null || translationItems.isEmpty()) {
            binding.statusText.text = getString(R.string.ui_extract_first)
            return
        }
        // a text without a translation is not named: it keeps the words it has in the drawing now, not when it was read
        val texts = translationItems.mapNotNull { item ->
            translations[item.id]?.get(lang)?.takeIf { it.isNotBlank() }?.let { item.id to it }
        }.toMap()
        binding.statusText.text = getString(R.string.ui_preparing, format, lang.uppercase())
        val out = PendingExport.file(this, "$EXPORT_NAME.$format")
        worker.execute {
            val saved = ed.saveAs(format, out.absolutePath, allowLoss, texts = texts)
            onScreen {
                saved.onSuccess { reply ->
                    val base = (currentFileName ?: "drawing").substringBeforeLast('.')
                    withLeftOut(reply, out) {
                        askWhere(PendingExport(out), "${base}_${lang}.${format}")
                        binding.statusText.text =
                            if (format == "dwg") getString(R.string.tr_done_dwg, lang.uppercase()) else getString(R.string.tr_done_dxf, lang.uppercase())
                    }
                }.onFailure { e ->
                    binding.statusText.text = getString(R.string.tr_save_failed, DrawingEditor.message(e))
                    if (!allowLoss) offerLossy(e) { saveTranslated(format, lang, allowLoss = true) }
                }
            }
        }
    }

    /** The writer would drop objects (`lossy_save`): the person may say to save anyway. */
    private fun offerLossy(e: Throwable, anyway: () -> Unit) {
        if (!DrawingEditor.isLossy(e)) return
        AlertDialog.Builder(this)
            .setMessage(DrawingEditor.message(e).substringBefore(" Pass \"allow_loss\"")) // the rest is for an agent
            .setPositiveButton(getString(R.string.ed_save_anyway)) { _, _ -> anyway() }
            .setNegativeButton(getString(R.string.s0134), null)
            .show()
    }

    /** What the core could not write into a file it saved (`warnings` of the reply), in words; null when all of it is there. */
    private fun leftOut(reply: JSONObject): String? {
        val list = reply.optJSONArray("warnings") ?: return null
        // the core names the class of the other program, which tells the person nothing
        val types = (0 until list.length()).mapNotNull { list.optJSONObject(it)?.optString("type") }
            .groupingBy { if (typeLabel(it) == it) "UNKNOWN" else it }.eachCount()
        if (types.isEmpty()) return null
        return getString(R.string.save_left_out, listed(types))
    }

    /** [go] on with [file], which was written; when objects are missing from it, the person hears of it first and may stop. */
    private fun withLeftOut(reply: JSONObject, file: File, go: () -> Unit) {
        val text = leftOut(reply) ?: return go()
        val stop = {
            file.delete()
            binding.statusText.text = getString(R.string.save_stopped)
        }
        AlertDialog.Builder(this)
            .setMessage(text)
            .setPositiveButton(getString(R.string.ed_save_anyway)) { _, _ -> go() }
            .setNegativeButton(getString(R.string.s0134)) { _, _ -> stop() }
            .setOnCancelListener { stop() }
            .show()
    }

    /** Bytes made here (a picture, a translation file) on their way to the file that the person chooses. */
    private fun export(bytes: ByteArray, name: String) {
        val out = PendingExport.file(this, "$EXPORT_NAME.${name.substringAfterLast('.')}")
        worker.execute {
            val written = runCatching { out.writeBytes(bytes) }
            onScreen {
                written.onSuccess { askWhere(PendingExport(out), name) }
                    .onFailure { binding.statusText.text = getString(R.string.s0040, it.message ?: getString(R.string.s0475)) }
            }
        }
    }

    /** Text translation panel: extract texts, JSON, save in any target languages. */
    /** Settings panel: interface language picker and brief info. */
    /**
     * Save current drawing view as PNG (for render self-check).
     * The file goes to Downloads/cad_preview_<name>_<time>.png —
     * it can be opened and checked visually, including automatically.
     */
    private fun exportCanvasPng() {
        val canvasView = binding.dxfCanvasView
        if (canvasView.width == 0 || canvasView.height == 0) {
            binding.statusText.text = getString(R.string.s0045)
            return
        }
        val bitmap = android.graphics.Bitmap.createBitmap(
            canvasView.width, canvasView.height, android.graphics.Bitmap.Config.ARGB_8888
        )
        val c = android.graphics.Canvas(bitmap)
        c.drawColor(android.graphics.Color.rgb(18, 28, 44))
        canvasView.drawComplete(c)
        val bytes = java.io.ByteArrayOutputStream().use { out ->
            bitmap.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, out)
            out.toByteArray()
        }
        val baseName = (currentFileName ?: "drawing").substringBeforeLast('.')
        val safeName = baseName.map { if (it.isLetterOrDigit() || it == '_' || it == '-') it else '_' }.joinToString("")
        val ts = SimpleDateFormat("yyyyMMdd_HHmmss", Locale.US).format(Date())
        export(bytes, "cad_preview_${safeName}_${ts}.png")
        binding.statusText.text = getString(R.string.ui_png_ready)
    }
    private fun showSettingsPanel() {
        showSidePanel(binding.actionSettings, getString(R.string.action_settings))
        binding.sideContent.removeAllViews()
        val langLabels = arrayOf("English", "Русский", "中文", "Español (México)", "ไทย", getString(R.string.lang_system))
        val langCodes = arrayOf("en", "ru", "zh", "es", "th", "")
        val current = savedLanguage(this)
        val currentIndex = langCodes.indexOf(current).coerceAtLeast(0)
        langLabels.forEachIndexed { index, label ->
            val selected = index == currentIndex
            val row = actionRow(label, if (selected) Glyph(R.drawable.ic_check, R.string.tip_language) else null) {
                val code = langCodes[index]
                if (code != current) changeLanguage(code)
            }
            row.isSelected = selected
            binding.sideContent.addView(row)
        }
        binding.sideContent.newGroup()
        binding.sideContent.addView(actionRow(R.string.ui_save_png) { exportCanvasPng() })
        binding.sideContent.addView(actionRow(R.string.inbox_title) {
            startActivity(Intent(this, InboxActivity::class.java))
        })
        binding.sideContent.addView(actionRow(R.string.api_menu_row) {
            startActivity(Intent(this, ApiActivity::class.java))
        })
        binding.sideContent.newGroup()
        binding.sideContent.addView(actionRow(R.string.ui_view_readme) { showReadmeDialog() })
        binding.sideContent.addView(actionRow(R.string.ui_link_github) { openWebLink(AppInfoUi.GITHUB) })
        binding.sideContent.addView(actionRow(R.string.ui_link_tg_channel) { openWebLink(AppInfoUi.TG_CHANNEL) })
        binding.sideContent.addView(actionRow(R.string.ui_link_tg_chat) { openWebLink(AppInfoUi.TG_CHAT) })
        binding.sideContent.newGroup()
        binding.sideContent.addView(actionRow(AppInfoUi.buildLine(this), Glyph(R.drawable.ic_copy, R.string.build_tip)) {
            binding.statusText.text = AppInfoUi.copyBuild(this)
        })
    }
    /** Show the full README + license text in a scrollable dialog: headings, bullets, bold, links. */
    private fun showReadmeDialog() = AppInfoUi.showReadme(this)

    private fun openWebLink(url: String) {
        if (!AppInfoUi.openLink(this, url)) binding.statusText.text = getString(R.string.ui_cannot_open_link, url)
    }
    /** Dialog to add a target translation language code (any language). */
    private fun showAddLanguageDialog() {
        val input = EditText(this).apply {
            hint = getString(R.string.ui_lang_code_hint)
            textSize = 14f
            setTextColor(getColor(R.color.textPrimary))
            setHintTextColor(getColor(R.color.textSecondary))
            background = getDrawable(R.drawable.bg_panel)
            setPadding(12.dp, 8.dp, 12.dp, 8.dp)
            inputType = android.text.InputType.TYPE_CLASS_TEXT
        }
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.ui_add_lang))
            .setView(input)
            .setPositiveButton(android.R.string.ok) { _, _ ->
                val code = input.text.toString().trim().lowercase().replace("_", "-")
                when {
                    code.isEmpty() -> binding.statusText.text = getString(R.string.ui_lang_code_empty)
                    translationLangs.contains(code) ->
                        binding.statusText.text = getString(R.string.ui_lang_already, code.uppercase())
                    else -> {
                        translationLangs.add(code)
                        showTranslationPanel()
                        binding.statusText.text = getString(R.string.ui_lang_added, code.uppercase())
                    }
                }
            }
            .setNegativeButton(android.R.string.cancel, null)
            .show()
    }
    private fun showTranslationPanel() {
        showSidePanel(null, getString(R.string.ui_translation_panel))
        binding.sideContent.removeAllViews()
        binding.sideContent.addView(sectionTitle(getString(R.string.ui_translation_panel)))
        binding.sideContent.addView(entryView(getString(R.string.ui_file), currentFileName ?: "-"))
        binding.sideContent.addView(actionRow(R.string.ui_extract) { extractTranslationTexts() })
        binding.sideContent.addView(actionRow(R.string.ui_load_json) {
            translationImport.launch(arrayOf("application/json", "text/plain", "*/*"))
        })
        binding.sideContent.addView(actionRow(R.string.ui_export_json) { exportTranslationJson() })
        binding.sideContent.addView(actionRow(R.string.ui_add_lang) { showAddLanguageDialog() })
        binding.sideContent.addView(sectionTitle(getString(R.string.ui_save_with)))
        val saveLangs = translationLangs.toList()
        saveLangs.forEachIndexed { index, lang ->
            val dxfLabel = getString(R.string.ui_save_dxf_lang, lang.uppercase())
            val dwgLabel = getString(R.string.ui_save_dwg_lang, lang.uppercase())
            if (index == 0) {
                binding.sideContent.addView(primaryActionRow(dxfLabel, ButtonGlyphs.saveTranslated) { saveTranslated("dxf", lang) })
            } else {
                binding.sideContent.addView(actionRow(dxfLabel, ButtonGlyphs.saveTranslated) { saveTranslated("dxf", lang) })
            }
            binding.sideContent.addView(actionRow(dwgLabel, ButtonGlyphs.saveTranslated) { saveTranslated("dwg", lang) })
        }
        binding.sideContent.addView(
            TextView(this).apply {
                text = getString(R.string.ui_dwg_warn)
                textSize = 11f
                setTextColor(getColor(R.color.panelTextSecondary))
                setPadding(12.dp, 6.dp, 12.dp, 10.dp)
            }
        )
        binding.sideContent.addView(sectionTitle(getString(R.string.ui_drawing_texts)))
        translationRowsContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            )
        }
        binding.sideContent.addView(translationRowsContainer)
        renderTranslationRows()
    }

    private fun filterVisibleLayers(document: DxfDocument): DxfDocument {
        val hiddenLayers = layers.hidden
        val filteredEntities = document.entities.filter { entity ->
            entity.layer == null || entity.layer !in hiddenLayers
        }
        val filteredLayerInfos = document.layerInfos.filter { it.name !in hiddenLayers }
        return document.copy(
            entities = filteredEntities,
            layerInfos = filteredLayerInfos
        )
    }

    /** The reading of a folder or the search that the panel "Files" shows; another one puts an end to it. */
    private var fileTask = TreeFolder.Task()

    private fun nextFileTask(): TreeFolder.Task {
        fileTask.stop = true
        return TreeFolder.Task().also { fileTask = it }
    }

    private fun renderAllFiles() {
        val root = libraryStore.getTreeRootUri()?.let(Uri::parse)
        if (root == null) {
            binding.sideContent.addView(actionRow(R.string.s0092) { openDocumentTree.launch(null) })
            return
        }
        val path = libraryStore.browsePath()
        fun go(to: List<Uri>) {
            libraryStore.setBrowsePath(to)
            renderFilePanel()
        }
        if (path.isNotEmpty()) binding.sideContent.addView(actionRow(R.string.s0142) { go(path.dropLast(1)) })
        val wait = panelNote(getString(R.string.files_reading))
        binding.sideContent.addView(wait)
        val task = nextFileTask()
        TreeFolder.thread.execute {
            if (task.stop) return@execute
            val read = runCatching { TreeFolder.list(this, path.lastOrNull() ?: root) }
            onScreen {
                if (task.stop || wait.parent == null) return@onScreen
                binding.sideContent.removeView(wait)
                val items = read.getOrElse {
                    binding.sideContent.addView(panelNote(getString(R.string.files_unreadable)))
                    binding.sideContent.addView(actionRow(R.string.s0092) { openDocumentTree.launch(null) })
                    return@onScreen
                }.filter { it.isFolder || libraryStore.isSupportedCadFile(it.name) }
                GrowingRows(binding.sideContent, items.size) { i ->
                    val item = items[i]
                    if (item.isFolder) listRow(getString(R.string.s0145, item.name)) { go(path + item.uri) }
                    else listRow(item.name.ifBlank { getString(R.string.s0033) }) { openUri(item.uri, persistPermission = false) }
                }
            }
        }
    }

    /** A line of the panel that only says something. */
    private fun panelNote(words: String): TextView = TextView(this).apply {
        text = words
        textSize = 13f
        setTextColor(getColor(R.color.panelTextSecondary))
        setPadding(12.dp, 10.dp, 12.dp, 10.dp)
    }

    private fun renderSearchPanel() {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            val params = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            )
            params.bottomMargin = 10.dp
            layoutParams = params
        }
        val input = EditText(this).apply {
            hint = getString(R.string.s0147)
            setText(lastSearchQuery)
            setTextColor(getColor(R.color.textPrimary))
            setHintTextColor(getColor(R.color.textSecondary))
            background = getDrawable(R.drawable.bg_input)
            setPadding(12.dp, 10.dp, 12.dp, 10.dp)
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        val button = CadUi.pill(this, getString(R.string.s0148), CadUi.Look.PRIMARY, ButtonGlyphs.of(R.string.s0148)) {
            lastSearchQuery = input.text?.toString().orEmpty().trim()
            performSearch(lastSearchQuery)
        }.apply {
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { marginStart = 8.dp }
        }
        row.addView(input)
        row.addView(button)
        binding.sideContent.addView(row)
    }

    private fun performSearch(query: String) {
        val root = libraryStore.getTreeRootUri()?.let(Uri::parse)
        if (root == null) {
            binding.statusText.text = getString(R.string.s0151)
            return
        }
        if (query.isBlank()) {
            binding.statusText.text = getString(R.string.s0152)
            return
        }
        binding.statusText.text = getString(R.string.s0153, query)
        renderFilePanel()
        val task = nextFileTask()
        // what was found up to here is shown, as at the end of the search
        val stop = actionRow(R.string.files_stop) { task.stop = true }
        binding.sideContent.addView(stop)
        val words = query.lowercase(Locale.getDefault())
        TreeFolder.thread.execute {
            val found = TreeFolder.search(this, root, task) { libraryStore.isSupportedCadFile(it) && it.lowercase(Locale.getDefault()).contains(words) }
            onScreen {
                if (fileTask !== task || currentPanelTab != FilePanelTab.SEARCH || !stop.isShown) return@onScreen
                renderFilePanel()
                GrowingRows(binding.sideContent, found.size) { i -> listRow(found[i].name) { openUri(found[i].uri, persistPermission = false) } }
                binding.statusText.text = getString(R.string.s0157, found.size)
            }
        }
    }

    private fun toggleOrientation() {
        requestedOrientation = if (requestedOrientation == ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE) {
            ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        } else {
            ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE
        }
        binding.statusText.text = if (requestedOrientation == ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE) {
            getString(R.string.s0158)
        } else {
            getString(R.string.s0159)
        }
    }

    private fun returnToHome() {
        // Remember last file so the user can return to the drawing
        OpenDrawing.lastUri = currentUri
        currentParsed = null
        currentPreviewDocument = null
        currentSelection = null
        currentUri = null
        currentFileName = null
        layers.reset(emptyList())
        setMeasureMode(MeasureMode.NONE)
        binding.fileNameText.text = getString(R.string.no_file)
        binding.statusText.text = getString(R.string.status_idle)
        binding.dxfCanvasView.clearSelection(notify = false)
        updateChips()
        showEmpty()
    }

    private fun showLayerPanel() {
        val document = currentPreviewDocument ?: run {
            binding.statusText.text = getString(R.string.s0045)
            return
        }
        showSidePanel(binding.actionLayers, getString(R.string.panel_layers))
        panelAgain = { showLayerPanel() }
        binding.sideContent.removeAllViews()
        // H3: view fitting. The first row always works (also resets zoom/pan, which
        // had no UI before); the second one exists only when the scene carries a robust
        // viewport (`viewBoundsOverride`), i.e. when far-away objects were left out.
        binding.sideContent.addView(actionRow(R.string.ui_fit_drawing) {
            binding.dxfCanvasView.setFitAll(false)
            binding.statusText.text = getString(R.string.ui_fit_drawing_status)
            hideSidePanel()
        })
        if (document.viewBoundsOverride != null) {
            binding.sideContent.addView(actionRow(R.string.ui_fit_all) {
                binding.dxfCanvasView.setFitAll(true)
                binding.statusText.text = getString(R.string.ui_fit_all_status)
                hideSidePanel()
            })
        }
        // С30: the paper sheets of the drawing (layouts with their viewports), to look at
        if (editor != null) binding.sideContent.addView(actionRow(R.string.c30_sheets) { askSheet() })
        // Line weights: the lines are drawn with the weight the file gives them (on by default, remembered).
        binding.sideContent.addView(modeRow(R.string.ui_lineweights, binding.dxfCanvasView.lineWeightsOn) {
            val on = !binding.dxfCanvasView.lineWeightsOn
            binding.dxfCanvasView.lineWeightsOn = on
            prefs(this).edit().putBoolean(KEY_LINE_WEIGHTS, on).apply()
            showLayerPanel()
        })
        binding.sideContent.addView(modeRow(R.string.tool_loupe, Loupe.isOn(this)) {
            Loupe.set(this, !Loupe.isOn(this))
            showLayerPanel()
        })
        // С28: the numbers of the drawing screen (frames, touches, snapping) into a file
        binding.sideContent.addView(actionRow(R.string.viewer_fps_test) { runDrawingFpsTest() })
        binding.sideContent.addView(actionRow(R.string.s0172) {
            layers.chooseAll(document.layers, drawn = true)
            binding.dxfCanvasView.setHiddenLayers(layers.hidden)
            showLayerPanel()
        })
        binding.sideContent.addView(actionRow(R.string.s0173) {
            layers.chooseAll(document.layers, drawn = false)
            binding.dxfCanvasView.setHiddenLayers(layers.hidden)
            showLayerPanel()
        })
        val hidden = layers.hidden
        document.layers.forEach { layer ->
            val layerInfo = document.layerInfos.firstOrNull { it.name == layer }
            val entityCount = document.entityCountByLayer[layer] ?: 0
            val check = CheckBox(this).apply {
                setTextColor(getColor(R.color.panelTextPrimary))
                text = listOfNotNull(
                    layer,
                    counted(R.plurals.objects_count, entityCount),
                    getString(R.string.s0175).takeIf { layerInfo?.isOff == true },
                    getString(R.string.s0176).takeIf { layerInfo?.isFrozen == true },
                ).joinToString(" · ")
                isChecked = layer !in hidden
                setOnCheckedChangeListener { _, checked ->
                    layers.choose(layer, checked)
                    binding.dxfCanvasView.setHiddenLayers(layers.hidden)
                }
            }
            binding.sideContent.addView(check)
        }
    }

    private fun showMeasurePanel() {
        if (currentPreviewDocument == null) {
            binding.statusText.text = getString(R.string.s0045)
            return
        }
        showSidePanel(binding.actionMeasure, getString(R.string.action_measure))
        panelAgain = { showMeasurePanel() }
        binding.sideContent.removeAllViews()
        val autoDimensionCheck = CheckBox(this).apply {
            text = getString(R.string.s0181)
            isChecked = binding.dxfCanvasView.isAutoDimensionEnabled()
            setTextColor(getColor(R.color.panelTextPrimary))
            setOnCheckedChangeListener { _, checked ->
                binding.dxfCanvasView.setAutoDimensionEnabled(checked)
                binding.statusText.text = if (checked) {
                    getString(R.string.s0046, binding.dxfCanvasView.autoDimensionSummary().orEmpty())
                } else {
                    getString(R.string.s0047)
                }
                showMeasurePanel()
            }
        }
        binding.sideContent.addView(autoDimensionCheck)
        binding.dxfCanvasView.autoDimensionSummary()?.let { summary ->
            binding.sideContent.addView(infoLine(getString(R.string.s0182), summary))
        }
        binding.sideContent.newGroup()
        // A tool that is on is put down by touching it again (or by Stop on the sheet, or by Back).
        binding.sideContent.addView(modeRow(R.string.s0184, selected = measureMode == MeasureMode.DISTANCE) {
            toggleMeasure(MeasureMode.DISTANCE)
            showMeasurePanel()
        })
        binding.sideContent.addView(modeRow(R.string.s0186, selected = measureMode == MeasureMode.ANGLE) {
            toggleMeasure(MeasureMode.ANGLE)
            showMeasurePanel()
        })
        binding.sideContent.addView(modeRow(R.string.s0188, selected = measureMode == MeasureMode.AREA) {
            toggleMeasure(MeasureMode.AREA)
            showMeasurePanel()
        })
        binding.sideContent.newGroup()
        binding.sideContent.addView(primaryActionRow(R.string.s0198) { showCadEditPanel() })
        if (underlay.isThere) binding.sideContent.addView(actionRow(R.string.ul_title) { underlay.open() })
        currentSession?.let { id ->
            binding.sideContent.addView(actionRow(R.string.cmp_title) { CompareActivity.start(this, id, OpenDrawing.fileName.orEmpty(), currentUri, model = false) })
        }
        if (editor != null) {
            binding.sideContent.newGroup()
            binding.sideContent.addView(actionRow(R.string.nt_title) { notes.open() })
            binding.sideContent.addView(actionRow(R.string.pl_open) { printOut() })
        }
        if (editor != null && sheet == null) addSheetTools(binding.sideContent)
    }

    /** The tools for what is drawn already: one touch away from the sheet. */
    private fun addSheetTools(sc: SideColumn) {
        sc.newGroup()
        sc.addView(actionRow(R.string.tool_group) { chooseMany() })
        sc.addView(actionRow(R.string.tool_trim) { openTool { CutTool(it) } })
        sc.addView(actionRow(R.string.tool_extend) { openTool { CutTool(it, longer = true) } })
        sc.addView(actionRow(R.string.tool_fillet) { openTool { CornerTool(it) } })
        sc.addView(actionRow(R.string.tool_parallel) { openTool { ParallelTool(it) } })
        sc.addView(actionRow(R.string.tool_stretch) { openTool { StretchTool(it) } })
        sc.addView(dimensionRow())
        sc.newGroup()
        sc.addView(actionRow(R.string.tool_text) { textPanel.open() })
        sc.addView(actionRow(R.string.tool_blocks) { blocksPanel.open() })
        if (!isSketch()) sc.addView(actionRow(R.string.tool_walls) { openTool { WallsTool(it, { currentPreviewDocument?.layers.orEmpty().toList() }, ::sketchOf) } })
    }

    /** A house sketch from the walls that were found on the plan: a drawing of its own, the plan is left as it is. */
    private fun sketchOf(found: FoundWalls, left: Set<String>) {
        val name = (currentFileName ?: getString(R.string.sk_new_default)).substringBeforeLast('.') + " - " + getString(R.string.sk_new_default)
        val edits = found.edits(left) { getString(R.string.tool_walls_room, it) }
        guardUnsaved {
            tools.close()
            createDrawing(name, "house_sketch", first = { ed -> ed.batch(edits).getOrThrow() }) { binding.statusText.text = getString(R.string.tool_walls_made, currentFileName.orEmpty()) }
        }
    }

    private fun dimensionRow(): View =
        actionRow(R.string.tool_dimension) { openTool { DimensionTool(it) { drawLayer?.takeIf { l -> l in drawLayers() } ?: "0" } } }

    /** Turn the measuring tool [mode] on, or off when it is the one that is on already. */
    private fun toggleMeasure(mode: MeasureMode) {
        setMeasureMode(if (measureMode == mode) MeasureMode.NONE else mode)
    }

    /**
     * The one place that changes the measuring tool: the canvas, the buttons on the sheet and the status line follow it,
     * so the tool cannot stay on in one place while another place thinks it is off.
     */
    private fun setMeasureMode(mode: MeasureMode) {
        val wasOn = measureMode != MeasureMode.NONE
        if (mode != MeasureMode.NONE) tools.close()
        measureMode = mode
        updateStepButtons()
        val canvas = binding.dxfCanvasView
        canvas.setMeasureMode(mode)
        if (mode == MeasureMode.AREA) canvas.setAreaAutoClose(areaAutoClose)
        if (mode == MeasureMode.NONE) {
            measureBar?.hide()
            if (wasOn) binding.statusText.text = getString(R.string.s0191)
            return
        }
        val bar = measureBar ?: MeasureBar(this, binding.viewerHost, this).also { measureBar = it }
        bar.show(mode, areaAutoClose)
        binding.statusText.text = getString(
            when (mode) {
                MeasureMode.DISTANCE -> R.string.s0185
                MeasureMode.ANGLE -> R.string.s0187
                else -> R.string.s0189
            }
        )
    }

    override fun onMeasureStop() = setMeasureMode(MeasureMode.NONE)

    override fun onMeasureUndo() = binding.dxfCanvasView.undoMeasurementStep()

    override fun onMeasureClear() = binding.dxfCanvasView.clearMeasurement()

    override fun onMeasureFinishArea() = binding.dxfCanvasView.completeAreaMeasurement()

    override fun onMeasureToggleAutoClose() {
        areaAutoClose = !areaAutoClose
        binding.dxfCanvasView.setAreaAutoClose(areaAutoClose)
        measureBar?.show(measureMode, areaAutoClose)
    }

    // ==================== Editing of the open drawing (Rust session, phase 6A) ====================
    // Every change is an API request on the session (DrawingEditor); the canvas is rebuilt from its scene.
    // Nothing is kept in a Kotlin document, so what is saved is what is on the screen.

    private var selectedHandle: String? = null

    private val uiHandler = Handler(Looper.getMainLooper())
    private val pollAgent = object : Runnable {
        override fun run() {
            val ed = editor ?: return
            worker.execute {
                val st = ed.status().getOrNull()
                if (st != null && editor === ed) checkSourceFile(ed, st)
                if (st != null) onScreen {
                    if (editor === ed) {
                        showSteps(st)
                        notes.look()
                    }
                }
                if (st != null && editor === ed && st.rev != lastRev && tries.now()) {
                    val doc = ed.scene(currentFileName ?: "drawing").getOrNull()
                    tries.done(doc != null)
                    if (doc != null) {
                        lastRev = doc.rev ?: st.rev // the agent may have gone on since [st]
                        edited(ed) {
                            applyScene(doc)
                            binding.statusText.text = getString(R.string.ed_agent_changed)
                            autosaveOwnDrawing(ed)
                        }
                    }
                }
            }
            uiHandler.postDelayed(this, 1000)
        }
    }

    private val tries = Tries()

    /** Looks now whether an agent has changed the drawing, and every second from now on as long as the screen is seen. */
    private fun look() {
        uiHandler.removeCallbacks(pollAgent)
        if (seen) uiHandler.post(pollAgent)
    }

    /** The last [DrawingEditor.Status] of the open drawing: is there a step to undo, one to do again? */
    private var steps: DrawingEditor.Status? = null

    private fun showSteps(status: DrawingEditor.Status?) {
        if (status?.canUndo == steps?.canUndo && status?.canRedo == steps?.canRedo) return
        steps = status
        updateStepButtons()
    }

    /**
     * "Undo" and "Redo" over the sheet. They rest while a finger draws, moves an object or measures (a step would take the
     * drawing away from under it), and on a paper sheet, which is only looked at.
     */
    /** A finger draws, measures, moves or shows something on the sheet: what that needs lies at the bottom of it. */
    private val isBusy: Boolean
        get() = drawing != null || measureMode != MeasureMode.NONE || binding.dxfCanvasView.isMoving || placeAsked != null

    private fun updateStepButtons() {
        if (isBusy || tools.isOn) answers.covered(true) else if (binding.sidePanel.visibility != View.VISIBLE) answers.covered(false)
        val free = editor != null && sheet == null && !isBusy
        for ((button, can) in listOf(binding.btnUndo to (steps?.canUndo == true), binding.btnRedo to (steps?.canRedo == true))) {
            button.isEnabled = free && can
            button.alpha = if (button.isEnabled) 1f else 0.45f
        }
    }

    /** A step of the history from the buttons over the sheet: the drawing changes and the side panel stays as it is. */
    private fun stepOnSheet(@StringRes label: Int, step: (DrawingEditor) -> Result<JSONObject>) =
        runEdit(getString(label), stay = true, block = step)

    /**
     * The session of [ed] has an edit that no file has, and [lastRev] counts it: [show] puts it on the screen. When this
     * screen is gone by now, the one in its place sees by [NOT_SHOWN] that it has to read the drawing again.
     */
    private fun edited(ed: DrawingEditor, show: () -> Unit) = runOnUiThread {
        if (editor !== ed) return@runOnUiThread
        edited(true)
        if (isDestroyed) lastRev = NOT_SHOWN else show()
    }

    // ---- the file under the session changed (stage С4.5)

    @Volatile private var rereading = false
    private var fileChangedBar: View? = null

    /**
     * The poll's look at the file that this session was read from (a file of an exchange folder only). [st] says that
     * its length or time changed; the hash says whether it is another file. Worker thread.
     */
    private fun checkSourceFile(ed: DrawingEditor, st: DrawingEditor.Status) {
        if (!st.diskChanged || rereading || fileChangedBar != null) return
        val uri = currentUri ?: return
        val file = SceneLoader.apiFileOf(this, uri) ?: return
        if (System.currentTimeMillis() - file.lastModified() < 700L) return // still being written: look again next second
        val sha = runCatching { ApiRouter.sha256(file) }.getOrNull() ?: return
        if (sha == st.sourceSha256 || sha == ignoredSha) return
        onScreen {
            if (editor !== ed || rereading || fileChangedBar != null || drawing != null) return@onScreen
            if (st.unsaved) showFileChangedBar(uri, sha) else rereadSource(uri, sha)
        }
    }

    /**
     * The file is read again into a new session that takes the place of the old one: the zoom, the move of the sheet and
     * the selected element stay. With unsaved edits this is "open the new version": they are dropped. A file that cannot
     * be read leaves the old session as it is, and is not tried again until it changes once more.
     */
    private fun rereadSource(uri: Uri, sha: String) {
        hideFileChangedBar()
        rereading = true
        val keep = selectedHandle
        val name = currentFileName ?: getString(R.string.s0033)
        val exchangeName = apiNameOf(uri)
        worker.execute {
            val known = exchangeName?.let { ExchangeInbox.Known.of(ApiRuntime.apiDir(this), it) }
            val read = runCatching { parser.parse(uri, name) }
            runOnUiThread {
                rereading = false
                val parsed = read.getOrNull()
                val doc = when (parsed) {
                    is ParsedCadFile.Dxf -> parsed.document
                    is ParsedCadFile.Dwg -> parsed.document
                    null -> null
                }
                val session = parsed?.sessionId
                if (parsed == null || doc == null || session == null || currentUri != uri || isDestroyed) {
                    // unreadable, or another file (or another screen) is there by now: nothing is replaced
                    session?.let { OpenDrawing.closeSession(it) }
                    if (currentUri == uri && !isDestroyed) {
                        ignoredSha = sha
                        binding.statusText.text = getString(R.string.ext_unreadable)
                    }
                    return@runOnUiThread
                }
                adoptSession(session)
                editor?.has(doc)
                OpenDrawing.known = known
                currentParsed = parsed
                applyScene(doc)
                binding.statusText.text = getString(R.string.ext_reread)
                if (keep != null) {
                    pendingSelect = keep
                    applyPendingSelect()
                }
            }
        }
    }

    /** The strip: the file changed under a session that has edits. Nothing happens until the person chooses. */
    private fun showFileChangedBar(uri: Uri, sha: String) {
        hideFileChangedBar()
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundResource(R.drawable.bg_warning)
            setPadding(14.dp, 8.dp, 10.dp, 8.dp)
            addView(TextView(context).apply {
                text = getString(R.string.ext_changed)
                textSize = 13f
                setTextColor(context.getColor(R.color.textPrimary))
            })
            val gap = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT)
            addView(
                CadUi.pill(context, getString(R.string.ext_open_new), CadUi.Look.PRIMARY, ButtonGlyphs.of(R.string.ext_open_new)) {
                    rereadSource(uri, sha)
                },
                LinearLayout.LayoutParams(gap).apply { marginStart = 12.dp }
            )
            addView(
                CadUi.pill(context, getString(R.string.ext_keep_mine), CadUi.Look.NORMAL, ButtonGlyphs.of(R.string.ext_keep_mine)) {
                    ignoredSha = sha
                    hideFileChangedBar()
                },
                LinearLayout.LayoutParams(gap).apply { marginStart = 8.dp }
            )
        }
        binding.viewerHost.addView(
            bar,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT,
                FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.TOP or Gravity.CENTER_HORIZONTAL
            ).apply { topMargin = UNDER_THE_ROW.dp }
        )
        fileChangedBar = bar
    }

    private fun hideFileChangedBar() {
        fileChangedBar?.let { binding.viewerHost.removeView(it) }
        fileChangedBar = null
    }

    /** A new session is on the screen: build its editor, show it to agents, start watching for their edits. */
    private fun attachEditor(session: Long?) {
        tools.close()
        selectedHandle = null
        dirty = false
        lastRev = 0L
        editor = session?.let { DrawingEditor(it) }
        showSteps(null)
        ignoredSha = null
        OpenDrawing.known = null
        hideFileChangedBar()
        // С30: a new drawing opens on its model
        sheet = null
        sheetOwn = emptySet()
        sheetModel = null
        sheetBar?.let { binding.viewerHost.removeView(it) }
        sheetBar = null
        // С25/С26: a new drawing starts with nothing highlighted, on the first storey of a sketch
        binding.dxfCanvasView.emphasis = null
        emphasisBar?.let { binding.viewerHost.removeView(it) }
        emphasisBar = null
        sketchStorey = 1
        binding.dxfCanvasView.faintLayer = null
        editor?.let { ed -> worker.execute { ed.share() } }
        watchEditor()
    }

    /** The canvas works with the editor of the open drawing, and this screen looks every second whether an agent changed it. */
    private fun watchEditor() {
        uiHandler.removeCallbacks(pollAgent)
        binding.dxfCanvasView.core = editor
        val ed = editor ?: return
        worker.execute {
            val st = ed.status().getOrNull()
            onScreen { if (editor === ed) showSteps(st) }
        }
        if (seen) uiHandler.postDelayed(pollAgent, 1000)
        binding.dxfCanvasView.post { refreshSketch() }
    }

    /**
     * An edit made the scene new: it replaces the old one in place, the zoom and the move of the sheet stay, and so does
     * what the person hid or showed in the panel "View" ([LayerVisibility]).
     */
    private fun applyScene(doc: DxfDocument) {
        if (sheet != null) {
            // the model changed (an edit, a new version of the file): the sheet gives way to it
            sheet = null
            sheetOwn = emptySet()
            sheetModel = null
            sheetBar?.let { binding.viewerHost.removeView(it) }
            sheetBar = null
            binding.dxfCanvasView.core = editor
            dressSheet(doc)
        }
        currentPreviewDocument = doc
        currentParsed = when (val parsed = currentParsed) {
            is ParsedCadFile.Dxf -> ParsedCadFile.Dxf(doc, parsed.sessionId)
            is ParsedCadFile.Dwg -> parsed.copy(document = doc)
            null -> ParsedCadFile.Dxf(doc, currentSession)
        }
        currentSelection = null
        layers.update(switchedOff(doc))
        binding.dxfCanvasView.setDocument(doc, keepView = true)
        binding.dxfCanvasView.setHiddenLayers(layers.hidden)
        binding.dxfCanvasView.clearSelection(notify = false)
        updateChips()
        refreshSketch()
        tools.sheetChanged()
    }

    /**
     * One edit: [block] asks the session, then the scene is read again and shown. [label] is what the status line
     * says. After it the created object (or the same object, if it still exists) is shown; with [reselect] false the
     * tools panel comes back instead; with [stay] no other panel opens. [onDone] runs after a successful edit.
     */
    private fun runEdit(
        label: String,
        reselect: Boolean = true,
        onDone: (() -> Unit)? = null,
        stay: Boolean = false,
        block: (DrawingEditor) -> Result<JSONObject>
    ) {
        val ed = editor ?: run {
            binding.statusText.text = getString(R.string.ed_no_doc)
            return
        }
        worker.execute {
            block(ed).onSuccess { reply ->
                lastRev = reply.optLong("rev", lastRev)
                val scene = ed.scene(currentFileName ?: "drawing")
                lastRev = scene.getOrNull()?.rev ?: NOT_SHOWN // read again at the next look
                val status = ed.status().getOrNull()
                edited(ed) {
                    showSteps(status)
                    scene.onSuccess { doc ->
                        applyScene(doc)
                        binding.statusText.text = getString(R.string.ed_done, label)
                        autosaveOwnDrawing(ed)
                        if (!stay) afterEdit(reply, reselect) else if (binding.sidePanel.visibility == View.VISIBLE) panelAgain?.invoke()
                        onDone?.invoke()
                    }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
                }
            }.onFailure { onScreen { binding.statusText.text = DrawingEditor.message(it) } }
        }
    }

    private fun afterEdit(reply: JSONObject, reselect: Boolean) {
        val created = reply.optJSONArray("created")
        val deleted = reply.optJSONArray("deleted")
        val gone = HashSet<String>()
        if (deleted != null) for (i in 0 until deleted.length()) gone += deleted.optString(i)
        val fresh = created?.optString(0)?.takeIf { it.isNotBlank() }
        val next = fresh ?: selectedHandle?.takeIf { it !in gone }
        if (reselect && next != null) {
            showObject(next)
        } else {
            selectedHandle = null
            showCadEditPanel()
        }
    }

    private fun guardUnsaved(proceed: () -> Unit) {
        if (!dirty) {
            proceed()
            return
        }
        // the app's own drawing is only on its way to its file
        if (ownDrawingFile() != null) {
            worker.execute {
                Keeper.finish()
                onScreen { if (dirty) askUnsaved(proceed) else proceed() }
            }
            return
        }
        askUnsaved(proceed)
    }

    private fun askUnsaved(proceed: () -> Unit) {
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.ed_unsaved_title))
            .setMessage(getString(R.string.ed_unsaved_text))
            // [dirty] stays until the drawing is really closed: what follows may fail and leave it open
            .setPositiveButton(getString(R.string.ed_leave)) { _, _ -> proceed() }
            .setNegativeButton(getString(R.string.ed_stay), null)
            .show()
    }

    private fun askForm(
        title: String,
        fields: List<FormField>,
        okLabel: String = getString(R.string.ed_apply),
        onOk: (JSONObject) -> Unit
    ) {
        val form = EditForm(this, fields)
        FormDialog.show(this, title, form, okLabel, getString(R.string.s0134)) {
            form.collect()
                .onSuccess { onOk(it) }
                .onFailure { binding.statusText.text = getString(R.string.ed_bad_number, it.message ?: "") }
        }
    }

    private fun numField(key: String, label: Int, initial: String = "") =
        FormField(key, getString(label), FormField.Kind.NUMBER, initial)

    private fun intField(key: String, label: Int, initial: String = "") =
        FormField(key, getString(label), FormField.Kind.INT, initial)

    private fun pointField(key: String, label: Int, initial: String = "") =
        FormField(key, getString(label), FormField.Kind.POINT, initial)

    private fun textField(key: String, label: Int, initial: String = "") =
        FormField(key, getString(label), FormField.Kind.TEXT, initial)

    private fun flagField(key: String, label: Int, initial: Boolean) =
        FormField(key, getString(label), FormField.Kind.FLAG, initial.toString())

    private fun geomLabel(key: String): String = when (key) {
        "start" -> getString(R.string.ed_f_start)
        "end" -> getString(R.string.ed_f_end)
        "center" -> getString(R.string.ed_f_center)
        "radius" -> getString(R.string.ed_f_radius)
        "a0" -> getString(R.string.ed_f_a0)
        "a1" -> getString(R.string.ed_f_a1)
        "pts" -> getString(R.string.ed_f_pts)
        "closed" -> getString(R.string.ed_f_closed)
        "p1" -> getString(R.string.ed_f_p1)
        "p2" -> getString(R.string.ed_f_p2)
        "sides" -> getString(R.string.ed_f_sides)
        "major" -> getString(R.string.ed_f_major)
        "ratio" -> getString(R.string.ed_f_ratio)
        "at" -> getString(R.string.ed_f_at)
        "height" -> getString(R.string.ed_f_height)
        "rot" -> getString(R.string.ed_f_rot)
        "text" -> getString(R.string.ed_f_text)
        "width" -> getString(R.string.ed_f_width)
        "offset" -> getString(R.string.ed_f_offset)
        "kind" -> getString(R.string.ed_f_kind)
        "layer" -> getString(R.string.ed_f_layer)
        "elevation" -> getString(R.string.ed_f_elevation)
        else -> key
    }

    private fun typeLabel(type: String): String = ObjectText.typeName(type) { id, args -> getString(id, *args) }

    // ---- the selected object

    override fun onSelectionChanged(selection: Picked?) {
        currentSelection = selection
        if (selection == null) {
            selectedHandle = null
            showNumbers()
            return
        }
        if (sheet != null) {
            showSheetPick(selection)
            return
        }
        val target = DrawingEditor.targetOf(selection.handle)
        if (editor != null && target != null) {
            showObject(target)
            return
        }
        // No live session (a document without one): only what the canvas knows.
        showSidePanel(null, getString(R.string.ed_selected))
        binding.sideContent.removeAllViews()
        binding.sideContent.addView(infoLine(getString(R.string.s0213), typeLabel(selection.kind)))
        binding.sideContent.addView(infoLine(getString(R.string.s0214), selection.layer ?: getString(R.string.s0215)))
    }

    /**
     * [gone]: what to do when the drawing has no such object any more; without it that is an error to tell. A room of a
     * sketch comes as a room, unless it is wanted [asObject].
     */
    private fun showObject(handle: String, asObject: Boolean = false, gone: (() -> Unit)? = null) {
        val ed = editor ?: return
        selectedHandle = handle
        val apiName = apiNameOf(currentUri) // a drawing of an exchange folder may have its 3D model beside it
        worker.execute {
            val info = ed.get(handle)
            // what can be measured (a line, a circle, a closed polyline ...) shows its length / perimeter / area
            val measured = if (info.isSuccess) ed.measure(handle).getOrNull() else null
            val curves = info.getOrNull()?.optString("block")?.ifBlank { null }?.let { ed.lineCirclesOf(it).getOrNull() } ?: 0
            // the `.ifc` of the same folder that holds this element's GlobalId (stage С4.6)
            val model = info.getOrNull()?.let { ObjectText.guid(it) }?.let { g ->
                apiName?.let { ExchangeInbox.ifcWithGuid(ApiRuntime.apiDir(this), it, g) }
            }
            onScreen {
                info.onSuccess {
                    val room = if (asObject) null else roomOf(handle)
                    if (room == null) renderObjectPanel(handle, it, measured, model, asObject, curves) else openRoom(room)
                    showNumbers()
                }
                    .onFailure {
                        selectedHandle = null
                        if (gone != null) gone() else binding.statusText.text = DrawingEditor.message(it)
                    }
            }
        }
    }

    /** [curves]: how many circles and arcs made of lines the block has that this object is a reference of. */
    private fun renderObjectPanel(h: String, info: JSONObject, measured: JSONObject?, model: String?, asObject: Boolean, curves: Int) {
        showSidePanel(null, getString(R.string.ed_selected))
        panelAgain = { showObject(h, asObject, gone = { hideSidePanel() }) } // an undo may take the object itself back
        val sc = binding.sideContent
        sc.removeAllViews()
        sc.addView(infoLine(getString(R.string.ed_prop_type), typeLabel(info.optString("ty"))))
        val block = info.optString("block")
        // a name with a star is the program's own, one for each reference
        if (block.isNotBlank() && !block.startsWith("*")) sc.addView(infoLine(getString(R.string.dr_f_block), block))
        sc.addView(infoLine(getString(R.string.s0214), info.optString("layer")))
        sc.addView(infoLine(getString(R.string.ed_prop_color), ObjectText.color(info.opt("color"), say)))
        sc.addView(infoLine(getString(R.string.ed_prop_linetype), ObjectText.linetype(info.optString("linetype"), say)))
        sc.addView(infoLine(getString(R.string.ed_prop_lineweight), ObjectText.lineweight(info.optInt("lineweight", -1), say)))
        val guid = ObjectText.guid(info)
        guid?.let { sc.addView(infoLine(getString(R.string.ui_guid), it)) }
        sc.addView(infoLine(getString(R.string.ui_handle), h))
        if (guid != null && model != null) {
            sc.newGroup()
            sc.addView(actionRow(R.string.ed_show_in_model) { showInModel(model, guid) })
        }
        measured?.let { m ->
            ObjectText.measureRows(m, say).forEach { (key, text) ->
                val label = when (key) {
                    "length" -> R.string.ed_m_length
                    "perimeter" -> R.string.ed_m_perimeter
                    "area" -> R.string.ed_m_area
                    "area_if_closed" -> R.string.ed_m_area_closed
                    else -> R.string.ed_m_sector
                }
                sc.addView(infoLine(getString(label), text))
            }
        }

        if (curves > 0) {
            sc.newGroup()
            val label = getString(R.string.lc_make_block, curves)
            sc.addView(actionRow(label, ButtonGlyphs.of(R.string.lc_make_block)) { runEdit(label, stay = true) { it.makeBlockCircles(block) } })
        }

        val geom = info.optJSONObject("geom")
        if (info.optBoolean("geom_editable") && geom != null) {
            // The text of a TEXT / MTEXT has its own action (set_text); set_geom takes the rest.
            val form = EditForm(this, EditForm.fieldsOfGeom(geom) { geomLabel(it) }.filter { it.key != "text" }, onPanel = true)
            val applyButton = primaryActionRow(R.string.ed_apply) {
                form.collect(onlyChanged = true)
                    .onSuccess { p ->
                        if (p.keys().hasNext()) runEdit(getString(R.string.ed_geometry)) { it.edit(h, "set_geom", p) }
                    }
                    .onFailure { binding.statusText.text = getString(R.string.ed_bad_number, it.message ?: "") }
            }
            applyButton.layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                topMargin = 10.dp
                gravity = Gravity.END
            }
            sc.addView(CadUi.frame(this, form.view, applyButton))
        } else {
            sc.addView(infoLine(getString(R.string.ed_geometry), getString(R.string.ed_geom_locked)))
        }

        val ty = info.optString("ty")
        sc.newGroup()
        sc.addView(actionRow(R.string.ed_move) { startFingerMove(h, Carry(R.string.ed_move, "move")) })
        sc.addView(actionRow(R.string.ed_rotate) { askRotate(h) })
        sc.addView(actionRow(R.string.ed_scale) { askScale(h) })
        sc.addView(actionRow(R.string.ed_copy) { askCopy(h) })
        sc.addView(actionRow(R.string.ed_mirror) { openTool { MirrorTool(it, listOf(h)) { showObject(h, asObject) } } })
        if (ty in SheetTool.LINES) sc.addView(actionRow(R.string.tool_parallel) { openTool { ParallelTool(it, currentSelection?.takeIf { p -> p.handle == h }) { showObject(h, asObject) } } })
        sc.addView(actionRow(R.string.ed_explode) {
            runEdit(getString(R.string.ed_explode), reselect = false) { it.edit(h, "explode") }
        })

        sc.newGroup()
        if (geom?.has("text") == true || ty == "ATTRIB" || ty == "ATTDEF") {
            sc.addView(actionRow(R.string.ed_set_text) { askText(h, geom?.optString("text").orEmpty()) })
        }
        sc.addView(actionRow(R.string.ed_set_layer) { askLayer(h, info.optString("layer")) })
        sc.addView(actionRow(R.string.ed_set_color) { askColor(h, info.optJSONObject("color")) })
        sc.addView(actionRow(R.string.ed_set_linetype) { askLinetype(h, info.optString("linetype")) })
        sc.addView(actionRow(R.string.ed_set_lineweight) { askLineweight(h) })

        sc.newGroup()
        sc.addView(actionRow(R.string.tool_group) { chooseMany(listOf(h)) })
        sc.addView(actionRow(R.string.tool_like) { chooseMany(listOf(h)) { it.take(add = true) { put("like", h) } } })
        if (ty != "INSERT") sc.addView(actionRow(R.string.ed_make_block) { askMakeBlock(h) })
        sc.addView(actionRow(R.string.ed_undo) { undoStep() })
        sc.addView(actionRow(R.string.ed_redo) { redoStep() })

        sc.newGroup()
        sc.addView(dangerRow(R.string.ed_delete) {
            runEdit(getString(R.string.ed_delete), reselect = false) { it.edit(h, "delete") }
        })
        sc.addView(actionRow(R.string.ed_close) { letGo() })
    }

    /** A line was touched that is one of those that a circle or an arc is drawn with: the curve as a whole. */
    private fun showLineCircle(touched: Picked, circle: LineCircle) {
        currentSelection = touched
        selectedHandle = touched.handle
        binding.dxfCanvasView.setSelection(circle.outline(touched))
        showSidePanel(null, getString(R.string.ed_selected))
        panelAgain = { letGo() } // an undo may take its lines back
        val sc = binding.sideContent
        sc.removeAllViews()
        val (type, make) = if (circle.arc == null) R.plurals.lc_type to R.string.lc_make else R.plurals.lc_type_arc to R.string.lc_make_arc
        sc.addView(infoLine(getString(R.string.ed_prop_type), resources.getQuantityString(type, circle.pieces, circle.pieces)))
        sc.addView(infoLine(getString(R.string.s0214), touched.layer ?: getString(R.string.s0215)))
        circle.rows(currentPreviewDocument?.units, say).forEach { (label, text) -> sc.addView(infoLine(getString(label), text)) }
        sc.newGroup()
        sc.addView(primaryActionRow(make) {
            runEdit(getString(make)) { it.makeCircles(circle.handle) }
        })
        if (circle.all > 1) {
            val label = getString(R.string.lc_make_all, circle.all)
            sc.addView(actionRow(label, ButtonGlyphs.of(R.string.lc_make_all)) { runEdit(label, reselect = false) { it.makeCircles(null) } })
        }
        sc.newGroup()
        sc.addView(actionRow(R.string.lc_one) {
            binding.dxfCanvasView.setSelection(touched)
            onSelectionChanged(touched)
        })
        sc.addView(actionRow(R.string.ed_close) { letGo() })
        showNumbers()
    }

    private fun letGo() {
        selectedHandle = null
        currentSelection = null
        binding.dxfCanvasView.clearSelection(notify = false)
        showNumbers()
        hideSidePanel()
    }

    private fun askMakeBlock(h: String) = askForm(
        getString(R.string.ed_make_block),
        listOf(textField("name", R.string.ed_block_name, "")),
        getString(R.string.ed_make_block)
    ) { p ->
        val name = p.optString("name").trim()
        if (name.isEmpty()) {
            binding.statusText.text = getString(R.string.ed_bad_number, getString(R.string.ed_block_name))
        } else {
            runEdit(getString(R.string.ed_make_block)) { it.makeBlock(name, listOf(h)) }
        }
    }

    private fun askText(h: String, current: String) =
        askForm(getString(R.string.ed_set_text), listOf(textField("text", R.string.ed_f_text, current))) { p ->
            runEdit(getString(R.string.ed_set_text)) { it.edit(h, "set_text", p) }
        }

    private var livePanel: LivePanel? = null
    /** The shift of the object being moved so far (drawing units), and the one of the finger that is down. */
    private val moveShift = DoubleArray(2)
    private val moveDrag = DoubleArray(2)

    /**
     * "Move" of the picked object: a finger carries its ghost (points snap to the drawing), or two taps say from where
     * to where; the shift shows live in a card at the bottom and can be typed. Nothing reaches the drawing before
     * "Apply"; Cancel and Back leave it as it was. A copy is placed the same way, and a room of a sketch goes with all
     * it has ([how]).
     */
    private fun startFingerMove(h: String, how: Carry) {
        val canvas = binding.dxfCanvasView
        hideSidePanel()
        moveShift[0] = how.first.x
        moveShift[1] = how.first.y
        moveDrag.fill(0.0)
        val panel = sheetHost.live
        val decimals = if (how.grid >= 1.0) 0 else 3 // a sketch goes by whole millimetres
        fun show() {
            val x = moveShift[0] + moveDrag[0]
            val y = moveShift[1] + moveDrag[1]
            panel.setValue("dx", x)
            panel.setValue("dy", y)
            panel.setInfo(getString(R.string.live_2d_info, LivePanel.format(Math.hypot(x, y), decimals)))
            canvas.setMoveShift(moveShift[0], moveShift[1])
        }
        panel.show(
            getString(how.label), getString(R.string.live_2d_hint),
            listOf(
                LivePanel.Field("dx", getString(R.string.ed_dx), 0.0, decimals),
                LivePanel.Field("dy", getString(R.string.ed_dy), 0.0, decimals),
            ),
            emptyList(), getString(R.string.ed_apply), getString(R.string.s0134), CadUi.dp(this, 12), 0,
            onTyped = { key, v ->
                if (v != null) {
                    moveShift[if (key == "dx") 0 else 1] = v
                    show()
                }
            },
            onApply = {
                val dx = moveShift[0]
                val dy = moveShift[1]
                endFingerMove()
                if (Math.hypot(dx, dy) > 1e-9) {
                    val p = how.params.put("dx", dx).put("dy", dy)
                    runEdit(getString(how.label)) { it.edit(h, how.action, p) }
                }
            },
            onCancel = { endFingerMove() },
        )
        canvas.startMove(object : DxfCanvasView.MoveListener {
            override fun onMoveProgress(dx: Double, dy: Double) {
                panel.stopTyping()
                moveDrag[0] = dx
                moveDrag[1] = dy
                show()
            }

            override fun onMoveBy(dx: Double, dy: Double) {
                panel.stopTyping()
                moveDrag.fill(0.0)
                moveShift[0] += dx
                moveShift[1] += dy
                show()
            }
        }, how.parts, how.grid)
        updateStepButtons()
        show()
    }

    private fun endFingerMove() {
        binding.dxfCanvasView.stopMove()
        updateStepButtons()
        livePanel?.hide()
        moveDrag.fill(0.0)
    }

    private fun askRotate(h: String) = askForm(
        getString(R.string.ed_rotate),
        listOf(numField("deg", R.string.ed_deg, "90"), pointField("about", R.string.ed_about))
    ) { p -> runEdit(getString(R.string.ed_rotate)) { it.edit(h, "rotate", p) } }

    private fun askScale(h: String) = askForm(
        getString(R.string.ed_scale),
        listOf(numField("factor", R.string.ed_factor, "2"), pointField("about", R.string.ed_about))
    ) { p -> runEdit(getString(R.string.ed_scale)) { it.edit(h, "scale", p) } }

    private fun askCopy(h: String) = askForm(
        getString(R.string.ed_copy),
        listOf(
            numField("dx", R.string.ed_dx, "100"),
            numField("dy", R.string.ed_dy, "0"),
            intField("count", R.string.ed_count, "1")
        )
    ) { p -> runEdit(getString(R.string.ed_copy)) { it.edit(h, "clone", p) } }

    private fun askLayer(h: String, current: String) = askForm(
        getString(R.string.ed_set_layer),
        listOf(textField("layer", R.string.ed_f_layer, current))
    ) { p -> runEdit(getString(R.string.ed_set_layer)) { it.edit(h, "set_layer", p) } }

    /** The colour of an entity from the palette (the 255 colours of the table, by layer, by block, or one's own). */
    private fun askColor(h: String, current: JSONObject?) {
        ColorPicker.show(this, getString(R.string.ed_set_color), ColorChoice.fromJson(current)) { choice ->
            runEdit(getString(R.string.ed_set_color)) { it.edit(h, "set_color", choice.params()) }
        }
    }

    /** Asks the core for the linetypes (the drawing's and the standard ones) and shows them with a sample each. */
    private fun withLinetypes(show: (List<LinetypeEntry>) -> Unit) {
        val ed = editor ?: run {
            binding.statusText.text = getString(R.string.ed_no_doc)
            return
        }
        worker.execute {
            val list = ed.linetypes()
            onScreen {
                list.onSuccess { show(it) }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
            }
        }
    }

    private fun askLinetype(h: String, current: String) = withLinetypes { entries ->
        LinetypePicker.show(this, getString(R.string.ed_set_linetype), current, entries) { name ->
            runEdit(getString(R.string.ed_set_linetype)) { it.edit(h, "set_linetype", JSONObject().put("name", name)) }
        }
    }

    /** One of the layers of the drawing, the layer of the picked object first. */
    private fun pickLayer(then: (String) -> Unit) {
        val all = drawLayers().ifEmpty { listOf("0") }
        val mine = currentSelection?.layer
        val names = if (mine != null && mine in all) listOf(mine) + all.filter { it != mine } else all
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.ed_f_layer))
            .setAdapter(CadUi.dialogItems(this, names)) { _, i -> then(names[i]) }
            .setNegativeButton(getString(R.string.s0134), null)
            .show()
    }

    private fun askLayerColor() = pickLayer { layer ->
        ColorPicker.show(this, getString(R.string.ed_layer_color), null, special = false) { choice ->
            val p = choice.params().put("name", layer)
            runEdit(getString(R.string.ed_layer_color), reselect = false) { it.editLayerTable("set_layer_props", p) }
        }
    }

    private fun askLayerLinetype() = pickLayer { layer ->
        withLinetypes { entries ->
            LinetypePicker.show(this, getString(R.string.ed_layer_ltype), "", entries, byLayer = false) { name ->
                val p = JSONObject().put("name", layer).put("linetype", name)
                runEdit(getString(R.string.ed_layer_ltype), reselect = false) { it.editLayerTable("set_layer_props", p) }
            }
        }
    }

    private fun askLineweight(h: String) = askForm(
        getString(R.string.ed_set_lineweight),
        listOf(intField("value", R.string.ed_lweight, "-1"))
    ) { p -> runEdit(getString(R.string.ed_set_lineweight)) { it.edit(h, "set_lineweight", p) } }

    // ---- the tools panel: add objects, layers, undo, save

    private fun showCadEditPanel() {
        if (editor == null) {
            binding.statusText.text = getString(R.string.ed_no_doc)
            return
        }
        if (sheet != null) {
            binding.statusText.text = getString(R.string.c30_view_only)
            return
        }
        showSidePanel(binding.actionMeasure, getString(R.string.s0198))
        val sc = binding.sideContent
        sc.removeAllViews()
        sc.addView(primaryActionRow(R.string.ed_new_title) { showNewDrawingDialog() })
        sc.addView(actionRow(R.string.ed_save_dxf) { saveDrawing("dxf") })
        sc.addView(actionRow(R.string.ed_save_dwg) { saveDrawing("dwg") })
        if (isSketch()) {
            addSketchTools(sc)
        } else {
            if (answers.isAsked) sc.addView(primaryActionRow(R.string.an_answer) { answers.open() })
            sc.newGroup()
            sc.addView(actionRow(R.string.ul_title) { underlay.open() })
        }

        // the drawing tools, grouped by what they make: free hand and straight shapes, round shapes, notes, blocks
        val groups = listOf(
            listOf("SMARTPEN", "LINE", "LWPOLYLINE", "RECT", "POLYGON"),
            listOf("CIRCLE", "CIRCLE2P", "CIRCLE3P", "ARC", "ARC3P", "ELLIPSE"),
            listOf("TEXT", "MTEXT", "LEADER", "DIMENSION", "POINT"),
            listOf("BLOCK")
        )
        groups.forEach { group ->
            sc.newGroup()
            group.forEach { kind ->
                val glyph = Glyph(ButtonGlyphs.forObjectType(kind), R.string.tip_add_object)
                sc.addView(addObjectRow(typeLabel(kind), glyph) { startDrawing(kind) })
            }
            if ("DIMENSION" in group) sc.addView(dimensionRow())
        }

        sc.newGroup()
        sc.addView(actionRow(R.string.ed_layer_add) { askLayerAdd() })
        sc.addView(actionRow(R.string.ed_layer_props) { askLayerProps() })
        sc.addView(actionRow(R.string.ed_layer_color) { askLayerColor() })
        sc.addView(actionRow(R.string.ed_layer_ltype) { askLayerLinetype() })
        sc.addView(dangerRow(R.string.ed_layer_delete) { askLayerDelete() })

        sc.newGroup()
        sc.addView(actionRow(R.string.ed_undo) { undoStep() })
        sc.addView(actionRow(R.string.ed_redo) { redoStep() })
    }

    // ---- live drawing: a finger draws the shape, the buttons confirm it

    /** The shape that a finger is drawing now, or null. */
    private var drawing: DrawTool? = null
    private var drawPanel: DrawPanel? = null

    override fun drawLayers(): List<String> = currentPreviewDocument?.layers.orEmpty()

    override fun onDrawLayerPicked(name: String) {
        drawLayer = name
    }

    /**
     * Start drawing [type]: the tools panel steps aside, a finger puts the points and the shape follows it. The numbers
     * in the corner card are for exact geometry. Nothing reaches the drawing until the person presses Add.
     */
    private fun startDrawing(kind: String) {
        val ed = editor
        if (ed == null) {
            binding.statusText.text = getString(R.string.ed_no_doc)
            return
        }
        if (kind == "BLOCK") {
            // the blocks that the drawing has are asked for first: the person picks one, and then places it
            worker.execute {
                val names = ed.blocks()
                onScreen {
                    names.onSuccess { list ->
                        if (list.isEmpty()) {
                            binding.statusText.text = getString(R.string.ed_blocks_none)
                        } else {
                            AlertDialog.Builder(this)
                                .setTitle(getString(R.string.ed_blocks_title))
                                .setAdapter(CadUi.dialogItems(this, list)) { _, i -> beginDrawing(kind, list[i]) }
                                .setNegativeButton(getString(R.string.s0134), null)
                                .show()
                        }
                    }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
                }
            }
            return
        }
        beginDrawing(kind, null)
    }

    /** The shape on its way is not for the drawing: its points go here, null when the person leaves it. */
    private var drawnFor: ((List<Point2>?) -> Unit)? = null

    private fun beginDrawing(kind: String, block: String?, words: DrawWords? = null, then: ((List<Point2>?) -> Unit)? = null) {
        if (editor == null) return
        tools.close()
        stopDrawing()
        noPlace()
        setMeasureMode(MeasureMode.NONE)
        hideSidePanel()
        val canvas = binding.dxfCanvasView
        val tool = DrawTool(kind, canvas.viewCenter(), canvas.niceSpan())
        tool.layer = drawLayer?.takeIf { it in drawLayers() } ?: currentSelection?.layer ?: "0"
        if (block != null) tool.blockName = block
        tool.snaps = then == null || words?.snaps == true
        drawnFor = then
        drawing = tool
        updateStepButtons()
        canvas.startDraw(tool)
        val panel = DrawPanel(this, binding.viewerHost, this)
        drawPanel = panel
        panel.show(tool, words)
        if (words == null) binding.statusText.text = typeLabel(kind)
    }

    private fun stopDrawing() {
        drawnFor = null
        if (drawing == null && drawPanel == null) return
        drawing = null
        updateStepButtons()
        binding.dxfCanvasView.stopDraw()
        drawPanel?.hide()
        drawPanel = null
    }

    override fun onDrawChanged() {
        val panel = drawPanel ?: return
        panel.blur()
        panel.refresh()
    }

    override fun onDrawTyped() {
        binding.dxfCanvasView.redrawTool()
    }

    override fun onDrawCancel() {
        sketchTool = null
        val then = drawnFor
        stopDrawing()
        if (then != null) then(null) else showCadEditPanel()
    }

    override fun onDrawConfirm() {
        val tool = drawing ?: return
        drawnFor?.let { then ->
            val pts = ArrayList(tool.points)
            stopDrawing()
            then(pts)
            return
        }
        sketchTool?.let { st ->
            val pts = ArrayList(tool.points)
            sketchTool = null
            stopDrawing()
            confirmSketch(st, pts)
            return
        }
        val params = tool.params() ?: return
        val type = tool.type
        val layer = tool.layer
        stopDrawing()
        runEdit(typeLabel(type)) { it.add(type, layer, params) }
    }

    /** A new layer: its name, then its colour from the palette. */
    private fun askLayerAdd() = askForm(
        getString(R.string.ed_layer_add),
        listOf(textField("name", R.string.ed_f_name, "")),
        getString(R.string.ed_add)
    ) { named ->
        ColorPicker.show(this, getString(R.string.ed_layer_add), null, special = false) { choice ->
            val p = choice.params().put("name", named.optString("name"))
            runEdit(getString(R.string.ed_layer_add), reselect = false) { it.editLayerTable("add_layer", p) }
        }
    }

    private fun askLayerProps() = askForm(
        getString(R.string.ed_layer_props),
        listOf(
            textField("name", R.string.ed_f_name, currentSelection?.layer ?: "0"),
            flagField("visible", R.string.ed_f_visible, true),
            flagField("frozen", R.string.ed_f_frozen, false),
            flagField("locked", R.string.ed_f_locked, false)
        )
    ) { p -> runEdit(getString(R.string.ed_layer_props), reselect = false) { it.editLayerTable("set_layer_props", p) } }

    private fun askLayerDelete() = askForm(
        getString(R.string.ed_layer_delete),
        listOf(textField("name", R.string.ed_f_name, "")),
        getString(R.string.ed_delete)
    ) { p -> runEdit(getString(R.string.ed_layer_delete), reselect = false) { it.editLayerTable("delete_layer", p) } }

    private fun undoStep() = runEdit(getString(R.string.ed_undo), reselect = false) { it.undo() }

    private fun redoStep() = runEdit(getString(R.string.ed_redo), reselect = false) { it.redo() }

    // ---- С28: the numbers of the drawing screen

    /**
     * The sheet goes round for 5 s (the times of its frames); with them go the times of every touch and every snap since
     * the drawing opened (the person moves a finger over it first). Everything is written to a file and shown.
     */
    private fun runDrawingFpsTest() {
        val canvas = binding.dxfCanvasView
        val doc = currentPreviewDocument ?: return
        hideSidePanel()
        binding.statusText.text = getString(R.string.c28_running)
        canvas.runBenchmark(5000L) { frames ->
            val device = "${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL} - Android ${android.os.Build.VERSION.RELEASE}"
            val data = JSONObject()
                .put("file", currentFileName ?: "")
                .put("entities", doc.entities.size)
                .put("frames", frames.json())
                .put("draw", canvas.frameTimes.json())
                .put("touch", canvas.touchTimes.json())
                .put("snap", canvas.snapTimes.json())
                .put("peak_memory_mb", Measurements.peakMemoryMb())
            val file = runCatching { Measurements.write(File(getExternalFilesDir(null) ?: filesDir, "measurements"), "drawing", data, device) }
            val fps = frames.average().let { if (it > 0.0) 1000.0 / it else 0.0 }
            val text = getString(R.string.fps_result, fps, frames.percentile(0.95), frames.worst(), frames.size) + "\n" +
                getString(R.string.c28_touch, canvas.touchTimes.percentile(0.95), canvas.touchTimes.size, canvas.snapTimes.percentile(0.95), canvas.snapTimes.size) + "\n" +
                getString(R.string.c28_memory, Measurements.peakMemoryMb()) + "\n\n" + device + "\n" +
                (file.getOrNull()?.let { getString(R.string.c28_written, it.absolutePath) } ?: getString(R.string.c28_not_written))
            binding.statusText.text = getString(R.string.viewer_fps_test)
            AlertDialog.Builder(this)
                .setTitle(R.string.viewer_fps_test)
                .setMessage(text)
                .setPositiveButton(android.R.string.ok, null)
                .show()
        }
    }

    // ---- С25: the house sketch for Sikkatu

    /** The sketch tool whose shape a finger is drawing now, or null. */
    private var sketchTool: HouseSketch.Tool? = null

    /** The findings of the last check of the sketch. */
    private var sketchIssues: List<HouseSketch.Issue> = emptyList()

    private fun isSketch(): Boolean = HouseSketch.isSketch(currentPreviewDocument?.layers.orEmpty())

    private fun addSketchTools(sc: SideColumn) {
        sc.newGroup()
        val tools = listOf(
            HouseSketch.Tool.PLOT to R.string.sk_plot,
            HouseSketch.Tool.PLOT_POLY to R.string.sk_plot_poly,
            HouseSketch.Tool.ROOM to R.string.sk_room,
            HouseSketch.Tool.ROOM_POLY to R.string.sk_room_poly,
            HouseSketch.Tool.DOOR to R.string.sk_door,
            HouseSketch.Tool.WINDOW to R.string.sk_window,
            HouseSketch.Tool.STAIR to R.string.sk_stair,
            HouseSketch.Tool.ENTRY to R.string.sk_entry,
            HouseSketch.Tool.NORTH to R.string.sk_north,
        )
        tools.forEach { (tool, label) -> sc.addView(primaryActionRow(label) { startSketchTool(tool) }) }
        sc.newGroup()
        for (n in 1..HouseSketch.STOREYS) {
            val pill = CadUi.pill(this, getString(R.string.sk_storey_n, n), CadUi.Look.NORMAL, ButtonGlyphs.of(R.string.sk_storey_n)) {
                sketchStorey = n
                applySketchStorey()
                showCadEditPanel()
            }
            pill.isSelected = n == sketchStorey
            sc.addView(pill)
        }
        sc.addView(actionRow(R.string.sk_copy_storey) { copyStorey() })
        sc.addView(actionRow(R.string.ul_title) { underlay.open() })
        sc.newGroup()
        sc.addView(actionRow(R.string.sk_check) { checkSketch() })
        sc.addView(actionRow(R.string.sk_show_all) { binding.dxfCanvasView.emphasis = null })
        sc.addView(primaryActionRow(R.string.sk_send) { sendSketch() })
    }

    /** The other storeys step back; the numbers and the picture under the sheet are those of the storey on the screen. */
    private fun applySketchStorey() {
        val canvas = binding.dxfCanvasView
        canvas.faintLayer = null
        if (isSketch()) underlay.on(currentUri?.toString(), sketchStorey, true, currentPreviewDocument?.units)
        refreshSketch()
    }

    /** What the core read of the sketch last ([refreshSketch]); null for another drawing. */
    private var sketchInfo: HouseSketch.Info? = null

    private fun roomOf(handle: String): HouseSketch.Room? = sketchInfo?.rooms?.firstOrNull { it.handle == handle }

    /**
     * The room that a touch meant: the one whose name is [touched], or the one that [at] is inside of when nothing is
     * there. Null: what was touched is an object by itself.
     */
    private fun roomUnder(touched: Picked?, at: Point2): Picked? {
        val rooms = sketchInfo?.rooms?.takeIf { sheet == null } ?: return null
        val room = if (touched == null) HouseSketch.roomAt(rooms, sketchStorey, at) else rooms.firstOrNull { it.label == touched.handle }
        return room?.let { Picked.ofOutline(it.handle, it.pts) }
    }

    private fun openRoom(room: HouseSketch.Room) {
        rooms.open(room, currentPreviewDocument?.units) { showObject(room.handle, gone = { hideSidePanel() }) }
    }

    private fun copyStorey() {
        val layers = currentPreviewDocument?.entityCountByLayer.orEmpty().filterValues { it > 0 }.keys
        if (sketchInfo?.rooms?.none { it.storey == sketchStorey } != false) {
            binding.statusText.text = getString(R.string.sk_copy_empty, sketchStorey)
            return
        }
        rooms.askCopyStorey(sketchStorey, layers.mapNotNull { HouseSketch.storeyOf(it) }.toSet()) { to ->
            sketchStorey = to
            applySketchStorey()
            showCadEditPanel()
        }
    }

    /** The numbers of the sketch (`sketch`): the area and the sides of every room of the storey, the plot with its share. */
    private fun refreshSketch() {
        val ed = editor
        if (ed == null || !isSketch()) {
            sketchInfo = null
            showNumbers()
            binding.dxfCanvasView.faintLayer = null
            return
        }
        val storey = sketchStorey
        if (binding.dxfCanvasView.faintLayer == null) {
            binding.dxfCanvasView.faintLayer = { layer -> HouseSketch.storeyOf(layer)?.let { it != storey } ?: false }
        }
        worker.execute {
            val info = ed.sketch().map { HouseSketch.read(it) }
            onScreen {
                if (editor !== ed) return@onScreen
                info.onSuccess {
                    sketchIssues = it.issues
                    sketchInfo = it
                    showNumbers()
                }
            }
        }
    }

    private fun showNumbers() {
        val info = sketchInfo
        val doc = currentPreviewDocument
        when {
            sheet != null || answers.isAsked -> Unit // a paper sheet has none, an answer has its own marks
            info == null || doc == null -> binding.dxfCanvasView.notes = null
            else -> binding.dxfCanvasView.notes = HouseSketch.numbers(info, sketchStorey, doc, sketchLang, selectedHandle)
        }
    }

    private val sketchLang = object : HouseSketch.Lang {
        override fun area(m2: Double) = getString(R.string.sk_area, AppLanguage.formatNumber(m2, 1))
        override fun side(m: Double) = DrawingUnits.length(Math.round(m * 100) / 100.0, "Meters", say)
        override fun plot(m2: Double, share: Double) =
            getString(R.string.sk_plot_area, AppLanguage.formatNumber(m2, 1), AppLanguage.formatNumber(share * 100.0, 0))
    }

    // ---- the answer to a sheet of plans

    /** The answer to the open sheet as a file for [then]; what stops it is told. */
    private fun writeAnswer(asked: PlanSheet, answer: SheetAnswer, target: File, then: (File, String) -> Unit) {
        val words = AnswerWords.of(asked, answer, say)
        // Sikkatu may have written another sheet over this one meanwhile: that one was not answered
        val still = OpenDrawing.known?.isStill(ApiRuntime.apiDir(this)) ?: true
        val source = currentUri?.takeIf { still && it.scheme == "file" }?.path?.let { File(it) }
        val name = currentFileName.orEmpty()
        worker.execute {
            val done = runCatching {
                val from = SheetAnswer.Source(name, source?.let { ApiRouter.sha256(it) }.orEmpty())
                val time = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ssXXX", Locale.US).format(Date())
                val file = answer.toFile(asked, from, words, AppLanguage.current, time, ApiRuntime.appVersion(this))
                target.parentFile?.mkdirs()
                val part = File(target.path + ".part")
                part.writeText(file.toString(2))
                if (!part.renameTo(target)) error(target.path)
            }
            onScreen { done.onSuccess { then(target, words) }.onFailure { showFailure(getString(R.string.an_send), it) } }
        }
    }

    /** The answer goes beside its sheet; a sheet that did not come through an exchange folder asks for the project first. */
    private fun sendAnswer(asked: PlanSheet, answer: SheetAnswer) {
        val dir = ApiRuntime.apiDir(this)
        val name = SheetAnswer.fileName(currentFileName.orEmpty())
        val into = { folder: String ->
            writeAnswer(asked, answer, File(File(dir, folder), name)) { f, _ ->
                answers.sent()
                binding.statusText.text = getString(R.string.sk_sent, "$folder/${f.name}")
            }
        }
        val own = apiNameOf(currentUri)?.substringBefore('/')
        val folders = ExchangeInbox.projectFolders(dir)
        when {
            own != null -> into(own)
            folders.isEmpty() -> shareAnswer(asked, answer)
            else -> AlertDialog.Builder(this)
                .setTitle(getString(R.string.sk_send_where))
                .setAdapter(CadUi.dialogItems(this, folders.map { it.second } + getString(R.string.sk_share))) { _, i ->
                    if (i < folders.size) into(folders[i].first) else shareAnswer(asked, answer)
                }
                .setNegativeButton(getString(R.string.s0134), null)
                .show()
        }
    }

    private fun shareAnswer(asked: PlanSheet, answer: SheetAnswer) =
        writeAnswer(asked, answer, File(File(cacheDir, "share"), SheetAnswer.fileName(currentFileName.orEmpty()))) { f, words ->
            val send = Intent(Intent.ACTION_SEND)
                .setType("text/plain")
                .putExtra(Intent.EXTRA_TEXT, words)
                .putExtra(Intent.EXTRA_STREAM, androidx.core.content.FileProvider.getUriForFile(this, "$packageName.fileprovider", f))
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            startActivity(Intent.createChooser(send, getString(R.string.an_share)))
        }

    private fun startSketchTool(tool: HouseSketch.Tool) {
        if (editor == null) return
        beginDrawing(tool.drawKind, null)
        val t = drawing ?: return
        sketchTool = tool
        t.grid = HouseSketch.gridOf(currentPreviewDocument?.units)
        if (tool.drawKind == "LWPOLYLINE") t.closed = true
        binding.statusText.text = getString(R.string.sk_drawing, getString(sketchLabel(tool)), sketchStorey)
    }

    @StringRes
    private fun sketchLabel(tool: HouseSketch.Tool): Int = when (tool) {
        HouseSketch.Tool.PLOT, HouseSketch.Tool.PLOT_POLY -> R.string.sk_plot
        HouseSketch.Tool.ROOM, HouseSketch.Tool.ROOM_POLY -> R.string.sk_room
        HouseSketch.Tool.DOOR -> R.string.sk_door
        HouseSketch.Tool.WINDOW -> R.string.sk_window
        HouseSketch.Tool.STAIR -> R.string.sk_stair
        HouseSketch.Tool.ENTRY -> R.string.sk_entry
        HouseSketch.Tool.NORTH -> R.string.sk_north
    }

    /** The shape of a sketch tool is done: a room asks its name, a door or a window its width; then one edit. */
    private fun confirmSketch(tool: HouseSketch.Tool, pts: List<Point2>) {
        val storey = sketchStorey
        val send = { params: JSONObject? ->
            if (params == null) {
                binding.statusText.text = getString(R.string.sk_shape_bad)
                showCadEditPanel()
            } else {
                runEdit(getString(sketchLabel(tool)), reselect = false) { it.sketchAdd(params) }
            }
        }
        when (tool.item) {
            "room" -> askRoomName { kind, name -> send(HouseSketch.params(tool, storey, pts, kind, name)) }
            "door", "window" -> askForm(
                getString(sketchLabel(tool)),
                // a plain number in the field: grouping ("1,200") would be read back as a decimal comma
                listOf(numField("width", R.string.sk_width_mm, (if (tool.item == "door") HouseSketch.DOOR_MM else HouseSketch.WINDOW_MM).toLong().toString())),
                getString(R.string.ed_add)
            ) { p ->
                val reach = binding.dxfCanvasView.pxToModelUnits(48f * resources.displayMetrics.density)
                send(HouseSketch.params(tool, storey, pts, width = p.optDouble("width"), reach = reach.coerceAtLeast(300.0)))
            }
            else -> send(HouseSketch.params(tool, storey, pts))
        }
    }

    /**
     * The name of a room: one of the kinds in the language of the app, or a name of its own (kind "other"). [left]: the
     * person gave none.
     */
    private fun askRoomName(left: () -> Unit = { showCadEditPanel() }, onPicked: (String, String) -> Unit) {
        val names = HouseSketch.KINDS.map { kindName(it) }
        val items = names + getString(R.string.sk_kind_own)
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.sk_room_name))
            .setAdapter(CadUi.dialogItems(this, items)) { _, i ->
                if (i < HouseSketch.KINDS.size) {
                    onPicked(HouseSketch.KINDS[i], names[i])
                } else {
                    askForm(getString(R.string.sk_room_name), listOf(textField("name", R.string.ed_f_name, "")), getString(R.string.ed_add)) { p ->
                        val own = p.optString("name").trim()
                        if (own.isEmpty()) left() else onPicked(HouseSketch.OTHER, own)
                    }
                }
            }
            .setNegativeButton(getString(R.string.s0134)) { _, _ -> left() }
            .show()
    }

    private fun kindName(kind: String): String = getString(
        when (kind) {
            "living" -> R.string.sk_kind_living
            "kitchen" -> R.string.sk_kind_kitchen
            "dining" -> R.string.sk_kind_dining
            "stair" -> R.string.sk_kind_stair
            "bedroom" -> R.string.sk_kind_bedroom
            "bathroom" -> R.string.sk_kind_bathroom
            "toilet" -> R.string.sk_kind_toilet
            "hall" -> R.string.sk_kind_hall
            "corridor" -> R.string.sk_kind_corridor
            "office" -> R.string.sk_kind_office
            "storage" -> R.string.sk_kind_storage
            "utility" -> R.string.sk_kind_utility
            "terrace" -> R.string.sk_kind_terrace
            "carport" -> R.string.sk_kind_carport
            else -> R.string.sk_kind_other
        }
    )

    /**
     * The units the sizes of the sketch fit ([code], `$INSUNITS`), as Sikkatu suggests them: one step of the history
     * (`set_units`); the numbers of the drawing stay, the chip of the file shows the new units, and the sketch is
     * checked again.
     */
    private fun setSketchUnits(code: Int) {
        runEdit(getString(R.string.sk_units_done, sketchUnitsName(code)), reselect = false, onDone = {
            showFileMeta()
            checkSketch()
        }) { it.setUnits(code) }
    }

    /** The name of the units of a `$INSUNITS` code Sikkatu suggests for a sketch. */
    private fun sketchUnitsName(code: Int): String = getString(
        when (code) {
            1 -> R.string.sk_unit_in
            2 -> R.string.sk_unit_ft
            5 -> R.string.sk_unit_cm
            6 -> R.string.sk_unit_m
            else -> R.string.sk_unit_mm
        }
    )

    /** The words of a finding of `sketch`. A finding about a room names it by its caption (`data.room`, PR 3.13 of Sikkatu). */
    private fun issueText(i: HouseSketch.Issue): String {
        val where = i.storey?.let { getString(R.string.sk_on_storey, it) } ?: ""
        val room = i.data?.optString("room").orEmpty()
        val other = i.data?.optString("other").orEmpty()
        val text = when (i.code) {
            "sketch-units-suspect" -> HouseSketch.suggestedUnits(i.data)
                ?.let { getString(R.string.sk_i_units_suggest, sketchUnitsName(it)) } ?: getString(R.string.sk_i_units)
            "sketch-open-contour" -> {
                val gap = AppLanguage.formatNumber(i.data?.optDouble("gap_mm") ?: 0.0, 0)
                if (room.isEmpty()) getString(R.string.sk_i_open, gap) else getString(R.string.sk_i_open_room, room, gap)
            }
            "sketch-self-intersect" -> if (room.isEmpty()) getString(R.string.sk_i_cross) else getString(R.string.sk_i_cross_room, room)
            "sketch-room-outside-plot" -> {
                val m2 = AppLanguage.formatNumber(i.data?.optDouble("outside_m2") ?: 0.0, 2)
                if (room.isEmpty()) getString(R.string.sk_i_outside, m2) else getString(R.string.sk_i_outside_room, room, m2)
            }
            "sketch-room-overlap" -> {
                val m2 = AppLanguage.formatNumber(i.data?.optDouble("common_m2") ?: 0.0, 2)
                if (room.isEmpty() || other.isEmpty()) getString(R.string.sk_i_overlap, m2) else getString(R.string.sk_i_overlap_rooms, room, other, m2)
            }
            "sketch-label-missing" -> i.data?.optDouble("area_m2")?.takeIf { it.isFinite() && it > 0.0 }
                ?.let { getString(R.string.sk_i_no_label_area, AppLanguage.formatNumber(it, 1)) } ?: getString(R.string.sk_i_no_label)
            "sketch-label-many" -> if (room.isEmpty()) getString(R.string.sk_i_many_labels) else getString(R.string.sk_i_many_labels_room, room)
            "sketch-entity-unused" -> {
                val (shown, more) = HouseSketch.unused(i.data)
                val list = shown.joinToString(", ") { getString(R.string.sk_i_unused_item, it.type, it.layer, it.handle) }
                getString(R.string.sk_i_unused, if (more > 0) getString(R.string.sk_i_unused_more, list, more) else list)
            }
            "sketch-origin-moved" -> HouseSketch.originMetres(i.data)
                ?.let { getString(R.string.sk_i_origin, it.first.toString(), it.second.toString()) } ?: i.code
            "sketch-label-unknown" -> getString(R.string.sk_i_unknown_label, i.data?.optString("text").orEmpty())
            "sketch-opening-off-wall" -> getString(R.string.sk_i_off_wall)
            "sketch-stair-missing" -> getString(R.string.sk_i_no_stair, i.data?.optInt("to") ?: ((i.storey ?: 1) + 1))
            "sketch-plot-missing" -> getString(R.string.sk_i_no_plot)
            "sketch-plot-many" -> getString(R.string.sk_i_many_plots)
            else -> i.code
        }
        return if (where.isEmpty()) text else "$text ($where)"
    }

    /** The check of the sketch, as Sikkatu checks it: a tap on a finding shows its objects. */
    private fun checkSketch() {
        val ed = editor ?: return
        worker.execute {
            val reply = ed.sketch().map { HouseSketch.read(it) }
            onScreen {
                reply.onSuccess { info ->
                    sketchIssues = info.issues
                    if (info.issues.isEmpty()) {
                        binding.dxfCanvasView.emphasis = null
                        AlertDialog.Builder(this)
                            .setTitle(getString(R.string.sk_check))
                            .setMessage(getString(R.string.sk_check_ok))
                            .setPositiveButton(getString(R.string.ed_apply), null)
                            .show()
                        return@onSuccess
                    }
                    val lines = info.issues.map { (if (it.error) "⛔ " else "⚠ ") + issueText(it) }
                    val dialog = AlertDialog.Builder(this)
                        .setTitle(getString(R.string.sk_check_found, info.issues.size))
                        .setAdapter(CadUi.dialogItems(this, lines)) { _, k ->
                            val issue = info.issues[k]
                            issue.storey?.let { if (it != sketchStorey) { sketchStorey = it; applySketchStorey() } }
                            binding.dxfCanvasView.emphasis =
                                if (issue.handles.isEmpty()) null else DxfCanvasView.Emphasis(issue.handles.toSet(), isolate = false)
                            // the objects not read: where each one is read, under the words of the finding
                            val hint = if (issue.code == "sketch-entity-unused") " " + getString(R.string.sk_i_unused_hint) else ""
                            binding.statusText.text = issueText(issue) + hint
                            showCadEditPanel()
                        }
                        .setNegativeButton(getString(R.string.s0134), null)
                    // the units the sizes fit (Sikkatu PR 3.13): one tap sets them, then the sketch is checked again
                    HouseSketch.suggestedUnits(info.issues.firstOrNull { it.code == "sketch-units-suspect" }?.data)?.let { u ->
                        dialog.setPositiveButton(getString(R.string.sk_units_use, sketchUnitsName(u))) { _, _ -> setSketchUnits(u) }
                    }
                    dialog.show()
                }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
            }
        }
    }

    /**
     * "Send to Sikkatu": the sketch goes as `sketch.dxf` into a project folder of the API directory (where the releases
     * come, "Inbox"), which Sikkatu takes it from (its PR 3.7). Without a project folder it is shared like any file.
     */
    /**
     * "Send to Sikkatu" (1.3.5 Б4): the sketch is checked first, and a sketch Sikkatu would refuse goes only when the
     * person says so; then a project folder of the API or "Share…" (always offered). What is written is a copy: the
     * drawing stays unsaved if it was.
     */
    private fun sendSketch() {
        val ed = editor ?: return
        worker.execute {
            val reply = ed.sketch().map { HouseSketch.read(it) }
            onScreen {
                reply.onSuccess { info ->
                    val errors = HouseSketch.blocking(info.issues)
                    if (errors.isEmpty()) {
                        chooseSketchTarget(ed)
                        return@onSuccess
                    }
                    AlertDialog.Builder(this)
                        .setTitle(getString(R.string.sk_send_errors_title, errors.size))
                        .setAdapter(CadUi.dialogItems(this, errors.map { "⛔ " + issueText(it) }), null)
                        .setPositiveButton(getString(R.string.sk_send_anyway)) { _, _ -> chooseSketchTarget(ed) }
                        .setNeutralButton(getString(R.string.sk_check)) { _, _ -> checkSketch() }
                        .setNegativeButton(getString(R.string.s0134), null)
                        .show()
                }.onFailure { binding.statusText.text = DrawingEditor.message(it) }
            }
        }
    }

    private fun chooseSketchTarget(ed: DrawingEditor) {
        val dir = ApiRuntime.apiDir(this)
        val targets = HouseSketch.sendTargets(ExchangeInbox.projectFolders(dir))
        val write = { target: File, then: (File) -> Unit ->
            worker.execute {
                val done = ed.saveAs("dxf", target.absolutePath, allowLoss = false)
                onScreen {
                    done.onSuccess { then(target) }.onFailure { showFailure(getString(R.string.sk_send), it) }
                }
            }
        }
        val share = {
            val out = File(File(cacheDir, "share").apply { mkdirs() }, HouseSketch.FILE_NAME)
            write(out) { f ->
                val uri = androidx.core.content.FileProvider.getUriForFile(this, "$packageName.fileprovider", f)
                val send = Intent(Intent.ACTION_SEND)
                    .setType("application/dxf")
                    .putExtra(Intent.EXTRA_STREAM, uri)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                startActivity(Intent.createChooser(send, getString(R.string.sk_send)))
            }
        }
        if (targets.size == 1) {
            share() // no project folders: straight to the share sheet, as before
            return
        }
        val labels = targets.map {
            when (it) {
                is HouseSketch.SendTarget.Folder -> it.label
                HouseSketch.SendTarget.Share -> getString(R.string.sk_share)
            }
        }
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.sk_send_where))
            .setAdapter(CadUi.dialogItems(this, labels)) { _, i ->
                when (val t = targets[i]) {
                    is HouseSketch.SendTarget.Folder -> write(File(File(dir, t.dir), HouseSketch.FILE_NAME)) { f ->
                        binding.statusText.text = getString(R.string.sk_sent, "${t.dir}/${f.name}")
                    }
                    HouseSketch.SendTarget.Share -> share()
                }
            }
            .setNegativeButton(getString(R.string.s0134), null)
            .show()
    }

    // ---- new drawing and save

    private fun showNewDrawingDialog() {
        askForm(
            getString(R.string.ed_new_title),
            listOf(
                textField("name", R.string.ed_new_name, getString(R.string.ed_new_default)),
                // С25: a house sketch for Sikkatu (its layers, millimetres, a grid of 100 mm)
                flagField("sketch", R.string.sk_new_sketch, false),
            ),
            getString(R.string.ed_new_create)
        ) { p ->
            val sketch = p.optBoolean("sketch", false)
            val fallback = getString(if (sketch) R.string.sk_new_default else R.string.ed_new_default)
            val name = p.optString("name").trim().ifBlank { fallback }
                .let { if (sketch && it == getString(R.string.ed_new_default)) fallback else it }
            guardUnsaved { createDrawing(name, if (sketch) "house_sketch" else null) }
        }
    }

    /** Stage C10: a new 3D model (IFC4 with its storeys), written into the Drawings folder and opened in the 3D viewer. */
    private fun showNewModelDialog() {
        askForm(
            getString(R.string.ifc_new_model),
            listOf(
                textField("name", R.string.ed_new_name, getString(R.string.ifc_new_name_default)),
                intField("storeys", R.string.ifc_f_storeys, "1"),
                numField("height", R.string.ifc_f_storey_height, "3"),
            ),
            getString(R.string.ed_new_create)
        ) { p ->
            val name = p.optString("name").trim().ifBlank { getString(R.string.ifc_new_name_default) }
            val levels = p.optInt("storeys", 1).coerceIn(1, 60)
            val height = p.optDouble("height", 3.0)
            // the model opens above this screen, the drawing under it stays as it is
            worker.execute {
                val made = NewModel.create(this, name, levels, height) { getString(R.string.ifc_storey_n, it) }
                onScreen {
                    made.onSuccess { file -> start3dViewer(Uri.fromFile(file), file.name) }
                        .onFailure { showFailure(getString(R.string.ifc_new_model), it) }
                }
            }
        }
    }

    /**
     * A new drawing is a real file from the first second: a session in the core, a `.dxf` in the app's Drawings
     * folder, an entry in the recent list. Every later change is written back to that file ([autosaveOwnDrawing]).
     * [start]: the session when it is more than an empty sheet; [first]: what is put into it before it is shown; [into]: the
     * file of the app that it takes the place of.
     */
    private fun createDrawing(
        name: String, template: String? = null, into: File? = null, start: () -> Result<Long> = { DrawingEditor.newDrawing(template = template) },
        first: (DrawingEditor) -> Unit = {}, then: () -> Unit = {},
    ) {
        worker.execute {
            val made = runCatching {
                val session = start().getOrThrow()
                try {
                    val ed = DrawingEditor(session)
                    first(ed)
                    val file = into ?: libraryStore.newDrawingFile("$name.dxf")
                    ed.saveAs("dxf", file.absolutePath, true).getOrThrow()
                    check(file.length() > 0L) { file.absolutePath }
                    libraryStore.registerDrawing(file)
                    Triple(session, ed.scene(file.name).getOrThrow(), file)
                } catch (t: Throwable) {
                    CadBridge.close(session)
                    throw t
                }
            }
            runOnUiThread {
                if (isDestroyed) { // the file is in the list of recent ones
                    made.onSuccess { OpenDrawing.closeSession(it.first) }
                    return@runOnUiThread
                }
                made.onSuccess { (session, doc, file) ->
                    runCatching {
                        currentUri = Uri.fromFile(file)
                        currentFileName = file.name
                        binding.fileNameText.text = file.name
                        render(ParsedCadFile.Dxf(doc, session))
                        // a new house sketch says where to begin: its tools are in the panel that opens now
                        binding.statusText.text =
                            getString(if (template == "house_sketch") R.string.sk_created else R.string.ed_new_created, file.name)
                        showCadEditPanel()
                        then()
                    }.onFailure { showFailure(getString(R.string.ed_new_title), it) }
                }.onFailure { showFailure(getString(R.string.ed_new_title), it) }
            }
        }
    }

    /** The file of the drawing on the screen when "New drawing" made it; null for every other file. */
    private fun ownDrawingFile(): File? {
        val uri = currentUri ?: return null
        if (uri.scheme != "file") return null
        return uri.path?.let { File(it) }?.takeIf { libraryStore.isOwnDrawing(it) }
    }

    /** A drawing with nothing in it, ours or from another program, opens as a blank sheet to draw on. */
    private fun blankSheet(parsed: ParsedCadFile): ParsedCadFile = when (parsed) {
        is ParsedCadFile.Dxf -> parsed.copy(document = blankSheet(parsed.document))
        is ParsedCadFile.Dwg -> parsed.copy(document = parsed.document?.let { blankSheet(it) })
    }

    private fun blankSheet(doc: DxfDocument): DxfDocument {
        if (doc.entities.isNotEmpty()) return doc
        val declared = doc.declaredBounds?.takeIf { it.maxX > it.minX && it.maxY > it.minY }
        // a house sketch opens on 40 × 28 m: a plot drawn across the screen is then a plot, not 1 m
        return doc.copy(declaredBounds = declared ?: HouseSketch.emptySheet(doc.layers, doc.units))
    }

    /**
     * Write the session back to the drawing's own file after a change; a failure keeps [dirty] set and says so. The next
     * edits do not wait for the file: the writer takes the drawing as it is when its turn comes ([Keeper]).
     */
    private fun autosaveOwnDrawing(ed: DrawingEditor) {
        val file = ownDrawingFile() ?: return
        Keeper.write("own:${file.path}") {
            val holds = revisionOf(ed)
            val saved = ed.saveAs("dxf", file.absolutePath, true)
            runOnUiThread {
                if (editor !== ed) return@runOnUiThread
                if (saved.isSuccess) heldByFile(holds)
                saved.onFailure { if (!isDestroyed) binding.statusText.text = getString(R.string.ed_save_failed, DrawingEditor.message(it)) }
            }
        }
    }

    /** A failure the person must not miss (the status line is one small line): a dialog with the whole text. */
    private fun showFailure(title: String, error: Throwable) {
        val text = DrawingEditor.message(error)
        binding.statusText.text = text
        AlertDialog.Builder(this)
            .setTitle(title)
            .setMessage("${error.javaClass.simpleName}: ${error.message ?: text}")
            .setPositiveButton(android.R.string.ok, null)
            .show()
    }

    /** Write the drawing from the session to a file of the app, then let the user choose where it goes. */
    private fun saveDrawing(format: String, allowLoss: Boolean = false) {
        val ed = editor ?: run {
            binding.statusText.text = getString(R.string.ed_no_doc)
            return
        }
        val base = (currentFileName ?: "drawing").substringBeforeLast('.')
        val out = PendingExport.file(this, "$EXPORT_NAME.$format")
        worker.execute {
            val holds = revisionOf(ed)
            val saved = ed.saveAs(format, out.absolutePath, allowLoss)
            onScreen {
                saved.onSuccess { reply ->
                    withLeftOut(reply, out) {
                        askWhere(PendingExport(out, holds), "$base.$format")
                        binding.statusText.text = getString(R.string.ui_dxf_ready)
                    }
                }.onFailure { e ->
                    binding.statusText.text = getString(R.string.ed_save_failed, DrawingEditor.message(e))
                    if (!allowLoss) offerLossy(e) { saveDrawing(format, allowLoss = true) }
                }
            }
        }
    }

    /** The state that a file written next will hold. Asked before the file is: an edit that comes between is not taken for saved. */
    private fun revisionOf(ed: DrawingEditor): PendingExport.Revision? =
        ed.status().getOrNull()?.let { PendingExport.Revision(ed.session, it.rev) }

    /**
     * "Save" for a drawing that came from an exchange folder: next to the source as `NAME.edited.EXT`, with the
     * passport `NAME.edited.json` (what it started from, who edited, the edits). The source stays as it was, and so do
     * edits saved another day: these go beside them under the next number ([ExchangeInbox.saveName]).
     */
    private fun saveNext(allowLoss: Boolean = false) {
        val ed = editor ?: return
        val known = OpenDrawing.known ?: return
        val format = if (known.name.substringAfterLast('.', "").equals("dwg", ignoreCase = true)) "dwg" else "dxf"
        val dir = ApiRuntime.apiDir(this)
        val version = ApiRuntime.appVersion(this)
        worker.execute {
            val name = ExchangeInbox.saveName(dir, known)
            val target = File(dir, name)
            target.parentFile?.mkdirs() // the folder may be gone by now: the edits are not
            val holds = revisionOf(ed)
            val saved = ed.saveAs(format, target.absolutePath, allowLoss, passport = true, appVersion = version)
            val written = if (saved.isSuccess) ExchangeInbox.Known.of(dir, name) else null
            runOnUiThread {
                if (written != null) {
                    ExchangeInbox.markSeen(dir, name, ApiRuntime.seen(this)) // the person's own file is not "new"
                    if (editor === ed) OpenDrawing.known = written
                    heldByFile(holds)
                }
                if (isDestroyed) return@runOnUiThread
                saved.onSuccess { reply ->
                    leftOut(reply)?.let { AlertDialog.Builder(this).setMessage(it).setPositiveButton(android.R.string.ok, null).show() }
                    if (reply.optBoolean("sikkatu_sheet")) AlertDialog.Builder(this).setMessage(getString(R.string.sh_sikkatu, name)).setPositiveButton(android.R.string.ok, null).show()
                    val earlier = ExchangeInbox.earlierEdits(dir, name, known)
                    binding.statusText.text =
                        if (earlier == null) getString(R.string.save_next_done, name) else getString(R.string.save_next_beside, name, earlier)
                }.onFailure { e ->
                    binding.statusText.text = getString(R.string.ed_save_failed, DrawingEditor.message(e))
                    if (!allowLoss) offerLossy(e) { saveNext(allowLoss = true) }
                }
            }
        }
    }

    // ==================== end of the editing block ====================

    /** The tabs share the width of the panel; on a phone, where their words need more, the row scrolls sideways. */
    private fun tabRow(): View {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(tabButton(getString(R.string.s0353), FilePanelTab.IMPORT))
            addView(tabButton(getString(R.string.s0255), FilePanelTab.RECENT))
            addView(tabButton(getString(R.string.s0354), FilePanelTab.FAVORITES))
            addView(tabButton(getString(R.string.s0355), FilePanelTab.ALL_FILES))
            addView(tabButton(getString(R.string.s0148), FilePanelTab.SEARCH))
        }
        return HorizontalScrollView(this).apply {
            isFillViewport = true
            isHorizontalScrollBarEnabled = false
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = 10.dp }
            addView(row)
            val chosen = row.getChildAt(currentPanelTab.ordinal)
            doOnLayout { scrollTo((chosen.left + chosen.width / 2 - width / 2).coerceAtLeast(0), 0) } // the tab that is on is seen
        }
    }

    private fun tabButton(label: String, tab: FilePanelTab): TextView {
        return TextView(this).apply {
            text = label
            textSize = 12f
            maxLines = 1
            gravity = Gravity.CENTER
            setPadding(10.dp, 8.dp, 10.dp, 8.dp)
            setTextColor(getColor(if (currentPanelTab == tab) R.color.btnPrimaryText else R.color.btnText))
            background = getDrawable(if (currentPanelTab == tab) R.drawable.bg_btn_primary else R.drawable.bg_btn)
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginEnd = 5.dp
            }
            setOnClickListener {
                currentPanelTab = tab
                renderFilePanel()
            }
        }
    }

    /** A small oval button; neighbouring ones stand side by side in a framed group (see [SideColumn]). */
    private fun actionRow(@StringRes label: Int, block: () -> Unit): TextView =
        CadUi.pill(this, getString(label), CadUi.Look.NORMAL, ButtonGlyphs.of(label), block)

    private fun actionRow(label: String, glyph: Glyph?, block: () -> Unit): TextView =
        CadUi.pill(this, label, CadUi.Look.NORMAL, glyph, block)

    /** A button of the destructive kind (delete): reddish. */
    private fun dangerRow(@StringRes label: Int, block: () -> Unit): TextView =
        CadUi.pill(this, getString(label), CadUi.Look.DANGER, ButtonGlyphs.of(label), block)

    /** The main button of a group: blue. */
    private fun primaryActionRow(@StringRes label: Int, block: () -> Unit): TextView =
        CadUi.pill(this, getString(label), CadUi.Look.PRIMARY, ButtonGlyphs.of(label), block)

    private fun primaryActionRow(label: String, glyph: Glyph?, block: () -> Unit): TextView =
        CadUi.pill(this, label, CadUi.Look.PRIMARY, glyph, block)

    /** An "add object" button: the tooltip says "Add: <type>". */
    private fun addObjectRow(type: String, glyph: Glyph, block: () -> Unit): TextView {
        val pill = CadUi.pill(this, type, CadUi.Look.NORMAL, glyph, block)
        CadUi.tip(pill, getString(glyph.tip, type))
        return pill
    }

    /** A button that shows a state (the mode that is on): selected looks pressed. */
    private fun modeRow(@StringRes label: Int, selected: Boolean, block: () -> Unit): TextView {
        val pill = actionRow(label, block)
        pill.isSelected = selected
        return pill
    }

    /** A full-width row of a list (a file, a folder, a hit of the search): dark, not a toolbar button. */
    private fun listRow(label: String, block: () -> Unit): TextView = CadUi.listRow(this, label, block)

    private fun filePreviewRow(
        title: String,
        subtitle: String,
        badge: String,
        onOpen: (() -> Unit)?,
        onDetail: () -> Unit,
        last: Pair<Int, () -> Unit>? = null
    ): LinearLayout {
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(11.dp, 8.dp, 11.dp, 8.dp)
            background = getDrawable(R.drawable.bg_list_row)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = 6.dp }
            setOnClickListener { onDetail() }
        }
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        header.addView(TextView(this).apply {
            text = title
            textSize = 13.5f
            setTextColor(getColor(R.color.panelTextPrimary))
            setTypeface(typeface, android.graphics.Typeface.BOLD)
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        })
        header.addView(TextView(this).apply {
            text = badge
            textSize = 10f
            gravity = Gravity.CENTER
            setTextColor(getColor(R.color.textOnDark))
            background = getDrawable(R.drawable.bg_chip)
            setPadding(8.dp, 4.dp, 8.dp, 4.dp)
        })
        root.addView(header)
        root.addView(TextView(this).apply {
            text = subtitle.ifBlank { getString(R.string.s0356) }
            textSize = 11f
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
            setTextColor(getColor(R.color.panelTextSecondary))
            setPadding(0, 4.dp, 0, 0)
        })
        val actions = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.END
            setPadding(0, 5.dp, 0, 0)
        }
        onOpen?.let { actions.addView(compactAction(getString(R.string.s0357), it)) }
        actions.addView(compactAction(getString(R.string.s0358), onDetail))
        last?.let { (label, act) -> actions.addView(compactAction(getString(label), act)) }
        root.addView(actions)
        return root
    }

    private fun compactAction(label: String, block: () -> Unit): TextView {
        return TextView(this).apply {
            text = label
            textSize = 12f
            maxLines = 1
            gravity = Gravity.CENTER
            setTextColor(getColor(R.color.btnText))
            background = getDrawable(R.drawable.bg_btn)
            setPadding(12.dp, 6.dp, 12.dp, 6.dp)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { marginStart = 6.dp }
            setOnClickListener { block() }
        }
    }

    private fun showStoredFileDetail(ref: StoredFileRef, allowHistoryActions: Boolean) {
        showSidePanel(binding.actionFile, getString(R.string.s0361))
        binding.sideContent.removeAllViews()
        binding.sideContent.addView(actionRow(R.string.s0362) { renderFilePanel() })
        binding.sideContent.addView(sectionTitle(ref.name))
        binding.sideContent.addView(infoLine(getString(R.string.s0213), fileTypeBadge(ref.name)))
        binding.sideContent.addView(infoLine(getString(R.string.s0363), formatHistoryTime(ref.openedAt)))
        binding.sideContent.addView(infoLine(getString(R.string.s0099), if (ref.pinned) getString(R.string.s0364) else getString(R.string.s0365)))
        binding.sideContent.addView(infoLine(getString(R.string.s0366), getString(when {
            libraryStore.isOwn(ref) -> R.string.files_own
            ref.managed -> R.string.s0367
            else -> R.string.s0368
        })))
        binding.sideContent.addView(infoLine(getString(R.string.s0369), ref.localPath ?: ref.uri))
        ref.sourceUri?.takeIf { it != ref.uri }?.let { binding.sideContent.addView(infoLine(getString(R.string.s0370), it)) }
        addSizeAndTime(Uri.parse(ref.uri))
        binding.sideContent.addView(primaryActionRow(R.string.s0374) { openUri(Uri.parse(ref.uri), persistPermission = false) })
        if (allowHistoryActions) {
            binding.sideContent.addView(actionRow(if (ref.pinned) R.string.s0375 else R.string.s0376) {
                libraryStore.togglePinRecentFile(ref.uri)
                binding.statusText.text = getString(R.string.s0377)
                renderFilePanel()
            })
            if (libraryStore.isOwn(ref)) {
                // the list is the only way to it in the app: it is not taken off the list, it is deleted or it stays
                binding.sideContent.addView(dangerRow(R.string.files_delete) { askDeleteOwn(ref) })
            } else {
                binding.sideContent.addView(actionRow(R.string.s0378) { forget(ref) })
                if (ref.managed) binding.sideContent.addView(actionRow(R.string.s0379) { deleteCopy(ref) })
            }
        }
    }

    /** The size and the last change of a file; the app's own files are asked directly, the system answers only for documents. */
    private fun addSizeAndTime(uri: Uri) {
        val file = uri.path?.takeIf { uri.scheme == "file" }?.let { File(it) }
        val document = if (file == null) DocumentFile.fromSingleUri(this, uri) else null
        val size = file?.length() ?: document?.length() ?: 0L
        val changed = file?.lastModified() ?: document?.lastModified() ?: 0L
        binding.sideContent.addView(infoLine(getString(R.string.s0372), formatFileSize(size)))
        binding.sideContent.addView(infoLine(getString(R.string.s0373), if (changed > 0L) formatHistoryTime(changed) else getString(R.string.s0006)))
    }

    private fun showCurrentFileDetail() {
        val uri = currentUri ?: return
        val fileName = currentFileName ?: queryFileName(uri) ?: getString(R.string.s0093)
        showSidePanel(binding.actionFile, getString(R.string.s0380))
        panelAgain = { showCurrentFileDetail() }
        binding.sideContent.removeAllViews()
        binding.sideContent.addView(actionRow(R.string.s0381) {
            currentPanelTab = FilePanelTab.IMPORT
            renderFilePanel()
        })
        binding.sideContent.addView(sectionTitle(fileName))
        binding.sideContent.addView(infoLine(getString(R.string.s0213), fileTypeBadge(fileName)))
        binding.sideContent.addView(infoLine(getString(R.string.s0382), currentFileSummary()))
        binding.sideContent.addView(infoLine(getString(R.string.s0369), uri.path.takeIf { uri.scheme == "file" } ?: uri.toString()))
        addSizeAndTime(uri)
        binding.sideContent.addView(actionRow(if (libraryStore.isFavorite(uri)) R.string.s0383 else R.string.s0084) {
            val added = libraryStore.toggleFavorite(uri, fileName)
            binding.statusText.text = if (added) getString(R.string.s0096, fileName) else getString(R.string.s0097, fileName)
            showCurrentFileDetail()
        })
        binding.sideContent.addView(primaryActionRow(R.string.s0384) { openDocument.launch(arrayOf("*/*")) })
    }

    private fun fileTypeBadge(name: String): String {
        return when (name.substringAfterLast('.', "").lowercase(Locale.getDefault())) {
            "dxf" -> "DXF"
            "dwg" -> "DWG"
            "pdf" -> "PDF"
            "ifc" -> "IFC"
            else -> getString(R.string.s0083)
        }
    }

    /** "DXF drawing · 52 objects · 13 layers · 20,000 × 30,000 mm". */
    private fun currentFileSummary(): String {
        val parsed = currentParsed ?: return getString(R.string.s0391)
        val kind = if (parsed is ParsedCadFile.Dwg) getString(R.string.s0390, parsed.preview.readableVersion) else getString(R.string.s0386)
        val document = currentPreviewDocument ?: return kind
        return listOfNotNull(
            kind,
            counted(R.plurals.objects_count, objectsByType(document).values.sum()),
            counted(R.plurals.layers_count, document.layers.size),
            DrawingUnits.size(document.bounds.width, document.bounds.height, document.units, say).takeIf { document.entities.isNotEmpty() },
        ).joinToString(" · ")
    }

    private fun formatFileSize(bytes: Long): String {
        if (bytes <= 0L) return getString(R.string.s0006)
        val kb = bytes / 1024.0
        val mb = kb / 1024.0
        return if (mb >= 1.0) "%.2f MB".format(mb) else "%.1f KB".format(kb)
    }

    private fun swipeableHistoryRow(
        name: String,
        subtitle: String,
        removable: Boolean,
        onOpen: () -> Unit,
        onPin: () -> Unit,
        onDelete: () -> Unit
    ): FrameLayout {
        val actionWidth = 176.dp.toFloat()
        val root = FrameLayout(this).apply {
            clipChildren = true
            clipToPadding = true
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                bottomMargin = 10.dp
            }
        }
        val actionContainer = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            layoutParams = FrameLayout.LayoutParams(actionWidth.toInt(), FrameLayout.LayoutParams.MATCH_PARENT, Gravity.END)
        }
        val pinView = TextView(this).apply {
            text = getString(R.string.s0392)
            gravity = Gravity.CENTER
            setTextColor(getColor(android.R.color.white))
            setBackgroundColor(0xFF4F8EF7.toInt())
            layoutParams = LinearLayout.LayoutParams(88.dp, LinearLayout.LayoutParams.MATCH_PARENT)
            setOnClickListener { onPin() }
            visibility = if (removable) View.VISIBLE else View.GONE
        }
        val deleteView = TextView(this).apply {
            text = getString(R.string.s0359)
            gravity = Gravity.CENTER
            setTextColor(getColor(android.R.color.white))
            setBackgroundColor(0xFFD9534F.toInt())
            layoutParams = LinearLayout.LayoutParams(88.dp, LinearLayout.LayoutParams.MATCH_PARENT)
            setOnClickListener { onDelete() }
            visibility = if (removable) View.VISIBLE else View.GONE
        }
        val contentView = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            layoutParams = FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.WRAP_CONTENT
            )
            setPadding(18.dp, 16.dp, 18.dp, 16.dp)
            background = getDrawable(R.drawable.bg_panel)
            addView(TextView(context).apply {
                text = name
                textSize = 16f
                setTextColor(getColor(R.color.panelTextPrimary))
            })
            addView(TextView(context).apply {
                text = subtitle
                textSize = 12f
                setTextColor(getColor(R.color.panelTextSecondary))
            })
            addView(TextView(context).apply {
                text = getString(R.string.s0357)
                textSize = 12f
                setTextColor(getColor(R.color.panelTextPrimary))
                gravity = Gravity.END
                setPadding(0, 10.dp, 0, 0)
                background = getDrawable(R.drawable.bg_chip)
                setPadding(12.dp, 8.dp, 12.dp, 8.dp)
                setOnClickListener { onOpen() }
            })
            translationX = 0f
            var startX = 0f
            var startY = 0f
            var startTranslation = 0f
            var dragged = false
            var swiping = false
            val touchSlop = 40.dp.toFloat()
            setOnTouchListener { _, event ->
                when (event.actionMasked) {
                    MotionEvent.ACTION_DOWN -> {
                        if (removable && expandedHistoryContent != null && expandedHistoryContent != this) {
                            expandedHistoryContent?.translationX = 0f
                            expandedHistoryContent = null
                        }
                        startX = event.rawX
                        startY = event.rawY
                        startTranslation = translationX
                        dragged = false
                        swiping = false
                        true
                    }
                    MotionEvent.ACTION_MOVE -> {
                        if (!removable) {
                            return@setOnTouchListener false
                        }
                        val deltaX = event.rawX - startX
                        val deltaY = event.rawY - startY
                        if (!swiping) {
                            if (kotlin.math.abs(deltaX) < touchSlop) {
                                return@setOnTouchListener false
                            }
                            if (deltaX >= 0f || kotlin.math.abs(deltaX) <= kotlin.math.abs(deltaY) * 1.4f) {
                                parent.requestDisallowInterceptTouchEvent(false)
                                return@setOnTouchListener false
                            }
                            parent.requestDisallowInterceptTouchEvent(true)
                            swiping = true
                        }
                        if (!dragged && kotlin.math.abs(deltaX) < touchSlop * 1.2f) {
                            return@setOnTouchListener true
                        }
                        val target = (startTranslation + deltaX).coerceIn(-actionWidth, 0f)
                        translationX = target
                        dragged = true
                        true
                    }
                    MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                        if (!removable) {
                            val totalDx = event.rawX - startX
                            val totalDy = event.rawY - startY
                            if (
                                event.actionMasked == MotionEvent.ACTION_UP &&
                                kotlin.math.abs(totalDx) < touchSlop &&
                                kotlin.math.abs(totalDy) < touchSlop
                            ) {
                                onOpen()
                            }
                            return@setOnTouchListener true
                        }
                        if (dragged) {
                            translationX = if (translationX <= -actionWidth / 2f) -actionWidth else 0f
                            expandedHistoryContent = if (translationX != 0f) this else null
                            parent.requestDisallowInterceptTouchEvent(false)
                            true
                        } else {
                            if (translationX != 0f) {
                                translationX = 0f
                                expandedHistoryContent = null
                                true
                            } else {
                                parent.requestDisallowInterceptTouchEvent(false)
                                true
                            }
                        }
                    }
                    else -> false
                }
            }
        }
        actionContainer.addView(pinView)
        actionContainer.addView(deleteView)
        root.addView(actionContainer)
        root.addView(contentView)
        return root
    }

    private fun formatHistoryTime(timestamp: Long): String = AppLanguage.formatHistoryTime(timestamp)

    private fun infoLine(key: String, value: String): LinearLayout = entryView(key, value)

    private fun sectionTitle(title: String): TextView {
        return TextView(this).apply {
            text = title
            textSize = 13f
            setTextColor(getColor(R.color.panelTextSecondary))
            setTypeface(typeface, android.graphics.Typeface.BOLD)
            setPadding(2.dp, 14.dp, 0, 7.dp)
        }
    }

    private fun entryView(key: String, value: String): LinearLayout {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(4.dp, 10.dp, 4.dp, 10.dp)
            // Info block - NOT a button: flat background, no border
            background = getDrawable(R.drawable.bg_info_card)
            val params = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            )
            params.bottomMargin = 8.dp
            layoutParams = params
        }
        val label = TextView(this).apply {
            text = key
            textSize = 11f
            setTextColor(getColor(R.color.panelTextSecondary))
        }
        val content = TextView(this).apply {
            text = value.ifBlank { " " }
            textSize = 14f
            setTextColor(getColor(R.color.panelTextPrimary))
            gravity = Gravity.START
            setPadding(0, 3.dp, 0, 0)
        }
        row.addView(label)
        row.addView(content)
        return row
    }

    private fun queryFileName(uri: Uri): String? {
        if (uri.scheme == "file") {
            return uri.lastPathSegment?.substringAfterLast('/')
        }
        return runCatching { // the right to read it may have gone with the process that was given it
            contentResolver.query(uri, null, null, null, null)?.use { cursor ->
                val nameIndex = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (cursor.moveToFirst() && nameIndex >= 0) cursor.getString(nameIndex) else null
            }
        }.getOrNull()
    }

    private val Int.dp: Int
        get() = (this * resources.displayMetrics.density).toInt()

    override fun onMeasureUpdated(text: String?) {
        if (text != null) binding.metaChip.chip(text) else showFileMeta()
    }

    /** A chip after "Scale": its text, or no chip at all when there is none. */
    private fun TextView.chip(value: CharSequence?) {
        text = value
        visibility = if (value.isNullOrBlank()) View.GONE else View.VISIBLE
    }

    /** The chip of the file's facts: its layers and units (DXF) or its version (DWG); nothing without a file. */
    private fun showFileMeta() {
        binding.metaChip.chip(
            when (val parsed = currentParsed) {
                is ParsedCadFile.Dxf -> listOfNotNull(
                    counted(R.plurals.layers_count, parsed.document.layers.size),
                    DrawingUnits.sign(parsed.document.units)?.let { getString(it) },
                ).joinToString(" · ")
                is ParsedCadFile.Dwg -> parsed.preview.readableVersion
                null -> null
            }
        )
    }

    /** A tap on the canvas: the core says what is under it (stage С7), the canvas outlines it and the panel shows it. */
    override fun onCanvasTap(x: Double, y: Double, tolerance: Double) {
        if (placeAsked != null) {
            noPlace(Point2(x, y))
            return
        }
        if (notes.touched(Point2(x, y))) return
        binding.statusText.text = getString(R.string.point_xy, DrawingUnits.number(x), DrawingUnits.number(y))
        val ed = editor ?: return
        val others = if (isSketch() && sheet == null) HouseSketch.otherStoreys(currentPreviewDocument?.layers.orEmpty(), sketchStorey) else emptyList()
        // the other storeys of a sketch are seen, faintly, but a touch is meant for the one that is drawn
        val hidden = layers.hidden + others
        worker.execute {
            val hit = ed.pickAt(x, y, tolerance, hidden, geom = true).getOrNull()?.optJSONArray("hits")?.optJSONObject(0)
            val touched = Picked.fromHit(hit)
            val circle = LineCircle.of(hit)
            onScreen {
                if (editor !== ed) return@onScreen
                val picked = roomUnder(touched, Point2(x, y)) ?: touched
                if (picked != null && picked === touched && circle != null && sheet == null && !isSketch()) {
                    showLineCircle(picked, circle)
                } else if (picked == null) {
                    binding.dxfCanvasView.clearSelection()
                } else {
                    binding.dxfCanvasView.setSelection(picked)
                    onSelectionChanged(picked)
                }
            }
        }
    }
}