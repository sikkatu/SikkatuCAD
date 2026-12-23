// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import java.io.File
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/**
 * Two versions of a drawing or of a model side by side in one picture: what was added, removed and changed, one entry for
 * one edit (`compare` of the core), and a touch on an entry goes to its place.
 *
 * The document that is open on the screen before this one stays open and is only read: its session comes in
 * [EXTRA_SESSION] and is never closed here. The other version is opened and closed by this screen.
 */
class CompareActivity : AppCompatActivity(), DxfCanvasView.Listener, GlSceneView.Listener {

    private val worker = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-compare").apply { isDaemon = true } }
    private val say: Say = { id, args -> getString(id, *args) }

    private lateinit var body: LinearLayout
    private lateinit var picture: FrameLayout
    private lateinit var column: SideColumn
    private lateinit var scroll: ScrollView
    private lateinit var heading: TextView
    private lateinit var busy: TextView
    private var canvas: DxfCanvasView? = null
    private var gl: GlSceneView? = null

    /** The document of the screen before this one. */
    private var mine = 0L
    private var isModel = false
    private val title: String get() = intent.getStringExtra(EXTRA_TITLE).orEmpty()

    /** The other version: its session belongs to the worker, which closes it. */
    private var other: Uri? = null
    private var otherName = ""
    @Volatile private var otherSession = 0L

    /** The other version is the newer one. */
    private var swapped = false
    private var look = VersionPicture.Look.BOTH
    private var found: VersionChanges? = null
    private var mesh: MeshModel? = null

    /** The entry that was touched, and the sheet of the drawing in the picture; null: the model. */
    private var chosen: Int? = null
    private var sheet: String? = null
    private var rows: Map<Int, TextView> = emptyMap()

    private val pick = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> uri?.let { compareWith(it, nameOf(it)) } }

    /** The list on its way to the file that the person chooses. */
    private var pendingExport: PendingExport? = null

    private val saveList = registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri ->
        val export = pendingExport
        pendingExport = null
        if (uri == null) {
            export?.discard()
            return@registerForActivityResult note(getString(R.string.save_cancelled))
        }
        worker.execute {
            val done = runCatching {
                if (export == null) {
                    PendingExport.removeEmpty(this, uri)
                    error(getString(R.string.s0041))
                }
                export.writeTo(this, uri)
            }
            export?.discard()
            runOnUiThread { if (!isDestroyed) note(done.fold({ getString(R.string.s0039) }, { getString(R.string.ed_save_failed, DrawingEditor.message(it)) })) }
        }
    }

    /** The language chosen in Settings applies to this screen too (see [AppLanguageContext]). */
    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLanguageContext.wrap(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        mine = intent.getLongExtra(EXTRA_SESSION, 0L)
        isModel = intent.getBooleanExtra(EXTRA_MODEL, false)
        pendingExport = PendingExport.decode(savedInstanceState?.getString(STATE_EXPORT))
        if (pendingExport == null) worker.execute { PendingExport.clean(this, EXPORT_NAME) }
        build()
        val again = savedInstanceState?.getString(STATE_OTHER)?.let { Uri.parse(it) }
        if (again != null) {
            swapped = savedInstanceState.getBoolean(STATE_SWAPPED)
            compareWith(again, savedInstanceState.getString(STATE_NAME).orEmpty())
        } else {
            showChoice()
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        other?.let { outState.putString(STATE_OTHER, it.toString()) }
        outState.putString(STATE_NAME, otherName)
        outState.putBoolean(STATE_SWAPPED, swapped)
        pendingExport?.let { outState.putString(STATE_EXPORT, it.encode()) }
    }

    override fun onResume() {
        super.onResume()
        gl?.onResume()
    }

    override fun onPause() {
        gl?.onPause()
        super.onPause()
    }

    override fun onDestroy() {
        worker.execute { closeOther() }
        worker.shutdown()
        super.onDestroy()
    }

    private fun closeOther() {
        val id = otherSession
        otherSession = 0L
        if (id > 0L) CadBridge.close(id)
    }

    // ---------------------------------------------------------------- the screen

    private fun dp(v: Int) = CadUi.dp(this, v)

    private fun build() {
        heading = TextView(this).apply {
            text = getString(R.string.cmp_title)
            textSize = 16f
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.MIDDLE
            setTypeface(typeface, Typeface.BOLD)
        }
        CadUi.darkText(heading)
        val back = CadUi.pill(this, getString(R.string.viewer_back), glyph = Glyph(R.drawable.ic_back, R.string.viewer_back)) { finish() }
        val header = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(10), dp(12), dp(6))
            addView(back, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(heading, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(12) })
        }
        picture = FrameLayout(this)
        busy = TextView(this).apply {
            gravity = Gravity.CENTER
            textSize = 15f
            setPadding(dp(24), dp(24), dp(24), dp(24))
            visibility = View.GONE
        }
        CadUi.darkText(busy)
        picture.addView(busy, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        column = SideColumn(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(10), dp(6), dp(10), dp(24))
        }
        scroll = ScrollView(this).apply { addView(column, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)) }
        body = LinearLayout(this)
        body.addView(picture)
        body.addView(scroll)
        arrange()
        val match = ViewGroup.LayoutParams.MATCH_PARENT
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(getColor(R.color.panelDark))
            addView(header, LinearLayout.LayoutParams(match, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(body, LinearLayout.LayoutParams(match, 0, 1f))
        })
    }

    /** Side by side on a wide screen, the list under the picture on a narrow one. */
    private fun arrange() {
        val wide = resources.configuration.screenWidthDp >= WIDE_DP
        val match = ViewGroup.LayoutParams.MATCH_PARENT
        body.orientation = if (wide) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL
        picture.layoutParams = if (wide) LinearLayout.LayoutParams(0, match, 1f) else LinearLayout.LayoutParams(match, 0, 1f)
        scroll.layoutParams = if (wide) LinearLayout.LayoutParams(dp(LIST_DP), match) else LinearLayout.LayoutParams(match, 0, 1f)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        arrange()
    }

    private fun caption(text: CharSequence, size: Float = 13f): TextView = TextView(this).apply {
        this.text = text
        textSize = size
        setPadding(dp(4), dp(8), dp(4), dp(6))
        CadUi.darkText(this, secondary = true)
    }

    /** A message in place of the picture; null takes it away. */
    private fun tell(text: String?) {
        busy.text = text.orEmpty()
        busy.visibility = if (text == null) View.GONE else View.VISIBLE
        if (text != null) busy.bringToFront()
        for (v in listOfNotNull<View>(canvas, gl)) v.visibility = if (text == null) View.VISIBLE else View.INVISIBLE
    }

    // ---------------------------------------------------------------- which version

    private fun fits(name: String): Boolean {
        val ext = name.substringAfterLast('.', "").lowercase()
        return if (isModel) ext == "ifc" else ext == "dxf" || ext == "dwg"
    }

    private fun showChoice() {
        found = null
        heading.text = getString(R.string.cmp_title)
        tell(getString(R.string.cmp_choose, title))
        column.removeAllViews()
        column.addView(CadUi.pill(this, getString(R.string.cmp_pick), CadUi.Look.PRIMARY, Glyph(R.drawable.ic_folder, R.string.cmp_pick)) { pick.launch(arrayOf("*/*")) })
        val own = intent.data
        if (own != null) column.addView(CadUi.listRow(this, getString(R.string.cmp_saved)) { compareWith(own, title) })
        val asked = own
        worker.execute {
            val beside = runCatching { besides(asked) }.getOrDefault(emptyList())
            val lately = runCatching {
                FileLibraryStore(this).getRecentFiles().filter { fits(it.name) && it.uri != asked.toString() }.take(LATELY).map { Uri.parse(it.uri) to it.name }
            }.getOrDefault(emptyList())
            runOnUiThread {
                if (isDestroyed || other != null) return@runOnUiThread
                for ((label, files) in listOf(R.string.cmp_beside to beside, R.string.cmp_lately to lately)) {
                    if (files.isEmpty()) continue
                    column.addView(caption(getString(label)))
                    for ((uri, name) in files) column.addView(CadUi.listRow(this, name) { compareWith(uri, name) })
                }
            }
        }
    }

    /** The other files of the exchange folder that [uri] lies in, the newest first: the releases of the same project. */
    private fun besides(uri: Uri?): List<Pair<Uri, String>> {
        val file = uri?.let { SceneLoader.apiFileOf(this, it) } ?: return emptyList()
        val dir = ApiRuntime.apiDir(this)
        val name = ExchangeInbox.nameOf(dir, file) ?: return emptyList()
        val folder = ExchangeInbox.scan(dir, ApiRuntime.seen(this)).firstOrNull { it.name == name.substringBefore('/') } ?: return emptyList()
        return folder.files.filter { it.name != name && fits(it.shortName) }.map { Uri.fromFile(File(dir, it.name)) to it.shortName }
    }

    private fun nameOf(uri: Uri): String {
        val shown = if (uri.scheme != "content") null else runCatching {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
        }.getOrNull()
        return shown ?: uri.lastPathSegment.orEmpty().substringAfterLast('/')
    }

    /** Opens [uri] beside the open document; the core reads it whole, so the copy goes at once. On the worker. */
    private fun open(uri: Uri, name: String): Long {
        SceneLoader.apiFileOf(this, uri)?.let { return CadBridge.open(it.absolutePath).getOrThrow() }
        val copy = File(cacheDir, "compare_src.${name.substringAfterLast('.', if (isModel) "ifc" else "dxf").lowercase()}")
        try {
            contentResolver.openInputStream(uri)?.use { input -> copy.outputStream().use { input.copyTo(it) } } ?: error("cannot read $uri")
            return CadBridge.open(copy.path).getOrThrow()
        } finally {
            copy.delete()
        }
    }

    private fun compareWith(uri: Uri, name: String) {
        if (!fits(name)) {
            tell(getString(R.string.cmp_wrong_kind))
            return
        }
        other = uri
        otherName = name
        chosen = null
        sheet = null
        tell(getString(R.string.cmp_busy))
        column.removeAllViews()
        worker.execute {
            closeOther()
            val opened = runCatching { open(uri, name) }.onSuccess { otherSession = it }
            runOnUiThread { if (!isDestroyed) opened.onSuccess { compare() }.onFailure { failed(it) } }
        }
    }

    private fun failed(t: Throwable) {
        showChoiceAgain()
        tell(DrawingEditor.message(t))
    }

    private fun showChoiceAgain() {
        other = null
        showChoice()
    }

    // ---------------------------------------------------------------- the comparison

    private val newer: Long get() = if (swapped) otherSession else mine
    private val older: Long get() = if (swapped) mine else otherSession

    private fun compare() {
        tell(getString(R.string.cmp_busy))
        heading.text = if (swapped) "$title → $otherName" else "$otherName → $title"
        val (new, old) = newer to older
        worker.execute {
            val got = runCatching {
                val request = JSONObject().put("op", "compare").put("with", JSONObject().put("session", old)).put("max_reply_bytes", 0)
                VersionChanges(CadBridge.call(new, request).getOrThrow(), say)
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess {
                    found = it
                    chosen = null
                    sheet = null
                    showList(it)
                    paint(keepView = false)
                }.onFailure { failed(it) }
            }
        }
    }

    /** The picture for [look] and [sheet]; [then] runs when it is there. */
    private fun paint(keepView: Boolean, then: () -> Unit = {}) {
        val changes = found ?: return
        val (new, old) = newer to older
        val (at, how) = sheet to look
        worker.execute {
            val things = changes.changes.filter { it.sheet == at }.flatMap { it.things }
            val made = runCatching {
                if (isModel) {
                    val now = if (how == VersionPicture.Look.WAS) null else meshes(new)
                    // of the old model only what is gone from its place, unless all of it is looked at
                    val gone = things.filter { it.kind == VersionChanges.Kind.REMOVED || it.kind == VersionChanges.Kind.CHANGED && it.body }.map { it.was }
                    val was = if (how == VersionPicture.Look.NOW || how == VersionPicture.Look.BOTH && gone.isEmpty()) null else meshes(old, if (how == VersionPicture.Look.BOTH) gone else null)
                    VersionPicture.model(was, now, things, how)
                } else {
                    VersionPicture.drawing(scene(old, at), scene(new, at), things, how)
                }
            }
            runOnUiThread {
                if (isDestroyed || found !== changes || look != how || sheet != at) return@runOnUiThread
                made.onSuccess {
                    tell(null)
                    show(it, keepView)
                    then()
                }.onFailure { tell(DrawingEditor.message(it)) }
            }
        }
    }

    private fun meshes(session: Long, only: List<String>? = null): VersionPicture.Meshes {
        val request = JSONObject().put("op", "mesh_buffers").put("bundle", true)
        only?.let { request.put("filter", JSONObject().put("isolate_guids", JSONArray(it))) }
        val bundle = CadBridge.callBytes(session, request).getOrThrow()
        if (bundle.isEmpty()) {
            CadBridge.call(session, request).getOrThrow() // the reason of the failure
            error("mesh_buffers returned no data")
        }
        val parts = ViewBundle.unpack(bundle)
        val ids = JSONObject(String(parts[0], Charsets.UTF_8)).optJSONArray("ids") ?: JSONArray()
        return VersionPicture.Meshes(parts[1], List(ids.length()) { if (ids.isNull(it)) "" else ids.optString(it) })
    }

    private fun scene(session: Long, layout: String?): DxfDocument {
        val request = JSONObject().put("op", "scene")
        layout?.let { request.put("layout", it) }
        return SceneLoader.fromSceneJson(title, CadBridge.call(session, request).getOrThrow())
    }

    private fun show(what: Any, keepView: Boolean) {
        val full = FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT)
        if (what is DxfDocument) {
            val view = canvas ?: DxfCanvasView(this).also {
                it.listener = this
                canvas = it
                picture.addView(it, full)
            }
            // another picture of the same place, not the same drawing after an edit
            val place = view.sheetView().takeIf { keepView }
            view.setDocument(what)
            place?.let { view.showView(it) }
        } else if (what is MeshModel) {
            val view = gl ?: GlSceneView(this).also {
                it.listener = this
                gl = it
                picture.addView(it, full)
            }
            mesh = what
            view.setModel(what, keepView)
        }
    }

    // ---------------------------------------------------------------- the list

    private fun note(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()

    /** The list as a table, in the open format or in that of Excel; the system asks where it goes. */
    private fun askFormat(all: VersionChanges) {
        val formats = listOf(R.string.takeoff_format_ods to Table.Format.ODS, R.string.takeoff_format_xlsx to Table.Format.XLSX)
        AlertDialog.Builder(this)
            .setTitle(R.string.takeoff_save)
            .setAdapter(CadUi.dialogItems(this, formats.map { getString(it.first) })) { _, which -> save(all, formats[which].second) }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun save(all: VersionChanges, format: Table.Format) {
        val out = PendingExport.file(this, "$EXPORT_NAME.${format.extension}")
        val (words, versions) = getString(R.string.cmp_title) to heading.text.toString()
        worker.execute {
            val written = runCatching { out.outputStream().use { format.write(all.sheets(words, versions), it) } }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                written.onSuccess {
                    pendingExport = PendingExport(out)
                    saveList.launch("${title.substringBeforeLast('.')}_changes.${format.extension}")
                }.onFailure { note(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    private fun showList(all: VersionChanges) {
        column.removeAllViews()
        scroll.scrollTo(0, 0)
        if (all.changes.isEmpty()) {
            column.addView(caption(getString(R.string.cmp_same), 16f))
        } else {
            val legend = SpannableStringBuilder()
            for ((kind, label) in listOf(VersionChanges.Kind.ADDED to R.string.cmp_added, VersionChanges.Kind.REMOVED to R.string.cmp_removed, VersionChanges.Kind.CHANGED to R.string.cmp_changed)) {
                if (legend.isNotEmpty()) legend.append("   ")
                colored(legend, "${kind.sign} ${getString(label, all.count(kind))}", kind)
            }
            column.addView(caption(resources.getQuantityString(R.plurals.cmp_edits, all.changes.size, all.changes.size), 16f))
            column.addView(caption(legend))
            for ((l, label) in listOf(VersionPicture.Look.BOTH to R.string.cmp_both, VersionPicture.Look.WAS to R.string.cmp_was, VersionPicture.Look.NOW to R.string.cmp_now)) {
                column.addView(CadUi.pill(this, getString(label), if (l == look) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { lookAt(l) })
            }
        }
        column.newGroup()
        if (all.changes.isNotEmpty()) column.addView(CadUi.pill(this, getString(R.string.takeoff_save), glyph = Glyph(R.drawable.ic_save, R.string.takeoff_save)) { askFormat(all) })
        column.addView(CadUi.pill(this, getString(R.string.cmp_swap), glyph = Glyph(R.drawable.ic_i_compare, R.string.tip_cmp_swap)) {
            swapped = !swapped
            compare()
        })
        column.addView(CadUi.pill(this, getString(R.string.cmp_other), glyph = Glyph(R.drawable.ic_folder, R.string.cmp_other)) { showChoiceAgain() })
        val made = HashMap<Int, TextView>()
        rows = made
        GrowingRows(column, all.changes.size) { i -> CadUi.listRow(this, "") { choose(i) }.also { made[i] = it; word(it, all.changes[i], i == chosen) } }
    }

    private fun colored(into: SpannableStringBuilder, text: String, kind: VersionChanges.Kind, bold: Boolean = false) {
        val from = into.length
        into.append(text)
        into.setSpan(ForegroundColorSpan(VersionPicture.colorOf(kind) or 0xFF000000.toInt()), from, into.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        if (bold) into.setSpan(StyleSpan(Typeface.BOLD), from, into.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }

    /** The words of an entry; the one that is chosen tells what followed from it object by object. */
    private fun word(row: TextView, c: VersionChanges.Change, open: Boolean) {
        val text = SpannableStringBuilder()
        colored(text, "${c.kind.sign} ${c.said.title}", c.kind, bold = true)
        c.sheet?.let { text.append(" · ").append(getString(R.string.cmp_sheet, it)) }
        c.said.words.forEach { text.append('\n').append(it) }
        if (!open) {
            c.after?.let { text.append('\n').append(it) }
        } else {
            for (o in c.others.take(TOLD)) {
                text.append('\n')
                colored(text, "${o.kind.sign} ${o.title}", o.kind)
                if (o.words.isNotEmpty()) text.append(": ").append(o.words.joinToString("; "))
            }
            if (c.others.size > TOLD) text.append('\n').append(getString(R.string.cmp_more, c.others.size - TOLD))
        }
        row.maxLines = Int.MAX_VALUE
        row.ellipsize = null
        row.text = text
        row.isSelected = open
    }

    private fun lookAt(l: VersionPicture.Look) {
        if (l == look) return
        look = l
        found?.let {
            showList(it)
            paint(keepView = true)
        }
    }

    /** An entry was touched in the list or in the picture: its words in full, and its place. */
    private fun choose(i: Int, go: Boolean = true) {
        val all = found?.changes ?: return
        val before = chosen
        chosen = i
        before?.let { b -> rows[b]?.let { word(it, all[b], false) } }
        rows[i]?.let { word(it, all[i], true) }
        if (!go) {
            rows[i]?.let { r -> scroll.post { scroll.smoothScrollTo(0, r.top) } }
            return
        }
        val c = all[i]
        if (c.box == null) return
        if (c.sheet != sheet) {
            sheet = c.sheet
            paint(keepView = false) { goTo(c) }
        } else {
            goTo(c)
        }
    }

    private fun goTo(c: VersionChanges.Change) {
        val b = c.box ?: return
        canvas?.takeIf { b.size >= 4 }?.let { view ->
            // with what stands round it, so that the place is recognised
            val rim = maxOf(b[2] - b[0], b[3] - b[1]) * 0.4
            view.showArea(RectBounds(b[0] - rim, b[1] - rim, b[2] + rim, b[3] + rim))
        }
        val model = mesh ?: return
        gl?.takeIf { b.size >= 6 }?.let { view ->
            c.things.firstNotNullOfOrNull { t -> model.idOf(t.key) ?: model.idOf(t.was) }?.let { view.setSelected(it) }
            val radius = maxOf(0.5 * Math.sqrt((0..2).sumOf { (b[it + 3] - b[it]) * (b[it + 3] - b[it]) }), NEAREST)
            view.cameraPose(model.centre) { p ->
                val to = CameraPose((b[0] + b[3]) / 2, (b[1] + b[4]) / 2, (b[2] + b[5]) / 2, p.azimuthDeg, maxOf(p.elevationDeg, FROM_ABOVE), radius * AWAY)
                view.restoreCamera(to, model.centre)
            }
        }
    }

    // ---------------------------------------------------------------- touches on the picture

    override fun onMeasureUpdated(text: String?) = Unit

    override fun onSelectionChanged(selection: Picked?) = Unit

    /** The smallest of the entries whose place was touched. */
    override fun onCanvasTap(x: Double, y: Double, tolerance: Double) {
        val all = found?.changes ?: return
        all.withIndex().filter { (_, c) ->
            val b = c.box
            c.sheet == sheet && b != null && b.size >= 4 && x >= b[0] - tolerance && x <= b[2] + tolerance && y >= b[1] - tolerance && y <= b[3] + tolerance
        }.minByOrNull { (_, c) -> (c.box!![2] - c.box[0]) * (c.box[3] - c.box[1]) }?.let { choose(it.index, go = false) }
    }

    override fun onPicked(id: Int) {
        val guid = mesh?.guidOf(id) ?: return
        val i = found?.changes?.indexOfFirst { c -> c.things.any { it.key == guid || it.was == guid } } ?: return
        if (i < 0) return
        gl?.setSelected(id)
        choose(i, go = false)
    }

    override fun onGlError(message: String) = tell(message)

    companion object {
        private const val EXTRA_SESSION = "com.sikkatu.sikkatucad.compare.SESSION"
        private const val EXTRA_TITLE = "com.sikkatu.sikkatucad.compare.TITLE"
        private const val EXTRA_MODEL = "com.sikkatu.sikkatucad.compare.MODEL"
        private const val STATE_OTHER = "other"
        private const val STATE_NAME = "other_name"
        private const val STATE_SWAPPED = "swapped"
        private const val STATE_EXPORT = "export"

        /** The files of this screen that wait for a place. */
        private const val EXPORT_NAME = "changes"

        private const val WIDE_DP = 700
        private const val LIST_DP = 360

        /** So many of the files opened lately are offered. */
        private const val LATELY = 12

        /** So many objects are told one by one. */
        private const val TOLD = 40

        /** The camera goes no nearer than to a ball of this radius, metres, and stands this many radii away. */
        private const val NEAREST = 1.0
        private const val AWAY = 3.2
        private const val FROM_ABOVE = 35.0

        /** Compares the open document [session], which was read from [uri] and is called [title], with another version. */
        fun start(from: Activity, session: Long, title: String, uri: Uri?, model: Boolean) {
            from.startActivity(
                Intent(from, CompareActivity::class.java)
                    .setData(uri)
                    .putExtra(EXTRA_SESSION, session)
                    .putExtra(EXTRA_TITLE, title)
                    .putExtra(EXTRA_MODEL, model)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
            )
        }
    }
}
