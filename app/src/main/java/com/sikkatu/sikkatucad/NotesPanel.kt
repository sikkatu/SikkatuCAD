// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.annotation.StringRes
import org.json.JSONArray

/**
 * The notes of the open drawing: their pins over the sheet, their list at the side. [open] shows one, [make] a new one at a
 * place, [report] makes the pages that tell of them, [share] hands the file to another program.
 */
class NotesPanel(
    private val host: SheetHost,
    private val open: (NoteBook, SheetNote) -> Unit,
    private val make: (NoteBook, Point2, String?, JSONArray) -> Unit,
    private val report: () -> Unit,
    private val share: (java.io.File) -> Unit,
    /** Shows the paper sheet of this name, or the model (null); then does the rest. */
    private val turnTo: (String?, () -> Unit) -> Unit,
    private val tools: () -> SheetTools,
) {
    private var book: NoteBook? = null
    private var page: NoteBook.Page? = null
    private var sheet: String? = null

    /** The panel is at the side and shows the list. */
    private var isOpen = false

    /** The notes that are done are seen too. */
    private var all = false

    /** The note that was gone to from the list. */
    private var chosen: String? = null

    val notes: List<SheetNote> get() = page?.notes.orEmpty()

    private fun say(@StringRes id: Int, vararg args: Any): String = host.screen.getString(id, *args)

    private val list = NoteList(host.screen, { n -> if (n.at != null) showPlace(n) else book?.let { open(it, n) } }, { n -> book?.let { open(it, n) } })

    /** The drawing of [book] is on the sheet, with its model or with a paper [sheet]; null: none is. */
    fun on(book: NoteBook?, sheet: String?) {
        if (book?.session != this.book?.session || book?.file != this.book?.file) page = null
        this.book = book
        this.sheet = sheet
        pins()
        look()
    }

    /** Somebody may have written a note: the screen of a note, or an agent. */
    fun look() {
        val b = book ?: return
        val had = page?.stamp
        host.work({ b.read(had).getOrThrow() }) { r ->
            if (book !== b) return@work
            r.onSuccess { if (it != null) came(it) }
        }
    }

    private fun came(p: NoteBook.Page) {
        // the note that was being pointed at is there now
        val had = notes.map { it.guid }.toSet()
        if (tools().active.let { it is NoteTool && it.written } && p.notes.any { it.guid !in had }) tools().close()
        page = p
        pins()
        if (isOpen) show()
    }

    private fun seen(): List<SheetNote> = notes.filter { all || !it.done }

    private fun pins() {
        val here = seen().filter { it.at != null && it.sheet == sheet }
        host.canvas.over = if (here.isEmpty()) null else NotePins(host.screen, here, chosen)
    }

    /** A touch of the sheet at [p]: whether it was for a pin. */
    fun touched(p: Point2): Boolean {
        val n = (host.canvas.over as? NotePins)?.under(p, host.canvas.place ?: return false) ?: return false
        open(book ?: return false, n)
        return true
    }

    /** The place of a note, as large as the room for what is drawn there. */
    fun showPlace(n: SheetNote) = turnTo(n.sheet) {
        val at = n.at ?: return@turnTo
        val area = host.canvas.drawnArea()
        val least = maxOf(area?.width ?: 0.0, area?.height ?: 0.0) * 0.12
        val points = n.paths.flatten() + at
        val far = maxOf(least, 1.4 * points.maxOf { maxOf(kotlin.math.abs(it.x - at.x), kotlin.math.abs(it.y - at.y)) }).takeIf { it > 0 } ?: 1.0
        host.showPlace(RectBounds(at.x - far, at.y - far, at.x + far, at.y + far))
        if (n.done) all = true
        chosen = n.guid
        pins()
    }

    // ---- the panel

    fun open() {
        if (book == null) return
        show()
        look()
    }

    private fun show() {
        val sc = host.panel(say(R.string.nt_title)) { show() }
        isOpen = true
        list.fill(sc, notes, all, R.string.nt_none, ::add, ::filter)
        if (notes.isEmpty()) return
        sc.newGroup()
        sc.addView(button(R.string.nt_report) { report() })
        sc.addView(button(R.string.nt_share) { page?.file?.let(share) })
    }

    /** The panel at the side is another one now, or none. */
    fun closed() {
        isOpen = false
    }

    private fun filter(to: Boolean) {
        all = to
        pins()
        show()
    }

    private fun button(@StringRes label: Int, onClick: () -> Unit) = CadUi.pill(host.screen, say(label), glyph = ButtonGlyphs.of(label), onClick = onClick)

    /** A new note: the finger shows where. */
    fun add() {
        val b = book ?: return
        val on = sheet
        tools().let { t -> t.open(NoteTool(t) { p, shapes -> make(b, p, on, shapes) }) }
    }
}

/** The list of the notes of a drawing or of a model at the side: a touch goes to what the note is on, a button opens it. */
class NoteList(private val c: Context, private val go: (SheetNote) -> Unit, private val open: (SheetNote) -> Unit) {
    /** [all]: those that are done too. [none] is said where there is no note yet. */
    fun fill(sc: SideColumn, notes: List<SheetNote>, all: Boolean, @StringRes none: Int, add: () -> Unit, filter: (Boolean) -> Unit) {
        sc.addView(CadUi.pill(c, c.getString(R.string.nt_new), CadUi.Look.PRIMARY, ButtonGlyphs.of(R.string.nt_new), add))
        if (notes.isEmpty()) {
            sc.addView(text(c.getString(none), 13f, secondary = true))
            return
        }
        val done = notes.count { it.done }
        if (done > 0) {
            sc.newGroup()
            sc.addView(CadUi.pill(c, c.getString(R.string.nt_filter_open, notes.size - done), if (all) CadUi.Look.NORMAL else CadUi.Look.PRIMARY) { filter(false) })
            sc.addView(CadUi.pill(c, c.getString(R.string.nt_filter_all, notes.size), if (all) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { filter(true) })
        }
        val today = NoteWords.day(System.currentTimeMillis())
        notes.filter { all || !it.done }.forEach { sc.addView(rowOf(it, today)) }
    }

    private fun rowOf(n: SheetNote, today: String): View {
        val number = TextView(c).apply {
            text = "${n.number}"
            textSize = 13f
            gravity = Gravity.CENTER
            setTextColor(0xffffffff.toInt())
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(if (n.done) NotePins.DONE else NotePins.OPEN)
            }
        }
        val words = LinearLayout(c).apply {
            orientation = LinearLayout.VERTICAL
            addView(text(n.title, 14f).apply { maxLines = 2 })
            addView(text(NoteWords.about(n, ::saying), 12f, secondary = true).apply { if (n.isLate(today)) setTextColor(c.getColor(R.color.btn_text_danger)) })
        }
        val side = CadUi.dp(c, 28)
        return LinearLayout(c).apply {
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundResource(R.drawable.bg_list_row)
            setPadding(CadUi.dp(c, 10), CadUi.dp(c, 6), CadUi.dp(c, 6), CadUi.dp(c, 6))
            isClickable = true
            isFocusable = true
            contentDescription = c.getString(R.string.nt_row, n.number, n.title)
            setOnClickListener { go(n) }
            addView(number, LinearLayout.LayoutParams(side, side))
            addView(words, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = CadUi.dp(c, 10) })
            addView(CadUi.iconButton(c, c.getString(R.string.nt_open_it), glyph = ButtonGlyphs.of(R.string.nt_open_it)) { open(n) }, LinearLayout.LayoutParams(CadUi.dp(c, 42), CadUi.dp(c, 42)))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = CadUi.dp(c, 5) }
        }
    }

    private fun saying(id: Int, args: Array<Any>): String = c.getString(id, *args)

    private fun text(words: String, size: Float, secondary: Boolean = false) = TextView(c).apply {
        text = words
        textSize = size
        CadUi.darkText(this, secondary)
        setPadding(0, CadUi.dp(context, 2), 0, CadUi.dp(context, 2))
    }
}

/** What is told of a note beside its text, in the language of the app. */
object NoteWords {
    /** `2026-12-30` where the person is. */
    fun day(ms: Long): String = java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.ROOT).format(java.util.Date(ms))

    /** A day of a note as people write it. */
    fun date(day: String, locale: java.util.Locale = java.util.Locale.getDefault()): String =
        runCatching { java.text.DateFormat.getDateInstance(java.text.DateFormat.MEDIUM, locale).format(java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.ROOT).parse(day.take(10))!!) }.getOrDefault(day)

    /** "Boris, by 30 Dec 2026 · 2 photos · voice · 1 answer". */
    fun about(n: SheetNote, say: Say): String = listOfNotNull(
        n.assigned.ifEmpty { null },
        n.due.ifEmpty { null }?.let { say(R.string.nt_by, arrayOf(date(it))) },
        n.sheet,
        n.photos.size.takeIf { it > 0 }?.let { say(R.string.nt_photos_n, arrayOf(it)) },
        n.voice.size.takeIf { it > 0 }?.let { say(R.string.nt_voice, emptyArray()) },
        n.comments.size.takeIf { it > 0 }?.let { say(R.string.nt_answers_n, arrayOf(it)) },
        n.author.takeIf { n.assigned.isEmpty() && n.due.isEmpty() }?.ifEmpty { null },
    ).joinToString(" · ")
}
