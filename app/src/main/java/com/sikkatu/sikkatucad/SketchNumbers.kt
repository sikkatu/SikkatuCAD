// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.hypot

/**
 * The numbers of a house sketch on the screen: the area of every room under its name, the lengths of its sides, the plot.
 *
 * The name of a room is a text of the drawing and grows and shrinks with it; the numbers are letters of one size. On the
 * whole house the name is too small to read and a number of its own size covered it, so there both are written as one
 * mark. Nothing is written over anything else, and a room that has no place for its number goes without.
 */
class SketchNumbers(
    private val rooms: List<Room>,
    private val plot: Plot?,
    /** The room that is picked: all its sides are written, of the others only as many as say its size. */
    private val picked: String? = null,
) : SheetMarks {

    /** [label]: where its name is in the drawing, null for a room without one; then the number stands at [at]. */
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
        val names = rooms.associate { r -> r.handle to r.label?.let { boxOf(it, r.name, screen) } }
        // the name of a room that can be read is not written over by the number of another one
        val readable = names.mapValues { (_, b) -> b != null && b.height * screen.pxPerUnit >= READABLE * screen.dp }
        for (r in rooms) {
            val b = names[r.handle]?.takeIf { readable.getValue(r.handle) } ?: continue
            val (x0, y1) = screen.at(Point2(b.minX, b.minY))
            val (x1, y0) = screen.at(Point2(b.maxX, b.maxY))
            taken += MarkBox(x0, y0, x1, y1)
        }
        val said = rooms.filter { r -> areaOf(r, names[r.handle], readable.getValue(r.handle), screen).any { put(it, outlines.getValue(r.handle)) } }
        // a room with no place for its area is too small to say anything
        for (r in rooms.filter { it in said || it.handle == picked }) {
            val outline = outlines.getValue(r.handle)
            for (i in sidesOf(outline, all = r.handle == picked)) sideOf(r, outline, i, screen)?.let { put(it, outline) }
        }
        plot?.let { p -> plotOf(p, screen).any { put(it, null) } }
        return marks
    }

    private fun boxOf(l: Label, name: String, screen: SheetScreen): RectBounds =
        if (!l.loose) l.box else l.box.copy(maxX = l.box.minX + screen.rowWidth(name, l.box.height, null) / screen.pxPerUnit)

    /** Where the number of a room may go and how, the best first: the name [b] is under it, or a part of it when it is not [readable]. */
    private fun areaOf(r: Room, b: RectBounds?, readable: Boolean, screen: SheetScreen): List<SheetMark> {
        val sizes = listOf(13f, 11f, 9.5f).map { it * screen.dp }
        if (b != null && readable) {
            val (x, y) = screen.at(Point2((b.minX + b.maxX) / 2, b.minY))
            return sizes.map { SheetMark(x, y + 3f * screen.dp + it * MarkBox.ROW / 2, r.area, it, SheetMark.Tone.AREA) }
        }
        val (x, y) = screen.at(if (b != null) Point2((b.minX + b.maxX) / 2, (b.minY + b.maxY) / 2) else r.at)
        val words = listOf("${r.name}\n${r.area}", "${r.name.replace(' ', '\n')}\n${r.area}").filter { r.name.isNotEmpty() }.distinct()
        return (words + r.area).flatMap { text -> sizes.map { SheetMark(x, y, text, it, SheetMark.Tone.AREA, instead = r.label?.handle) } }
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
        // read from left to right, a steep one from the bottom up
        var a = Math.toDegrees(atan2(by - ay, bx - ax).toDouble()).toFloat()
        if (a > 89f) a -= 180f else if (a < -91f) a += 180f
        val off = size * MarkBox.ROW / 2 + 3f * screen.dp
        val (nx, ny) = Pair(-(by - ay) / l * off, (bx - ax) / l * off)
        val (mx, my) = Pair((ax + bx) / 2, (ay + by) / 2)
        val inward = if (inScreen(outline, Pair(mx + nx, my + ny))) 1 else -1
        return SheetMark(mx + nx * inward, my + ny * inward, text, size, SheetMark.Tone.SIDE, a)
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
        /** The name of a room can be read when its capitals are this high, dp. */
        const val READABLE = 9f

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
