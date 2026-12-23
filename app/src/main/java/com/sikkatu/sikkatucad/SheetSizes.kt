// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/** A stroke on the screen, pixels. */
internal data class Stroke(val x0: Float, val y0: Float, val x1: Float, val y1: Float) {
    val length: Float get() = hypot(x1 - x0, y1 - y0)

    fun at(t: Float): Pair<Float, Float> = Pair(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)

    /** The part of the stroke that is inside of [b], as the shares of its length; null when it does not come in. */
    fun within(b: MarkBox): Pair<Float, Float>? {
        var from = 0f
        var to = 1f
        fun cut(d: Float, room: Float): Boolean {
            if (d == 0f) return room >= 0f
            val t = room / d
            if (d < 0f) from = max(from, t) else to = min(to, t)
            return from <= to
        }
        val dx = x1 - x0
        val dy = y1 - y0
        val inside = cut(-dx, x0 - b.left) && cut(dx, b.right - x0) && cut(-dy, y0 - b.top) && cut(dy, b.bottom - y0)
        return if (inside) from to to else null
    }

    fun crosses(b: MarkBox): Boolean = within(b) != null
}

/** One size on the screen: [line] with its [feet] down to what it measures, the [ticks] at its ends and its number. */
internal class SheetSize(val line: Stroke, val feet: List<Stroke>, val ticks: List<Stroke>, val mark: SheetMark)

/**
 * The sizes written along the lines of a drawing. A size stands beside what it measures, short ones nearer to it and long
 * ones farther out, the way a draughtsman puts them; its number lies along its line. No number is written over another
 * one, over a name or over the line of another size: a size with no place for itself is left out, and a closer look has
 * the place. Two lines that are one on the screen (the two faces of a wall) are measured once, and so are equal ones side
 * by side: the opposite sides of a rectangle, the steps of a stair.
 */
internal class SheetSizes(
    private val sides: List<Side>,
    private val rounds: List<Round> = emptyList(),
    /** What is measured before everything else: the drawing as a whole. */
    private val whole: List<Side> = emptyList(),
    /** How a length and a round are written. */
    private val number: (Double) -> String,
    private val words: (Round) -> String = { number(it.radius) },
) {
    /** A straight piece of the drawing; [left]: seen from [a] to [b], its size goes to the left first. [text]: instead of its length. */
    class Side(val a: Point2, val b: Point2, val left: Boolean, val text: String? = null) {
        val length: Double get() = hypot(b.x - a.x, b.y - a.y)

        /** The opposite side of the same rectangle: the size of one says both. */
        var twin: Side? = null

        /** Its length as it is written, worked out when it is seen for the first time. */
        var said: String? = null
    }

    /** An arc from the angle [from] over [sweep], degrees; 360 is a circle. */
    class Round(val centre: Point2, val radius: Double, val from: Double, val sweep: Double)

    /** The sizes of what the [screen] shows; nothing is written over [taken]. */
    fun on(screen: SheetScreen, taken: List<MarkBox>): List<SheetSize> = Layout(screen, taken).run {
        whole.forEach { side(it, FAR) }
        seen(sides).forEach { if (sizes.size < MOST) side(it, ROWS) }
        for (r in rounds) if (sizes.size < MOST && r.radius * screen.pxPerUnit >= ROUND * screen.dp) round(r)
        sizes
    }

    private inner class Layout(private val screen: SheetScreen, taken: List<MarkBox>) {
        val sizes = ArrayList<SheetSize>()
        private val dp = screen.dp
        private val letters = LETTERS * dp
        private val sheet = MarkBox(0f, SheetScreen.BUTTONS * dp, screen.width.toFloat(), screen.height.toFloat())
        private val boxes = ArrayList(taken)
        private val feet = ArrayList<Stroke>()
        private val measured = ArrayList<Pair<Stroke, String>>()
        private val done = HashSet<Side>()

        /** The sides long enough for a number that the screen shows a part of, the short ones first. */
        fun seen(all: List<Side>): List<Side> {
            val least = SHORT * dp / screen.pxPerUnit
            val (x0, y0) = screen.at(Point2(0.0, 0.0))
            val k = screen.pxPerUnit
            val near = ROOM * dp
            // where the screen is in the drawing: most of a big one is not on it
            val left = (-near - x0) / k
            val right = (screen.width + near - x0) / k
            val bottom = (y0 - screen.height - near) / k
            val top = (y0 + near) / k
            val shown = all.filter { s ->
                max(s.a.x, s.b.x) >= left && min(s.a.x, s.b.x) <= right && max(s.a.y, s.b.y) >= bottom && min(s.a.y, s.b.y) <= top && s.length >= least
            }
            return shown.sortedBy { it.length }.takeLast(LOOKED_AT)
        }

        private fun stroke(s: Side): Stroke {
            val (ax, ay) = screen.at(s.a)
            val (bx, by) = screen.at(s.b)
            return Stroke(ax, ay, bx, by)
        }

        /** Puts the size of [s] at the first of the [rows] that has a place for it on its own side, then on the other one. */
        fun side(s: Side, rows: List<Int>) {
            val own = stroke(s)
            val (ax, ay, bx, by) = own
            val l = own.length
            if (l < SHORT * dp || s in done) return
            val length = s.said ?: number(s.length).also { s.said = it }
            // an equal line beside it, or beside its twin, has said it for both
            if (listOfNotNull(own, s.twin?.let(::stroke)).any { o -> measured.any { (m, words) -> words == length && (same(m, o) || beside(m, o)) } }) {
                done += listOfNotNull(s, s.twin)
                return
            }
            // two lines that are one to the eye have no place for two numbers
            if (measured.any { (m, _) -> same(m, own) }) return
            val text = s.text ?: length
            val (ux, uy) = Pair((bx - ax) / l, (by - ay) / l)
            val out = if (s.left) 1f else -1f
            for ((way, row) in rows.map { out to it } + ROWS.map { -out to it }) {
                // the screen has its y down: the left of (ux, uy) is (uy, -ux)
                val (nx, ny) = Pair(uy * way, -ux * way)
                val off = (FIRST + row * ROW) * dp
                val line = Stroke(ax + nx * off, ay + ny * off, bx + nx * off, by + ny * off)
                val mark = place(line, text) ?: continue
                val over = OVER * dp
                val legs = listOf(Stroke(ax, ay, line.x0 + nx * over, line.y0 + ny * over), Stroke(bx, by, line.x1 + nx * over, line.y1 + ny * over))
                if (legs.any { f -> boxes.any { f.crosses(it) } }) continue
                val (tx, ty) = Pair((ux + nx) * over * SLASH, (uy + ny) * over * SLASH)
                val ticks = listOf(Pair(line.x0, line.y0), Pair(line.x1, line.y1)).map { (x, y) -> Stroke(x - tx, y - ty, x + tx, y + ty) }
                put(SheetSize(line, legs, ticks, mark), own to length)
                done += listOfNotNull(s, s.twin)
                return
            }
        }

        /** The number [text] on [line], as near to the middle of what is seen of it as there is a place. */
        private fun place(line: Stroke, text: String): SheetMark? {
            if (boxes.any { line.crosses(it) } || sizes.any { along(it.line, line) }) return null
            val (from, to) = line.within(sheet) ?: return null
            val wide = screen.measure(text, letters) + 8f * dp
            val half = (wide / 2 + END * dp) / line.length
            if (to - from < half * 2) return null
            val angle = SheetMark.angle(line.x1 - line.x0, line.y1 - line.y0)
            return SPOTS.map { from + (to - from) * it }.filter { it - half >= from && it + half <= to }.firstNotNullOfOrNull { t ->
                val (x, y) = line.at(t)
                SheetMark(x, y, text, letters, SheetMark.Tone.SIZE, angle).takeIf { free(it) }
            }
        }

        /** An arc or a circle: its radius to the edge and the words outside of it. */
        fun round(r: Round) {
            val (cx, cy) = screen.at(r.centre)
            val px = (r.radius * screen.pxPerUnit).toFloat()
            if (cx + px < 0f || cy + px < 0f || cx - px > screen.width || cy - px > screen.height) return
            val text = words(r)
            val wide = screen.measure(text, letters) + 8f * dp
            val high = letters * MarkBox.ROW
            val spots = if (r.sweep >= 359.9) listOf(45.0, 135.0, 225.0, 315.0) else listOf(0.5, 0.25, 0.75).map { r.from + r.sweep * it }
            for (deg in spots) {
                val (ux, uy) = Pair(cos(deg * PI / 180).toFloat(), -sin(deg * PI / 180).toFloat())
                val line = Stroke(cx, cy, cx + ux * (px + FIRST * dp), cy + uy * (px + FIRST * dp))
                val out = abs(ux) * wide / 2 + abs(uy) * high / 2
                val mark = SheetMark(line.x1 + ux * out, line.y1 + uy * out, text, letters, SheetMark.Tone.SIZE)
                if (boxes.any { line.crosses(it) } || !free(mark)) continue
                put(SheetSize(line, emptyList(), emptyList(), mark), null)
                return
            }
        }

        private fun free(m: SheetMark): Boolean {
            val b = MarkBox.of(m, screen)
            return b.left >= sheet.left && b.right <= sheet.right && b.top >= sheet.top && b.bottom <= sheet.bottom &&
                boxes.none { it.meets(b) } && sizes.none { it.line.crosses(b) } && feet.none { it.crosses(b) }
        }

        private fun put(s: SheetSize, own: Pair<Stroke, String>?) {
            sizes += s
            boxes += MarkBox.of(s.mark, screen)
            feet += s.feet
            own?.let { measured += it }
        }

        /** The two strokes are one to the eye: their ends are at the same places. */
        private fun same(a: Stroke, b: Stroke): Boolean {
            val near = SAME * dp
            fun at(x0: Float, y0: Float, x1: Float, y1: Float) = hypot(x1 - x0, y1 - y0) <= near
            return at(a.x0, a.y0, b.x0, b.y0) && at(a.x1, a.y1, b.x1, b.y1) || at(a.x0, a.y0, b.x1, b.y1) && at(a.x1, a.y1, b.x0, b.y0)
        }

        /** The two strokes stand close to each other like the steps of a stair: from end to end straight across. */
        private fun beside(a: Stroke, b: Stroke): Boolean {
            val l = a.length
            val (ux, uy) = Pair((a.x1 - a.x0) / l, (a.y1 - a.y0) / l)
            fun across(x0: Float, y0: Float, x1: Float, y1: Float) =
                abs((x1 - x0) * ux + (y1 - y0) * uy) <= SAME / 2 * dp && abs((x1 - x0) * uy - (y1 - y0) * ux) <= BESIDE * dp
            return across(a.x0, a.y0, b.x0, b.y0) && across(a.x1, a.y1, b.x1, b.y1) || across(a.x0, a.y0, b.x1, b.y1) && across(a.x1, a.y1, b.x0, b.y0)
        }

        /** The two lines run along each other, so close that their numbers would not have a row each. */
        private fun along(a: Stroke, b: Stroke): Boolean {
            val la = a.length
            val lb = b.length
            if (la < 1f || lb < 1f) return false
            val (ux, uy) = Pair((a.x1 - a.x0) / la, (a.y1 - a.y0) / la)
            if (abs(ux * (b.y1 - b.y0) - uy * (b.x1 - b.x0)) / lb > PARALLEL) return false
            fun on(x: Float, y: Float) = (x - a.x0) * ux + (y - a.y0) * uy
            fun off(x: Float, y: Float) = abs((x - a.x0) * uy - (y - a.y0) * ux)
            val s = on(b.x0, b.y0)
            val t = on(b.x1, b.y1)
            return min(la, max(s, t)) - max(0f, min(s, t)) > END * dp && min(off(b.x0, b.y0), off(b.x1, b.y1)) < (ROW - 1) * dp
        }
    }

    companion object {
        /** The letters of a size, dp. */
        const val LETTERS = 10.5f

        /** From the measured line to the first row, and from row to row, dp. */
        private const val FIRST = 13f
        private const val ROW = 16f

        /** The rows a size tries: the drawing as a whole leaves the near ones to its parts. */
        private val ROWS = listOf(0, 1, 2, 3)
        private val FAR = ROWS.reversed()

        /** Along its line a number is tried in the middle, then beside it. */
        private val SPOTS = listOf(0.5f, 0.35f, 0.65f, 0.2f, 0.8f)

        /** Between a number and the end of its line; how far a foot goes over the line; dp. */
        private const val END = 4f
        private const val OVER = 4f
        private const val SLASH = 0.7f

        /** A side shorter than this has no place for any number, a round smaller than this is a dot; dp. */
        private const val SHORT = 26f
        private const val ROUND = 12f

        /** Ends as near as this are at one place, equal lines as near as [BESIDE] stand side by side, dp; [PARALLEL] is a sine. */
        private const val SAME = 11f
        private const val BESIDE = 48f
        private const val PARALLEL = 0.09f

        /** So far off the screen the number of a line can still be on it, dp. */
        private const val ROOM = 80f

        /** The most sizes written at once, and the most sides that a place is looked for. */
        private const val MOST = 120
        private const val LOOKED_AT = 300

        /** So many outlines are asked whether they stand at each other. */
        private const val NEIGHBOURS = 1000

        /** The sides of a rectangle are equal when they differ by less than this part of them. */
        private const val EQUAL = 0.0005

        /**
         * The sides of a drawing. Of a closed outline a size goes outside, or inside where another outline begins there
         * (the next room); of an open line it goes away from the middle of the drawing.
         */
        fun sidesOf(entities: List<DxfEntity>, middle: Point2): List<Side> {
            val all = ArrayList<Side>()
            fun open(a: Point2, b: Point2) {
                val (mx, my) = Pair((a.x + b.x) / 2 - middle.x, (a.y + b.y) / 2 - middle.y)
                all += Side(a, b, left = -(b.y - a.y) * mx + (b.x - a.x) * my >= 0)
            }
            val rings = entities.filterIsInstance<DxfPolyline>().filter { it.closed && it.points.size > 2 }.map { Ring(it.points) }.filter { it.pts.size > 2 }
            val near = rings.takeIf { it.size <= NEIGHBOURS }.orEmpty()
            for (e in entities) when (e) {
                is DxfLine -> open(e.start, e.end)
                is DxfPolyline -> if (!e.closed || e.points.size <= 2) for (i in 0 until e.points.lastIndex) open(e.points[i], e.points[i + 1])
                else -> Unit
            }
            for (r in rings) {
                val own = r.pts.indices.map { i ->
                    val (a, b) = Pair(r.pts[i], r.pts[(i + 1) % r.pts.size])
                    Side(a, b, left = r.outsideIsLeft != near.any { it !== r && r.meets(it, a, b) })
                }
                if (own.size == 4) for (i in 0..1) if (abs(own[i].length - own[i + 2].length) <= own[i].length * EQUAL) {
                    own[i].twin = own[i + 2]
                    own[i + 2].twin = own[i]
                }
                // of two equal sides the lower one is measured, or the left one
                all += own.sortedBy { s -> if (abs(s.b.x - s.a.x) >= abs(s.b.y - s.a.y)) s.a.y + s.b.y else s.a.x + s.b.x }
            }
            return all
        }

        /** A closed outline of the drawing. */
        private class Ring(points: List<Point2>) {
            /** Its corners; some programs write the first one again at the end. */
            val pts: List<Point2> = points.filterIndexed { i, p -> p != points[(i + 1) % points.size] }

            /** Twice the area is above zero when the outline goes round counter-clockwise: its outside is to the right then. */
            val outsideIsLeft: Boolean = pts.indices.sumOf { i ->
                pts[(i + 1) % pts.size].let { q -> (pts[i].x - pts[0].x) * (q.y - pts[0].y) - (q.x - pts[0].x) * (pts[i].y - pts[0].y) }
            } < 0
            private val x0 = pts.minOf { it.x }
            private val y0 = pts.minOf { it.y }
            private val x1 = pts.maxOf { it.x }
            private val y1 = pts.maxOf { it.y }

            private fun has(p: Point2) = p.x in x0..x1 && p.y in y0..y1 && SketchNumbers.contains(pts, p)

            /** [o] begins behind the side from [a] to [b] of this one; an outline around both of them does not. */
            fun meets(o: Ring, a: Point2, b: Point2): Boolean {
                val (mx, my) = Pair((a.x + b.x) / 2, (a.y + b.y) / 2)
                // a step over the wall between them: a tenth of the smaller size of this outline
                val step = min(x1 - x0, y1 - y0) / 10 / max(hypot(b.x - a.x, b.y - a.y), 1e-9) * if (outsideIsLeft) 1 else -1
                val (nx, ny) = Pair(-(b.y - a.y) * step, (b.x - a.x) * step)
                return o.has(Point2(mx + nx, my + ny)) && !o.has(Point2(mx - nx, my - ny))
            }
        }

        /** The width of [b] under it and its height to the right of it, in the words of the app. */
        fun wholeOf(b: RectBounds, width: String, height: String): List<Side> = listOf(
            Side(Point2(b.minX, b.minY), Point2(b.maxX, b.minY), left = false, text = width),
            Side(Point2(b.maxX, b.minY), Point2(b.maxX, b.maxY), left = false, text = height),
        )
    }
}
