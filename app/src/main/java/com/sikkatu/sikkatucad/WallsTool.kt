// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * Finds the walls of a plan that somebody else drew, or that came from a PDF. What is found lies over the sheet: a touch
 * leaves a room, a door or a window out and takes it back. A touch on a line outside of the rooms takes the walls from the
 * layer of that line. [make] gets what the person has kept, to make a house sketch of it; the plan stays as it is.
 */
class WallsTool(tools: SheetTools, private val names: () -> List<String>, private val make: (FoundWalls, Set<String>) -> Unit) : SheetTool(tools) {
    private var found: FoundWalls? = null

    /** The layers that the person says the walls are on; null: the core takes the likeliest one. */
    private var layers: List<String>? = null
    private val left = HashSet<String>()

    /** A touch means what lies under it, the finger looks for no place. */
    override val seeks: Boolean get() = false

    override fun open() {
        card()
        look()
    }

    override fun changed() = look()

    private fun card() = show(word(R.string.tool_walls), word(R.string.tool_walls_hint), steps = steps(), applyLabel = R.string.tool_walls_make, apply = {
        found?.takeIf { it.edits(left) { "" }.length() > 0 }?.let { make(it, left.toSet()) }
    })

    private fun steps(): List<LivePanel.Step> {
        val f = found
        val label = f?.layers?.joinToString()?.ifEmpty { null }?.let { word(R.string.tool_walls_layers_n, it) } ?: word(R.string.tool_walls_layers)
        val ids = f?.let { x -> x.rooms.map { it.id } + x.openings.map { it.id } }.orEmpty()
        return listOfNotNull(
            LivePanel.Step(label, R.string.tool_walls_layers) { askLayers() },
            step(if (left.isEmpty()) R.string.tool_walls_none else R.string.tool_walls_all) {
                if (left.isEmpty()) left += ids else left.clear()
                told()
            }.takeIf { ids.isNotEmpty() },
        )
    }

    private fun look() {
        tools.newTouch()
        card.setInfo(word(R.string.tool_walls_busy))
        val (asked, away) = layers to host.canvas.layersAway
        tools.ask(true, { FoundWalls.of(it.findWalls(asked, away).getOrThrow()) }) { r ->
            left.clear()
            found = r.getOrNull()
            r.onSuccess { told() }.onFailure {
                card.setSteps(steps())
                card.setInfo(DrawingEditor.message(it))
            }
            host.canvas.invalidate()
        }
    }

    /** What is kept, in numbers. */
    private fun told() {
        val f = found ?: return
        val rooms = f.rooms.filter { it.id !in left }
        val (doors, windows) = f.openings.filter { it.id !in left }.partition { it.door }
        card.setInfo(word(R.string.tool_walls_found, f.walls.size, rooms.size, AppLanguage.formatNumber(rooms.sumOf { it.area }, 1), doors.size, windows.size))
        card.setSteps(steps())
        host.canvas.invalidate()
    }

    /** The layers of the drawing that are shown, the likely ones first. */
    private fun askLayers() {
        val now = found?.layers ?: layers.orEmpty()
        val away = host.canvas.layersAway
        val all = (now + found?.otherLayers.orEmpty() + names().filter { it !in away }.sorted()).distinct()
        CadUi.chooseMany(host.screen, word(R.string.tool_walls_layers), all, now.map { all.indexOf(it) }.toSet()) { ticked -> take(ticked.map { all[it] }) }
    }

    private fun take(names: List<String>) {
        layers = names.ifEmpty { null }
        look()
    }

    // ---- the finger

    private var from: Point2? = null

    override fun down(at: Aim) {
        from = at.point
    }

    override fun move(at: Aim) = Unit

    override fun up(at: Aim) {
        val p = from ?: return
        from = null
        val f = found
        val id = f?.at(p, at.reach)
        if (id != null) {
            if (!left.remove(id)) left += id
            told()
            return
        }
        val away = host.canvas.layersAway
        tools.newTouch()
        tools.ask(false, { ed -> ed.pickAt(p.x, p.y, at.reach, away).getOrThrow().optJSONArray("hits")?.optJSONObject(0)?.optString("layer") }) { r ->
            r.getOrNull()?.takeIf { it.isNotEmpty() && it !in found?.layers.orEmpty() }?.let { take(listOf(it)) }
        }
    }

    override fun drop() {
        from = null
    }

    override fun draw(pen: SheetPen) {
        val f = found ?: return
        for ((a, b) in f.walls) pen.way(listOf(a, b), SheetPen.Tone.INSIDE)
        for (r in f.rooms) {
            val kept = r.id !in left
            val ring = PickShape.Poly(DoubleArray(r.outline.size * 2) { i -> r.outline[i / 2].let { if (i % 2 == 0) it.x else it.y } }, true)
            pen.shapes(listOf(ring), if (kept) SheetPen.Tone.INSIDE else SheetPen.Tone.WAY)
            val wide = r.outline.maxOf { it.x } - r.outline.minOf { it.x }
            if (kept) pen.name(word(R.string.sk_area, AppLanguage.formatNumber(r.area, 1)), r.labelAt, SheetPen.Tone.INSIDE, under = r.name.isNotEmpty(), wide = wide)
        }
        for (o in f.openings) {
            val tone = when {
                o.id in left -> SheetPen.Tone.GONE
                !o.sure -> SheetPen.Tone.TOUCH
                o.door -> SheetPen.Tone.COME
                else -> SheetPen.Tone.HELD
            }
            pen.way(listOf(o.a, o.b), tone)
            if (o.id !in left) pen.dot(o.at, tone)
        }
    }
}
