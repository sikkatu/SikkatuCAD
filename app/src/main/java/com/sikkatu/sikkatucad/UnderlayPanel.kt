// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.graphics.Bitmap
import android.net.Uri
import android.view.Gravity
import android.view.ViewGroup
import android.widget.CheckBox
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextView
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import java.io.File
import kotlin.math.hypot

/**
 * The picture under the drawing, for the person: chosen from the files, put to scale by a line along a size that is known,
 * moved, made paler, hidden, taken away. A sketch has one under each of its storeys. [pick] asks the system for a file,
 * which comes back through [add].
 */
class UnderlayPanel(private val host: SheetHost, private val store: UnderlayStore, private val pick: () -> Unit) {

    /** The drawing on the sheet, by its URI, and the storey that is drawn on; [sketch]: it is a house sketch in millimetres. */
    private data class Sheet(val drawing: String, val storey: Int, val sketch: Boolean, val units: String?)

    private var sheet: Sheet? = null

    /** A file that was chosen while the system had taken the app away: it is for the drawing that is read again. */
    private var waiting: Uri? = null
    private var picture: Backdrop.Picture? = null

    /** There is a picture under the sheet. */
    val isThere: Boolean get() = picture != null

    /** Puts the picture back where it was while a finger carries it; null: nothing is carried. */
    var putBack: (() -> Unit)? = null
        private set

    private fun say(@StringRes id: Int, vararg args: Any): String = host.screen.getString(id, *args)

    /** The sheet shows the storey [storey] of [drawing] now (null: a sheet with nothing under it). */
    fun on(drawing: String?, storey: Int, sketch: Boolean, units: String?) {
        val next = drawing?.let { Sheet(it, storey, sketch, units) }
        val now = sheet
        sheet = next
        if (now != null && next != null && now.drawing == next.drawing && now.storey == next.storey && picture != null) return
        put(null)
        if (next == null) return
        waiting?.let {
            waiting = null
            add(it)
            return
        }
        host.work({ store.of(next.drawing).firstOrNull { it.storey == next.storey }?.let { Backdrop.Picture(UnderlayPictures.read(store.image(next.drawing, it)), it) } }) { read ->
            if (sheet == next) read.onSuccess { put(it) }
        }
    }

    private fun put(p: Backdrop.Picture?) {
        picture = p
        host.canvas.setBackdrop(p)
    }

    /** The picture lies as [u] says from now on; [keep]: this is written down too. */
    private fun place(u: Underlay, keep: Boolean = true) {
        val at = sheet ?: return
        put(Backdrop.Picture((picture ?: return).bitmap, u))
        if (keep) host.work({ store.put(at.drawing, u) }) { done -> done.onFailure { host.say(say(R.string.ul_failed, it.message.orEmpty())) } }
    }

    // ---- the panel

    fun open() {
        val at = sheet ?: return
        val panel = host.panel(if (at.sketch) say(R.string.ul_title_storey, at.storey) else say(R.string.ul_title)) { open() }
        val u = picture?.place
        if (u == null) {
            panel.addView(words(say(R.string.ul_what)))
            panel.addView(button(R.string.ul_pick, CadUi.Look.PRIMARY) { pick() })
            return
        }
        panel.addView(words(if (u.scaled) sizeOf(u, at) else say(R.string.ul_no_scale)))
        panel.newGroup()
        panel.addView(button(R.string.ul_scale, if (u.scaled) CadUi.Look.NORMAL else CadUi.Look.PRIMARY) { scale() })
        panel.addView(button(R.string.ul_move) { move() })
        panel.addView(button(if (u.shown) R.string.ul_hide else R.string.ul_show) {
            place(u.copy(shown = !u.shown))
            open()
        })
        val label = words(say(R.string.ul_opacity, u.opacity))
        panel.addView(label)
        panel.addView(SeekBar(host.screen).apply {
            max = Underlay.OPACITY.last - Underlay.OPACITY.first
            progress = u.opacity - Underlay.OPACITY.first
            contentDescription = say(R.string.ul_opacity, u.opacity)
            CadUi.darkSlider(this)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                private fun value() = progress + Underlay.OPACITY.first
                override fun onProgressChanged(bar: SeekBar, value: Int, byPerson: Boolean) {
                    label.text = say(R.string.ul_opacity, value())
                    // what the panel shows may be of a picture that the switches below have changed since
                    if (byPerson) picture?.place?.let { place(it.copy(opacity = value()), keep = false) }
                }

                override fun onStartTrackingTouch(bar: SeekBar) = Unit
                override fun onStopTrackingTouch(bar: SeekBar) {
                    picture?.place?.let { place(it.copy(opacity = value())) }
                }
            })
        })
        panel.addView(CheckBox(host.screen).apply {
            text = say(R.string.ul_negative)
            isChecked = u.negative
            CadUi.darkCheck(this)
            setOnCheckedChangeListener { _, on -> picture?.place?.let { place(it.copy(negative = on)) } }
        })
        panel.newGroup()
        panel.addView(button(R.string.ul_replace) { pick() })
        panel.addView(button(R.string.ul_remove, CadUi.Look.DANGER) { askRemove() })
    }

    private fun words(text: String) = TextView(host.screen).apply {
        this.text = text
        textSize = 13f
        CadUi.darkText(this)
        val gap = CadUi.dp(context, 6)
        setPadding(0, gap, 0, gap)
    }

    private fun button(@StringRes label: Int, look: CadUi.Look = CadUi.Look.NORMAL, onClick: () -> Unit) =
        CadUi.pill(host.screen, say(label), look, ButtonGlyphs.of(label), onClick)

    private fun sign(at: Sheet): String = DrawingUnits.sign(at.units)?.let { say(it) }.orEmpty()

    /** Nobody measures a house in parts of a millimetre. */
    private fun decimals(at: Sheet): Int = if (at.units == "Millimeters") 0 else 3

    /** "Drawn to scale: the picture is 14.2 × 10 m". */
    private fun sizeOf(u: Underlay, at: Sheet): String {
        val mm = ScaleBar.mmPerUnit(at.units)
        val (w, h) = Pair(u.width * u.unit, u.height * u.unit)
        return if (mm == null) say(R.string.ul_size, DrawingUnits.number(w, 1), DrawingUnits.number(h, 1), sign(at)).trim()
        else say(R.string.ul_size, DrawingUnits.number(w * mm / 1000, 2), DrawingUnits.number(h * mm / 1000, 2), say(R.string.scale_unit_m))
    }

    private fun askRemove() {
        val at = sheet ?: return
        AlertDialog.Builder(host.screen)
            .setTitle(say(R.string.ul_remove))
            .setMessage(say(R.string.ul_remove_ask))
            .setPositiveButton(say(R.string.ul_remove)) { _, _ ->
                put(null)
                host.work({ store.remove(at.drawing, at.storey) }) { open() }
            }
            .setNegativeButton(say(R.string.s0134), null)
            .show()
    }

    // ---- a new picture

    /** The person chose the file [uri]: a photo or a scan goes under the sheet at once, of a PDF a page is asked for. */
    fun add(uri: Uri) {
        val at = sheet
        if (at == null) {
            waiting = uri
            return
        }
        host.say(say(R.string.ul_reading))
        host.work({
            UnderlayPictures.clean(host.screen) // a file whose page nobody took
            val file = UnderlayPictures.copyOf(host.screen, uri)
            if (UnderlayPictures.isPdf(file)) Paper(file, UnderlayPictures.pages(file)) else Paper(file, 0)
        }) { read ->
            read.onSuccess { paper -> if (paper.pages > 1) PagePicker(paper.file, paper.pages).show { take(at, paper, it) } else take(at, paper, 0) }
                .onFailure { refused(it) }
        }
    }

    /** What was chosen, in the cache; [pages] of a PDF, 0 for a picture. */
    private class Paper(val file: File, val pages: Int)

    private fun refused(t: Throwable) {
        val why = if (t is SecurityException) say(R.string.ul_locked) else say(R.string.ul_failed, t.message.orEmpty())
        host.say(say(R.string.ul_not_added))
        AlertDialog.Builder(host.screen).setTitle(say(R.string.ul_not_added)).setMessage(why).setPositiveButton(android.R.string.ok, null).show()
    }

    private fun take(at: Sheet, paper: Paper, page: Int) {
        val view = host.canvas.visibleArea()
        host.work({
            val b = if (paper.pages > 0) UnderlayPictures.page(paper.file, page) else UnderlayPictures.photo(paper.file)
            val source = if (paper.pages > 0) "pdf:" + ApiRouter.sha256(paper.file) else ""
            val image = store.newImage(at.drawing, "jpg") { UnderlayPictures.write(b, it) }
            val placed = Underlay.placed(at.storey, image, b.width, b.height, view, negative = UnderlayPictures.isLight(b)).copy(source = source)
            val like = store.of(at.drawing).firstNotNullOfOrNull { it.placeFor(placed) }
            store.put(at.drawing, like ?: placed)
            UnderlayPictures.clean(host.screen)
            Backdrop.Picture(b, like ?: placed)
        }) { made ->
            made.onSuccess {
                if (sheet != at) return@onSuccess
                put(it)
                host.say(say(if (it.place.scaled) R.string.ul_added_scaled else R.string.ul_added))
                open()
            }.onFailure { refused(it) }
        }
    }

    /** The pages of a PDF, one after another, to find the one with the plan. */
    private inner class PagePicker(private val file: File, private val pages: Int) {
        private var index = 0
        private val c = CadUi.dialogContext(host.screen)
        private val picture = ImageView(c).apply {
            adjustViewBounds = true
            maxHeight = (host.screen.resources.displayMetrics.heightPixels * 0.5f).toInt()
        }
        private val label = TextView(c).apply {
            textSize = 14f
            gravity = Gravity.CENTER
            CadUi.darkText(this)
        }

        fun show(then: (Int) -> Unit) {
            val row = LinearLayout(c).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER
                addView(CadUi.iconButton(c, say(R.string.ul_page_before), glyph = Glyph(R.drawable.ic_back, R.string.ul_page_before)) { go(-1) })
                addView(label, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                addView(CadUi.iconButton(c, say(R.string.ul_page_next), glyph = Glyph(R.drawable.ic_forward, R.string.ul_page_next)) { go(1) })
            }
            val box = LinearLayout(c).apply {
                orientation = LinearLayout.VERTICAL
                val pad = CadUi.dp(c, 16)
                setPadding(pad, pad / 2, pad, 0)
                addView(row)
                addView(picture, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            AlertDialog.Builder(host.screen)
                .setTitle(say(R.string.ul_page_title))
                .setView(box)
                .setPositiveButton(say(R.string.ul_page_take)) { _, _ -> then(index) }
                .setNegativeButton(say(R.string.s0134), null)
                .show()
            go(0)
        }

        private fun go(by: Int) {
            index = (index + by).coerceIn(0, pages - 1)
            val asked = index
            label.text = say(R.string.ul_page_n, index + 1, pages)
            host.work<Bitmap>({ UnderlayPictures.page(file, asked, 900) }) { page -> page.onSuccess { if (asked == index) picture.setImageBitmap(it) } }
        }
    }

    // ---- its scale and its place

    /** A line along a size that is known, then its length: the picture is to scale, and straight when the line was to be. */
    private fun scale() {
        val at = sheet ?: return
        val words = DrawWords(
            R.string.ul_scale_next,
            mapOf(
                DrawTool.Prompt.START to R.string.ul_scale_start,
                DrawTool.Prompt.END to R.string.ul_scale_end,
                DrawTool.Prompt.CONFIRM to R.string.ul_scale_check,
            ),
        )
        host.draw("LINE", words) { pts ->
            val u = picture?.place
            // the panel is there again, whatever is answered to the question over it
            open()
            if (pts == null || pts.size < 2 || u == null) return@draw
            val (a, b) = pts
            val now = hypot(b.x - a.x, b.y - a.y)
            val fields = listOfNotNull(
                FormField("length", say(R.string.ul_length, sign(at)).trimEnd(',', ' '), FormField.Kind.NUMBER, if (u.scaled) LivePanel.format(now, decimals(at)) else ""),
                FormField("level", say(R.string.ul_level), FormField.Kind.FLAG, "true").takeIf { Underlay.nearlyLevel(a, b) },
            )
            host.ask(say(R.string.ul_scale), fields, say(R.string.ed_apply)) { p ->
                val done = u.scaledBy(a, b, p.optDouble("length"), p.optBoolean("level", false))
                if (done == null) {
                    host.say(say(R.string.ed_bad_number, p.optString("length")))
                    return@ask
                }
                // the corner that was pointed at comes on the grid of the sketch: the walls drawn over it start there
                val to = if (at.sketch) HouseSketch.onGrid(a, HouseSketch.gridOf(at.units)) else a
                val placed = done.movedBy(to.x - a.x, to.y - a.y)
                place(placed)
                host.canvas.showArea(host.canvas.drawnArea()?.with(placed.bounds) ?: placed.bounds)
                host.say(sizeOf(placed, at))
                open()
            }
        }
    }

    /** A finger carries the picture over the sheet, or its shift and turn are typed; nothing is kept before "Apply". */
    private fun move() {
        val at = sheet ?: return
        val from = picture?.place ?: return
        host.closePanel()
        val shift = doubleArrayOf(0.0, 0.0, 0.0)
        fun moved() = from.movedBy(shift[0], shift[1]).turnedBy(shift[2])
        fun show(dx: Double = 0.0, dy: Double = 0.0) {
            host.live.setValue("dx", shift[0] + dx)
            host.live.setValue("dy", shift[1] + dy)
        }
        var kept = false
        fun end(u: Underlay?) {
            kept = u != null
            host.canvas.stopMove()
            host.live.hide()
            if (u != null) place(u)
            host.modeChanged()
            open() // its scale may be the next thing to do
        }
        putBack = { end(null) }
        host.live.show(
            say(R.string.ul_move), say(R.string.ul_move_hint),
            listOf(
                LivePanel.Field("dx", say(R.string.ed_dx), 0.0, decimals(at)),
                LivePanel.Field("dy", say(R.string.ed_dy), 0.0, decimals(at)),
                LivePanel.Field("deg", say(R.string.ul_turn), 0.0, 1),
            ),
            emptyList(), say(R.string.ed_apply), say(R.string.s0134), CadUi.dp(host.screen, 12), 0,
            onTyped = { key, v ->
                if (v != null) {
                    shift[when (key) { "dx" -> 0; "dy" -> 1; else -> 2 }] = v
                    place(moved(), keep = false)
                }
            },
            onApply = { end(moved()) },
            onCancel = { end(null) },
        )
        host.canvas.startBackdropMove(object : DxfCanvasView.MoveListener {
            override fun onMoveProgress(dx: Double, dy: Double) {
                host.live.stopTyping()
                show(dx, dy)
            }

            override fun onMoveBy(dx: Double, dy: Double) {
                host.live.stopTyping()
                shift[0] += dx
                shift[1] += dy
                show()
                place(moved(), keep = false)
            }

            override fun onMoveStopped() {
                putBack = null
                if (!kept) place(from, keep = false) // Cancel, Back, or another tool
            }
        })
        host.modeChanged()
    }
}
