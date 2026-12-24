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
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import java.io.File
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/**
 * A screen with a picture and a list of findings beside it: a touch on an entry goes to its place, the list goes to a file
 * as a table. What the versions of a file differ in ([CompareActivity]), what runs into what ([ClashActivity]), what a model
 * lacks of what is required ([RequirementsActivity]).
 *
 * The document that is open on the screen before this one stays open: its session comes in [EXTRA_SESSION] and is never
 * closed here. A second file is opened and closed by this screen.
 */
abstract class PictureListActivity : AppCompatActivity(), GlSceneView.Listener {

    protected val worker = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-list").apply { isDaemon = true } }
    protected val say: Say = { id, args -> getString(id, *args) }

    private lateinit var body: LinearLayout
    protected lateinit var picture: FrameLayout
    protected lateinit var column: SideColumn
    protected lateinit var scroll: ScrollView
    protected lateinit var heading: TextView
    private lateinit var busy: TextView
    protected var gl: GlSceneView? = null
    protected var mesh: MeshModel? = null

    /** The document of the screen before this one. */
    protected var mine = 0L
    protected val title: String get() = intent.getStringExtra(EXTRA_TITLE).orEmpty()

    /** A second file: its session belongs to the worker, which closes it. */
    protected var other: Uri? = null
    protected var otherName = ""
    @Volatile protected var otherSession = 0L

    /** What the screen is called, and the name that its tables begin with while they wait for a place. */
    @get:StringRes
    protected abstract val screenTitle: Int
    protected abstract val exportName: String

    /** The files that this screen can take. */
    protected abstract fun fits(name: String): Boolean

    /** A file of [offerFiles] was chosen. */
    protected abstract fun chosenFile(uri: Uri, name: String)

    protected val pick = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> uri?.let { chosenFile(it, nameOf(it)) } }

    /** The table on its way to the file that the person chooses. */
    private var pendingExport: PendingExport? = null

    private val saveTable = registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri ->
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
        pendingExport = PendingExport.decode(savedInstanceState?.getString(STATE_EXPORT))
        if (pendingExport == null) worker.execute { PendingExport.clean(this, exportName) }
        build()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        other?.let { outState.putString(STATE_OTHER, it.toString()) }
        outState.putString(STATE_NAME, otherName)
        pendingExport?.let { outState.putString(STATE_EXPORT, it.encode()) }
    }

    /** The second file of the screen that was here before the system took it away. */
    protected fun otherOf(state: Bundle?): Pair<Uri, String>? =
        state?.getString(STATE_OTHER)?.let { Uri.parse(it) to state.getString(STATE_NAME).orEmpty() }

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

    protected fun closeOther() {
        val id = otherSession
        otherSession = 0L
        if (id > 0L) CadBridge.close(id)
    }

    // ---------------------------------------------------------------- the screen

    protected fun dp(v: Int) = CadUi.dp(this, v)

    private fun build() {
        heading = TextView(this).apply {
            text = getString(screenTitle)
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

    protected fun caption(text: CharSequence, size: Float = 13f): TextView = TextView(this).apply {
        this.text = text
        textSize = size
        setPadding(dp(4), dp(8), dp(4), dp(6))
        CadUi.darkText(this, secondary = true)
    }

    /** The views of the picture, which a message of [tell] covers. */
    protected open fun pictures(): List<View> = listOfNotNull(gl)

    /** A message in place of the picture; null takes it away. */
    protected fun tell(text: String?) {
        busy.text = text.orEmpty()
        busy.visibility = if (text == null) View.GONE else View.VISIBLE
        if (text != null) busy.bringToFront()
        for (v in pictures()) v.visibility = if (text == null) View.VISIBLE else View.INVISIBLE
    }

    protected fun note(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()

    override fun onGlError(message: String) = tell(message)

    // ---------------------------------------------------------------- a file beside the open one

    /** The files that lie beside the open one and those that were opened lately, as rows at the end of the list, while [still]. */
    protected fun offerFiles(still: () -> Boolean) {
        val own = intent.data
        worker.execute {
            val beside = runCatching { besides(own) }.getOrDefault(emptyList())
            val lately = runCatching {
                FileLibraryStore(this).getRecentFiles().filter { fits(it.name) && it.uri != own.toString() }.take(LATELY).map { Uri.parse(it.uri) to it.name }
            }.getOrDefault(emptyList())
            runOnUiThread {
                if (isDestroyed || !still()) return@runOnUiThread
                for ((label, files) in listOf(R.string.cmp_beside to beside, R.string.cmp_lately to lately)) {
                    if (files.isEmpty()) continue
                    column.addView(caption(getString(label)))
                    for ((uri, name) in files) column.addView(CadUi.listRow(this, name) { chosenFile(uri, name) })
                }
            }
        }
    }

    /**
     * The other files of the exchange folder that [uri] lies in, the newest first: the releases of the same project; after
     * them those that the app does not open by themselves, such as a file of requirements.
     */
    private fun besides(uri: Uri?): List<Pair<Uri, String>> {
        val file = uri?.let { SceneLoader.apiFileOf(this, it) } ?: return emptyList()
        val dir = ApiRuntime.apiDir(this)
        val name = ExchangeInbox.nameOf(dir, file) ?: return emptyList()
        val folder = ExchangeInbox.scan(dir, ApiRuntime.seen(this)).firstOrNull { it.name == name.substringBefore('/') } ?: return emptyList()
        val known = folder.files.filter { it.name != name && fits(it.shortName) }.map { Uri.fromFile(File(dir, it.name)) to it.shortName }
        val opened = folder.files.mapTo(HashSet()) { it.shortName }
        val more = File(dir, folder.name).listFiles().orEmpty().filter { it.isFile && it.name !in opened && fits(it.name) }.sortedBy { it.name }
        return known + more.map { Uri.fromFile(it) to it.name }
    }

    protected fun nameOf(uri: Uri): String {
        val shown = if (uri.scheme != "content") null else runCatching {
            contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
        }.getOrNull()
        return shown ?: uri.lastPathSegment.orEmpty().substringAfterLast('/')
    }

    /** Opens [uri] beside the open document; the core reads it whole, so the copy goes at once. On the worker. */
    protected fun open(uri: Uri, name: String): Long {
        SceneLoader.apiFileOf(this, uri)?.let { return CadBridge.open(it.absolutePath).getOrThrow() }
        val copy = File(cacheDir, "${exportName}_src.${name.substringAfterLast('.', "ifc").lowercase()}")
        try {
            contentResolver.openInputStream(uri)?.use { input -> copy.outputStream().use { input.copyTo(it) } } ?: error("cannot read $uri")
            return CadBridge.open(copy.path).getOrThrow()
        } finally {
            copy.delete()
        }
    }

    // ---------------------------------------------------------------- the picture of a model

    protected fun meshes(session: Long, only: List<String>? = null): VersionPicture.Meshes {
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

    protected fun show(model: MeshModel, keepView: Boolean) {
        val view = gl ?: GlSceneView(this).also {
            it.listener = this
            gl = it
            picture.addView(it, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        }
        mesh = model
        view.setModel(model, keepView)
    }

    /** The camera goes to the box [b] (x, y, z of both corners), with what stands round it; the first of [ids] that is there is chosen. */
    protected fun goTo(b: DoubleArray, ids: List<String>) {
        val model = mesh ?: return
        val view = gl?.takeIf { b.size >= 6 } ?: return
        ids.firstNotNullOfOrNull { model.idOf(it) }?.let { view.setSelected(it) }
        val radius = maxOf(0.5 * Math.sqrt((0..2).sumOf { (b[it + 3] - b[it]) * (b[it + 3] - b[it]) }), NEAREST)
        view.cameraPose(model.centre) { p ->
            val to = CameraPose((b[0] + b[3]) / 2, (b[1] + b[4]) / 2, (b[2] + b[5]) / 2, p.azimuthDeg, maxOf(p.elevationDeg, FROM_ABOVE), radius * AWAY)
            view.restoreCamera(to, model.centre)
        }
    }

    // ---------------------------------------------------------------- the list

    protected fun colored(into: SpannableStringBuilder, text: String, rgb: Int, bold: Boolean = false) {
        val from = into.length
        into.append(text)
        into.setSpan(ForegroundColorSpan(rgb or 0xFF000000.toInt()), from, into.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        if (bold) into.setSpan(StyleSpan(Typeface.BOLD), from, into.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }

    /** The button that saves the list as a table, in the open format or in that of Excel; the system asks where it goes. */
    protected fun saveButton(suffix: String, sheets: () -> List<Table.Sheet>): Pill = saveButtonOf(suffix) { sheets().let { all -> { all } } }

    /** The same for a table that the core is asked for: [sheets] runs on the worker. */
    protected fun saveButtonLater(suffix: String, sheets: () -> List<Table.Sheet>): Pill = saveButtonOf(suffix) { sheets }

    private fun saveButtonOf(suffix: String, sheets: () -> () -> List<Table.Sheet>): Pill =
        CadUi.pill(this, getString(R.string.takeoff_save), glyph = Glyph(R.drawable.ic_save, R.string.takeoff_save)) {
            val formats = listOf(R.string.takeoff_format_ods to Table.Format.ODS, R.string.takeoff_format_xlsx to Table.Format.XLSX)
            AlertDialog.Builder(this)
                .setTitle(R.string.takeoff_save)
                .setAdapter(CadUi.dialogItems(this, formats.map { getString(it.first) })) { _, which ->
                    val (format, all) = formats[which].second to sheets()
                    saveFile("${title.substringBeforeLast('.')}_$suffix.${format.extension}") { file -> file.outputStream().use { format.write(all(), it) } }
                }
                .setNegativeButton(R.string.s0134, null)
                .show()
        }

    /** [write] makes the file that the person then finds a place for; it is offered under [name]. */
    protected fun saveFile(name: String, write: (File) -> Unit) {
        val out = PendingExport.file(this, "$exportName.${name.substringAfterLast('.')}")
        worker.execute {
            val written = runCatching { write(out) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                written.onSuccess {
                    pendingExport = PendingExport(out)
                    saveTable.launch(name)
                }.onFailure { note(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    companion object {
        const val EXTRA_SESSION = "com.sikkatu.sikkatucad.list.SESSION"
        const val EXTRA_TITLE = "com.sikkatu.sikkatucad.list.TITLE"
        private const val STATE_OTHER = "other"
        private const val STATE_NAME = "other_name"
        private const val STATE_EXPORT = "export"

        private const val WIDE_DP = 700
        private const val LIST_DP = 360

        /** So many of the files opened lately are offered. */
        private const val LATELY = 12

        /** The camera goes no nearer than to a ball of this radius, metres, and stands this many radii away. */
        private const val NEAREST = 1.0
        private const val AWAY = 3.2
        private const val FROM_ABOVE = 35.0

        /** Starts [screen] for the open document [session], which was read from [uri] and is called [title]. */
        fun start(from: Activity, screen: Class<out PictureListActivity>, session: Long, title: String, uri: Uri?, more: Intent.() -> Unit = {}) {
            from.startActivity(
                Intent(from, screen).setData(uri).putExtra(EXTRA_SESSION, session).putExtra(EXTRA_TITLE, title).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION).apply(more),
            )
        }
    }
}
