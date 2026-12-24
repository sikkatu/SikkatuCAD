// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog

/**
 * Lays the paper over the drawing. The frame is the page as it will be printed at the scale that the card says; a finger
 * moves it, and what does not fit goes over as many pages as it takes. [make] gets the request when it is as the person
 * wants it.
 */
class PlotTool(tools: SheetTools, private var ask: PlotAsk, private val about: PlotAbout, private val hasNotes: Boolean, private val make: (PlotAsk) -> Unit) :
    SheetTool(tools) {

    private var plan: PlotPlan? = null
    private var from: Point2? = null

    /** The paper is where a finger has put it. */
    private var moved = false

    /** The scale in the box is the one that shows everything, and not one that was typed. */
    private var typed = false

    /** The finger moves the paper, it looks for no place. */
    override val seeks: Boolean get() = false

    override fun open() {
        if (about.unitUnknown && ask.unit == null) ask = ask.copy(unit = 1.0)
        tools.newTouch() // the pages are asked for without a finger
        card()
        look()
    }

    override fun changed() = look()

    private fun card() = show(
        word(R.string.pl_title), word(R.string.pl_hint),
        listOf(LivePanel.Field(SCALE, word(R.string.pl_scale), ask.scale ?: plan?.scale ?: 1.0, if ((ask.scale ?: 1.0) % 1.0 == 0.0) 0 else 2)),
        steps(), R.string.pl_make,
        onTyped = { _, v ->
            if (v != null && v > 0.0) {
                typed = true
                moved = false
                ask = ask.copy(scale = v)
                look()
            }
        },
        apply = {
            ask.keep(host.screen)
            tools.close()
            make(ask)
        },
    )

    private fun steps(): List<LivePanel.Step> = listOfNotNull(
        choice(R.string.pl_paper, ask.paper ?: about.papers.first()) { askPaper() },
        choice(R.string.pl_turn, word(if (plan?.wide == true) R.string.pl_wide else R.string.pl_upright)) { change(ask.copy(wide = plan?.wide != true)) },
        choice(R.string.pl_all, word(R.string.pl_all)) { change(ask.copy(scale = null, center = null), fit = true) },
        LivePanel.Step(pages(), R.string.pl_tiles, if (ask.tiles) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { change(ask.copy(tiles = !ask.tiles)) },
        choice(R.string.pl_colors, word(colorWord(ask.colors))) { change(ask.copy(colors = PlotAsk.Colors.entries.let { it[(it.indexOf(ask.colors) + 1) % it.size] })) },
        choice(R.string.pl_notes, word(notesWord(ask.notes))) { change(ask.copy(notes = PlotAsk.Notes.entries.let { it[(it.indexOf(ask.notes) + 1) % it.size] })) }.takeIf { hasNotes },
        UNITS.firstOrNull { it.second == ask.unit }?.let { u -> choice(R.string.pl_unit, word(R.string.pl_unit_is, word(u.first))) { askUnit() } },
    )

    private fun choice(@StringRes what: Int, value: String, act: () -> Unit) = LivePanel.Step(value, what, onClick = act)

    /** "Pages: 6", or that there is one. */
    private fun pages(): String = if (ask.tiles) word(R.string.pl_pages_n, plan?.pages?.size ?: 1) else word(R.string.pl_tiles)

    private fun change(to: PlotAsk, fit: Boolean = false) {
        moved = false
        if (fit) typed = false
        ask = to
        host.live.stopTyping()
        look()
    }

    private fun look() {
        val asked = ask
        tools.ask(true, { PlotPlan.of(it.plot(asked.json()).getOrThrow()) }) { r ->
            r.onSuccess {
                plan = it
                if (from == null) seeAll(it)
                if (asked.scale == null || !typed) card.setValue(SCALE, it.scale)
                card.setInfo("")
                card.setSteps(steps())
            }.onFailure {
                plan = null
                card.setInfo(DrawingEditor.message(it))
            }
            host.canvas.invalidate()
        }
    }

    /** The sheet goes back until all of the paper is seen above the card. A paper that a finger has moved stays where it is. */
    private fun seeAll(p: PlotPlan) {
        if (p.pages.isEmpty() || moved) return
        val all = p.pages.map { it.area }.reduce { a, b -> RectBounds(minOf(a.minX, b.minX), minOf(a.minY, b.minY), maxOf(a.maxX, b.maxX), maxOf(a.maxY, b.maxY)) }
        val seen = host.canvas.visibleArea()
        val low = seen.minY + seen.height * CARD
        if (all.minX >= seen.minX && all.maxX <= seen.maxX && all.minY >= low && all.maxY <= seen.maxY) return
        host.canvas.showArea(all.copy(minY = all.minY - all.height * CARD / (1 - CARD)))
    }

    private fun askPaper() = pick(R.string.pl_paper, about.papers, ask.paper ?: about.papers.first()) { change(ask.copy(paper = it)) }

    private fun askUnit() = pick(R.string.pl_unit, UNITS.map { word(it.first) }, null) { name -> change(ask.copy(unit = UNITS.first { word(it.first) == name }.second)) }

    private fun pick(@StringRes title: Int, items: List<String>, now: String?, then: (String) -> Unit) {
        AlertDialog.Builder(host.screen)
            .setTitle(title)
            .setSingleChoiceItems(CadUi.dialogChoices(host.screen, items), items.indexOf(now)) { d, i ->
                d.dismiss()
                then(items[i])
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    // ---- the finger

    override fun down(at: Aim) {
        from = at.point
    }

    override fun move(at: Aim) {
        val f = from ?: return
        plan = plan?.moved(at.point.x - f.x, at.point.y - f.y)
        from = at.point
        host.canvas.invalidate()
    }

    override fun up(at: Aim) {
        if (from == null) return
        move(at)
        from = null
        moved = true
        val p = plan ?: return
        ask = ask.copy(center = p.center, scale = ask.scale ?: p.scale)
        look()
    }

    /** Two fingers move the sheet: the paper stays where the one had brought it. */
    override fun drop() {
        from = null
    }

    override fun draw(pen: SheetPen) {
        for (p in plan?.pages.orEmpty()) {
            pen.frame(Point2(p.area.minX, p.area.minY), Point2(p.area.maxX, p.area.maxY), SheetPen.Tone.INSIDE)
            p.tile?.let { pen.name(it, Point2(p.area.minX + p.area.width / 2, p.area.minY + p.area.height / 2), SheetPen.Tone.INSIDE) }
        }
    }

    companion object {
        private const val SCALE = "scale"

        /** As much of the screen as the card takes at the bottom. */
        private const val CARD = 0.36
        val UNITS = listOf(R.string.sk_unit_mm to 1.0, R.string.sk_unit_cm to 10.0, R.string.sk_unit_m to 1000.0, R.string.sk_unit_in to 25.4, R.string.sk_unit_ft to 304.8)

        @StringRes
        fun colorWord(c: PlotAsk.Colors): Int = when (c) {
            PlotAsk.Colors.OWN -> R.string.pl_colors_own
            PlotAsk.Colors.BLACK -> R.string.pl_colors_black
            PlotAsk.Colors.GREY -> R.string.pl_colors_grey
        }

        @StringRes
        fun notesWord(n: PlotAsk.Notes): Int = when (n) {
            PlotAsk.Notes.NONE -> R.string.pl_notes_none
            PlotAsk.Notes.OPEN -> R.string.pl_notes_open
            PlotAsk.Notes.ALL -> R.string.pl_notes_all
        }
    }
}
