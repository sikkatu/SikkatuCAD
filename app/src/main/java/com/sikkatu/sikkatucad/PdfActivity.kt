// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.content.Intent
import android.graphics.Typeface
import android.os.Bundle
import android.text.TextUtils
import android.view.Gravity
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.FileProvider
import java.io.File
import java.util.concurrent.Executors
import org.json.JSONObject

/**
 * The drawing on paper, to look at before it goes out: the pages of the PDF, how they are made (while the drawing is open),
 * and where they go: to a file, to a printer, to another app.
 */
class PdfActivity : AppCompatActivity() {

    private val worker = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-plot").apply { isDaemon = true } }
    private lateinit var pages: PdfPages
    private lateinit var heading: TextView
    private lateinit var where: TextView
    private lateinit var choices: FlowLayout
    private lateinit var file: File
    private lateinit var ask: PlotAsk
    private var session = 0L
    private var about: PlotAbout? = null
    private var hasNotes = false
    private var pendingExport: PendingExport? = null

    private val save = registerForActivityResult(ActivityResultContracts.CreateDocument("application/pdf")) { uri ->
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

    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLanguageContext.wrap(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        file = File(intent.getStringExtra(EXTRA_FILE).orEmpty())
        ask = PlotAsk.of(JSONObject(savedInstanceState?.getString(STATE_ASK) ?: intent.getStringExtra(EXTRA_ASK) ?: "{}"))
        hasNotes = intent.getBooleanExtra(EXTRA_NOTES, false)
        pendingExport = PendingExport.decode(savedInstanceState?.getString(STATE_EXPORT))
        if (pendingExport == null) worker.execute { PendingExport.clean(this, EXPORT) }
        // the drawing may be closed by now (Android took the app away meanwhile): then the file is only looked at
        session = intent.getLongExtra(EXTRA_SESSION, 0L).takeIf { it != 0L && it == OpenDrawing.session } ?: 0L
        build()
        pages.open(file) { note(getString(R.string.pl_no_file)) }
        if (session != 0L) worker.execute {
            val got = DrawingEditor(session).plot(JSONObject().put("about", true)).map { PlotAbout(it) }.getOrNull()
            runOnUiThread {
                about = got
                if (!isDestroyed) showChoices()
            }
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(STATE_ASK, ask.json().toString())
        pendingExport?.let { outState.putString(STATE_EXPORT, it.encode()) }
    }

    override fun onDestroy() {
        pages.close()
        worker.shutdown()
        super.onDestroy()
    }

    private fun dp(v: Int) = CadUi.dp(this, v)

    private fun note(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()

    private fun pill(@StringRes label: Int, look: CadUi.Look = CadUi.Look.NORMAL, act: () -> Unit) = CadUi.pill(this, getString(label), look, ButtonGlyphs.of(label), act)

    private fun build() {
        val match = ViewGroup.LayoutParams.MATCH_PARENT
        val wrap = ViewGroup.LayoutParams.WRAP_CONTENT
        heading = TextView(this).apply {
            text = file.name
            textSize = 16f
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.MIDDLE
            setTypeface(typeface, Typeface.BOLD)
            CadUi.darkText(this)
        }
        val header = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(10), dp(12), dp(6))
            addView(CadUi.pill(context, getString(R.string.viewer_back), glyph = Glyph(R.drawable.ic_back, R.string.viewer_back)) { finish() })
            addView(heading, LinearLayout.LayoutParams(0, wrap, 1f).apply { marginStart = dp(12) })
        }
        where = TextView(this).apply {
            textSize = 14f
            gravity = Gravity.CENTER
            minWidth = dp(56)
            CadUi.darkText(this)
        }
        pages = PdfPages(this) { showWhere() }
        val out = FlowLayout(this).apply {
            hGap = dp(8)
            vGap = dp(6)
            setPadding(dp(12), dp(6), dp(12), dp(10))
            addView(pill(R.string.pl_save, CadUi.Look.PRIMARY) { savePdf() })
            addView(pill(R.string.pl_print, CadUi.Look.PRIMARY) { print() })
            addView(pill(R.string.pl_share, CadUi.Look.PRIMARY) { share() })
        }
        val turn = LinearLayout(this).apply {
            gravity = Gravity.CENTER
            addView(CadUi.iconButton(context, getString(R.string.pl_before), glyph = Glyph(R.drawable.ic_back, R.string.pl_before)) { pages.show(pages.page - 1) }, LinearLayout.LayoutParams(dp(42), dp(42)))
            addView(where)
            addView(CadUi.iconButton(context, getString(R.string.pl_after), glyph = Glyph(R.drawable.ic_forward, R.string.pl_after)) { pages.show(pages.page + 1) }, LinearLayout.LayoutParams(dp(42), dp(42)))
        }
        choices = FlowLayout(this).apply {
            hGap = dp(8)
            vGap = dp(6)
            setPadding(dp(12), dp(6), dp(12), 0)
        }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(getColor(R.color.panelDark))
            addView(header, LinearLayout.LayoutParams(match, wrap))
            addView(pages, LinearLayout.LayoutParams(match, 0, 1f))
            addView(turn, LinearLayout.LayoutParams(match, wrap).apply { topMargin = dp(4) })
            addView(choices, LinearLayout.LayoutParams(match, wrap))
            addView(out, LinearLayout.LayoutParams(match, wrap))
        })
        showWhere()
    }

    private fun showWhere() {
        where.text = if (pages.count == 0) "" else "${pages.page + 1}/${pages.count}"
    }

    // ---- how it is made

    /** The paper is chosen here for the sheets of the drawing only: that of the model was laid over it. */
    private fun showChoices() {
        choices.removeAllViews()
        val can = about ?: return
        val sheets = !ask.sheets.isNullOrEmpty()
        fun value(@StringRes what: Int, words: String, act: () -> Unit) = choices.addView(CadUi.pill(this, words, glyph = ButtonGlyphs.of(what), onClick = act))
        if (sheets) {
            value(R.string.pl_paper, ask.paper ?: getString(R.string.pl_paper_own)) { askPaper(can) }
            if (ask.paper != null) choices.addView(CadUi.pill(this, getString(R.string.pl_tiles_own), if (ask.tiles) CadUi.Look.PRIMARY else CadUi.Look.NORMAL, ButtonGlyphs.of(R.string.pl_tiles)) { again(ask.copy(tiles = !ask.tiles)) })
        }
        value(R.string.pl_colors, getString(PlotTool.colorWord(ask.colors))) { again(ask.copy(colors = PlotAsk.Colors.entries.let { it[(it.indexOf(ask.colors) + 1) % it.size] })) }
        if (hasNotes) value(R.string.pl_notes, getString(PlotTool.notesWord(ask.notes))) {
            val next = PlotAsk.Notes.entries.let { it[(it.indexOf(ask.notes) + 1) % it.size] }
            // a file of the notes alone has to have some
            again(ask.copy(notes = if (next == PlotAsk.Notes.NONE && ask.sheets?.isEmpty() == true) PlotAsk.Notes.OPEN else next))
        }
    }

    private fun askPaper(can: PlotAbout) {
        val items = listOf(getString(R.string.pl_paper_own)) + can.papers
        AlertDialog.Builder(this)
            .setTitle(R.string.pl_paper)
            .setSingleChoiceItems(CadUi.dialogChoices(this, items), can.papers.indexOf(ask.paper) + 1) { d, i ->
                d.dismiss()
                again(ask.copy(paper = can.papers.getOrNull(i - 1), tiles = ask.tiles && i > 0))
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun again(to: PlotAsk) {
        val was = ask
        ask = to
        showChoices()
        worker.execute {
            val done = write(this, session, to, file)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                done.onSuccess { pages.open(file) { note(getString(R.string.pl_no_file)) } }.onFailure {
                    ask = was
                    showChoices()
                    note(DrawingEditor.message(it))
                }
            }
        }
    }

    // ---- where it goes

    private fun savePdf() {
        val copy = PendingExport.file(this, "$EXPORT.pdf")
        worker.execute {
            val done = runCatching { file.copyTo(copy, overwrite = true) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                done.onSuccess {
                    pendingExport = PendingExport(copy)
                    save.launch(file.name)
                }.onFailure { note(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    private fun share() {
        val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", file)
        val send = Intent(Intent.ACTION_SEND).setType("application/pdf").putExtra(Intent.EXTRA_STREAM, uri).putExtra(Intent.EXTRA_SUBJECT, file.nameWithoutExtension)
        send.clipData = android.content.ClipData.newRawUri("", uri)
        send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        startActivity(Intent.createChooser(send, getString(R.string.pl_share)))
    }

    private fun print() = startActivity(PrintActivity.intent(this, file, pages.pointsOf(0), pages.count, colored = ask.colors == PlotAsk.Colors.OWN))

    companion object {
        private const val EXTRA_FILE = "file"
        private const val EXTRA_ASK = "ask"
        private const val EXTRA_SESSION = "session"
        private const val EXTRA_NOTES = "has_notes"
        private const val STATE_ASK = "ask"
        private const val STATE_EXPORT = "export"
        private const val EXPORT = "plot"

        /** The words that the pages have besides the drawing, in the language of the app. */
        private fun words(c: Context): JSONObject = JSONObject().apply {
            for ((key, id) in listOf(
                "m" to R.string.scale_unit_m, "mm" to R.string.scale_unit_mm, "ft" to R.string.unit_ft, "in" to R.string.unit_in, "notes" to R.string.nt_title,
                "open" to R.string.nt_open, "closed" to R.string.nt_closed, "assigned" to R.string.nt_assigned, "due" to R.string.nt_due,
            )) put(key, c.getString(id))
            put(".", java.text.DecimalFormatSymbols.getInstance(c.resources.configuration.locales[0]).decimalSeparator.toString())
        }

        /** Writes what [ask] says of the drawing of [session] into [file]. Not for the thread of the screen. */
        fun write(c: Context, session: Long, ask: PlotAsk, file: File): Result<JSONObject> {
            file.parentFile?.mkdirs()
            val date = java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM, c.resources.configuration.locales[0]).format(java.util.Date())
            val request = ask.json().put("title", file.nameWithoutExtension.removeSuffix(ofNotes(c))).put("date", date).put("words", words(c))
            NoteAuthor.name(c)?.let { request.put("author", it) }
            return DrawingEditor(session).savePdf(request, file.path)
        }

        /** Where the PDF of the drawing [name] is made; the pages with only its notes have a name of their own, so that neither is saved over the other. */
        fun fileOf(c: Context, name: String, ask: PlotAsk): File =
            File(File(c.cacheDir, "pdf"), name.substringBeforeLast('.').ifBlank { "drawing" } + (if (ask.onlyNotes) ofNotes(c) else "") + ".pdf")

        private fun ofNotes(c: Context): String = " - " + c.getString(R.string.nt_title)

        fun start(c: Context, file: File, session: Long, ask: PlotAsk, hasNotes: Boolean) = c.startActivity(
            Intent(c, PdfActivity::class.java).putExtra(EXTRA_FILE, file.path).putExtra(EXTRA_SESSION, session).putExtra(EXTRA_ASK, ask.json().toString()).putExtra(EXTRA_NOTES, hasNotes)
        )
    }
}
