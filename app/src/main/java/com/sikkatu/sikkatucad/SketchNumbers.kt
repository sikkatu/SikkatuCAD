// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.hypot

/**
 * The numbers of a house sketch on the screen: the area of every room under its name, the lengths of its sides, the plot.
 *
 * The name of a room is a text of the drawing: it grows and shrinks with it, and nobody looked whether it fits, so a long
 * one ran over the walls into the next room. Here the name and the area are one mark of letters that can be read at any
 * zoom, in rows when the room is narrow, and always inside the room. Nothing is written over anything else, and a room
 * that has no place for its words goes without.
 */
class SketchNumbers(
    private val rooms: List<Room>,
    private val plot: Plot?,
    /** The room that is picked: all its sides are written, of the others only as many as say its size. */
    private val picked: String? = null,
) : SheetMarks {

    /** [label]: where its name is in the drawing, null for a room without one; [at]: a place well inside of it. */
    data class Room(val handle: String, val name: String, val area: String, val pts: List<Point2>, val at: Point2, val label: Label?, val sides: List<String>)

    /** A name in the drawing: the box its rows take, or the left end of it when the core did not say how wide they are ([loose]). */
    data class Label(val handle: String, val box: RectBounds, val loose: Boolean = false)

    data class Plot(val text: String, val pts: List<Point2>)

    override fun on(screen: SheetScreen): List<SheetMark> {
        val marks = ArrayList<SheetMark>()
        val taken = ArrayList<MarkBox>()
        fun put(m: SheetMark, inside: List<Pair<Float, Float>>?): Boolean {
            val box = MarkBox.of(m, screen)
            if (inside != null && !box.corners.all { inScreen(inside, it) }) return false
            if (taken.any { it.meets(box) }) return false
            marks += m
            taken += box
            return true
        }
        val outlines = rooms.associate { r -> r.handle to r.pts.map(screen.at) }
        val said = rooms.filter { r -> wordsOf(r, screen).any { put(it, outlines.getValue(r.handle)) } }
        // a room with no place for its words keeps its name in the drawing only when that stays inside of it
        for (r in rooms - said.toSet()) {
            val name = r.label?.let { boxOf(it, r.name, screen) } ?: continue
            if (!corners(name).all { contains(r.pts, it) }) marks += SheetMark(0f, 0f, "", 0f, SheetMark.Tone.AREA, instead = r.label.handle)
        }
        // and it is too small to say anything else
        if (!screen.sized) for (r in rooms.filter { it in said || it.handle == picked }) {
            val outline = outlines.getValue(r.handle)
            for (i in sidesOf(outline, all = r.handle == picked)) sideOf(r, outline, i, screen)?.let { put(it, outline) }
        }
        plot?.let { p -> plotOf(p, screen).any { put(it, null) } }
        return marks
    }

    private fun boxOf(l: Label, name: String, screen: SheetScreen): RectBounds =
        if (!l.loose) l.box else l.box.copy(maxX = l.box.minX + screen.rowWidth(name, l.box.height, null) / screen.pxPerUnit)

    private fun corners(b: RectBounds) = listOf(Point2(b.minX, b.minY), Point2(b.maxX, b.minY), Point2(b.maxX, b.maxY), Point2(b.minX, b.maxY))

    /**
     * How the name and the area of a room may be written and where, the best first: large letters, the name in one row,
     * where the name is in the drawing. The area alone when there is no place for both.
     */
    private fun wordsOf(r: Room, screen: SheetScreen): List<SheetMark> {
        val name = r.label?.let { boxOf(it, r.name, screen) }
        val places = listOfNotNull(name?.let { Point2((it.minX + it.maxX) / 2, (it.minY + it.maxY) / 2) }, r.at).map(screen.at).distinct()
        val both = listOf("${r.name}\n${r.area}", "${r.name.replace(' ', '\n')}\n${r.area}").filter { r.name.isNotEmpty() }.distinct()
        fun marks(texts: List<String>) = LETTERS.flatMap { dp -> texts.flatMap { t -> places.map { (x, y) -> SheetMark(x, y, t, dp * screen.dp, SheetMark.Tone.AREA, instead = r.label?.handle) } } }
        return marks(both) + marks(listOf(r.area))
    }

    /** The sides to write: a room of four sides says its size with two, the lowest and the leftmost one. */
    private fun sidesOf(outline: List<Pair<Float, Float>>, all: Boolean): List<Int> {
        val n = outline.size
        if (all || n != 4) return (0 until n).toList()
        fun middle(i: Int) = outline[(i + 1) % n].let { b -> Pair(outline[i].first + b.first, outline[i].second + b.second) }
        val flat = (0 until n).filter { i -> outline[(i + 1) % n].let { b -> abs(b.first - outline[i].first) >= abs(b.second - outline[i].second) } }
        val steep = (0 until n) - flat.toSet()
        return listOfNotNull(flat.maxByOrNull { middle(it).second }, steep.minByOrNull { middle(it).first })
    }

    /** The length of a side along it, inside the room; null when the side is shorter than its number. */
    private fun sideOf(r: Room, outline: List<Pair<Float, Float>>, i: Int, screen: SheetScreen): SheetMark? {
        val (ax, ay) = outline[i]
        val (bx, by) = outline[(i + 1) % outline.size]
        val l = hypot(bx - ax, by - ay)
        val size = SIDE * screen.dp
        val text = r.sides.getOrNull(i) ?: return null
        if (l < screen.measure(text, size) + 16f * screen.dp) return null
        val off = size * MarkBox.ROW / 2 + 3f * screen.dp
        val (nx, ny) = Pair(-(by - ay) / l * off, (bx - ax) / l * off)
        val (mx, my) = Pair((ax + bx) / 2, (ay + by) / 2)
        val inward = if (inScreen(outline, Pair(mx + nx, my + ny))) 1 else -1
        return SheetMark(mx + nx * inward, my + ny * inward, text, size, SheetMark.Tone.SIDE, SheetMark.angle(bx - ax, by - ay))
    }

    /** The plot over its upper left corner, or at the lower one when that place is not seen. */
    private fun plotOf(p: Plot, screen: SheetScreen): List<SheetMark> {
        val pts = p.pts.map(screen.at)
        if (pts.isEmpty()) return emptyList()
        val size = 12f * screen.dp
        val w = screen.measure(p.text, size) + 8f * screen.dp
        val h = size * MarkBox.ROW
        val left = pts.minOf { it.first }
        val top = pts.minOf { it.second }
        val bottom = pts.maxOf { it.second }
        val over = SheetMark(left + w / 2, top - h / 2 - 3f * screen.dp, p.text, size, SheetMark.Tone.AREA)
        val under = over.copy(y = bottom + h / 2 + 3f * screen.dp)
        val within = over.copy(x = over.x + 4f * screen.dp, y = bottom - h / 2 - 4f * screen.dp)
        return listOf(over, under, within).filter { MarkBox.of(it, screen).let { b -> b.top >= SheetScreen.BUTTONS * screen.dp && b.bottom <= screen.height && b.left >= 0f && b.right <= screen.width } }
    }

    companion object {
        /** The letters of a name and an area, dp. */
        private val LETTERS = listOf(15f, 13f, 11f, 9.5f)

        /** The letters of a side, dp. */
        private const val SIDE = 10f

        private fun inScreen(outline: List<Pair<Float, Float>>, p: Pair<Float, Float>): Boolean =
            contains(outline.map { it.point() }, p.point())

        private fun Pair<Float, Float>.point() = Point2(first.toDouble(), second.toDouble())

        fun contains(outline: List<Point2>, p: Point2): Boolean {
            var odd = false
            var j = outline.lastIndex
            for (i in outline.indices) {
                val a = outline[i]
                val b = outline[j]
                if ((a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x) odd = !odd
                j = i
            }
            return odd
        }
    }
}
