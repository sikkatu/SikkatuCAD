// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

/**
 * One shape that a person draws with a finger (phase 6A, live drawing).
 *
 * The person puts points on the canvas; the shape is shown at once with the finger as its next point, and nothing
 * reaches the drawing until the person confirms it. The same shape can be given numbers (`fields`, `set`) for the
 * exact values. No Android class is used here: the canvas feeds touches in (`down`, `move`, `up`) and draws what
 * `preview` returns, the panel in the corner shows `fields` and writes back with `set`, and `params` is the `params`
 * of the API request `add`.
 *
 * @param origin where a shape that is typed in without any touch starts (the middle of the visible sheet)
 * @param span   about a fifth of the visible width, in drawing units: the size of such a shape
 */
class DrawTool(val kind: String, private val origin: Point2, private val span: Double) {

    /**
     * What the API request `add` is told: the entity type. Most tools make the entity of their own name; the circle by
     * two or three points and the arc by three points make a CIRCLE and an ARC, the block tool makes an INSERT, and the
     * smart pen makes whatever it took the stroke for.
     */
    val type: String
        get() = when (kind) {
            "CIRCLE2P", "CIRCLE3P" -> "CIRCLE"
            "ARC3P" -> "ARC"
            "BLOCK" -> "INSERT"
            "SMARTPEN" -> recognized?.type ?: "LWPOLYLINE"
            else -> kind
        }

    /** What the next touch places (the panel and the status line say it in words). */
    enum class Prompt {
        START, END, CORNER, OPPOSITE, CENTER, RADIUS, ARC_START, ARC_END, MAJOR, MINOR, NEXT_POINT, POSITION, SECOND, OFFSET, CONFIRM,
        THIRD, ARROW, STROKE
    }

    /** One number or text of the panel in the corner. [key] names it for [set]; [value] is the text to show. */
    data class Field(val key: String, val kind: Kind, val value: String) {
        enum class Kind { NUMBER, INT, TEXT, POINT, FLAG }
    }

    /** What the canvas draws, in drawing units. */
    sealed interface Prim {
        data class Poly(val points: List<Point2>, val closed: Boolean = false) : Prim
        data class Circle(val center: Point2, val radius: Double) : Prim
        /** Counter-clockwise from [a0] to [a1], degrees. */
        data class Arc(val center: Point2, val radius: Double, val a0: Double, val a1: Double) : Prim
        data class Mark(val at: Point2) : Prim
        data class Text(val at: Point2, val text: String, val height: Double, val rotation: Double) : Prim
    }

    /** Points the person has placed, in order. */
    val points = ArrayList<Point2>()

    /** The finger: where the next point would go. Null when no finger is down. */
    var cursor: Point2? = null
        private set

    var layer: String = "0"

    /** С25: the grid the points go on (the house sketch: 100 mm); 0 = none. */
    var grid: Double = 0.0

    /** The points jump to the ends and corners of the drawing near them; not when they mark something on a picture under it. */
    var snaps = true

    private fun onGrid(p: Point2): Point2 = if (grid > 0.0 && !freehand) HouseSketch.onGrid(p, grid) else p
    var sides: Int = 6
    var closed: Boolean = false
    var text: String = ""
    var textHeight: Double = (span / 25.0).coerceAtLeast(1e-6)
    var rotation: Double = 0.0

    /** The block that the block tool inserts, and its scale. */
    var blockName: String = ""
    var scale: Double = 1.0

    /** The smart pen: the stroke that the finger is drawing now, and the shape that the last stroke was taken for. */
    private val stroke = ArrayList<Point2>()
    var recognized: SmartPen.Shape? = null
        private set

    /** The finger draws a free stroke (the smart pen): its points are not snapped to the drawing. */
    val freehand: Boolean get() = kind == "SMARTPEN"

    /** How many points make the shape (a polyline: at least this many, as many more as the person wants). */
    val required: Int = when (kind) {
        "POINT", "TEXT", "MTEXT", "BLOCK" -> 1
        "LINE", "RECT", "CIRCLE", "POLYGON", "LWPOLYLINE", "CIRCLE2P", "LEADER" -> 2
        "ARC", "ELLIPSE", "DIMENSION", "CIRCLE3P", "ARC3P" -> 3
        else -> 2
    }

    private val unbounded: Boolean get() = kind == "LWPOLYLINE" || kind == "LEADER"

    /** All points of the shape are there (a polyline: it has enough to be one; the smart pen: a stroke was taken for a shape). */
    val complete: Boolean get() = if (freehand) recognized != null else points.size >= required

    /** Something was put down that the Undo button can take back. */
    val started: Boolean get() = points.isNotEmpty() || recognized != null

    /** No more touch places a point (a polyline never says so: the person confirms it). */
    private val full: Boolean get() = !freehand && !unbounded && points.size >= required

    // ------------------------------------------------------------------------------------------- touches

    private var down: Point2? = null
    private var moved = false
    private var grabbed: Int? = null

    /** A finger touches the canvas at [p]. [grab]: how near a placed point must be to be picked up and moved. */
    fun down(at: Point2, grab: Double) {
        val p = onGrid(at)
        grabbed = null
        moved = false
        down = p
        if (freehand) {
            stroke.clear()
            stroke += p
            cursor = p
            return
        }
        if (full) {
            // the shape is whole: a touch near one of its points takes that point and moves it
            val nearest = points.indices.minByOrNull { dist(points[it], p) }
            if (nearest != null && dist(points[nearest], p) <= grab) grabbed = nearest
            cursor = null
            return
        }
        cursor = p
    }

    /** The finger is at [p]; [slop] is how far it must go to count as a drag and not a tap. */
    fun move(at: Point2, slop: Double) {
        val p = onGrid(at)
        if (freehand) {
            if (down != null && (stroke.isEmpty() || dist(stroke.last(), p) > slop * 0.25)) stroke += p
            if (down != null) cursor = p
            return
        }
        grabbed?.let { points[it] = p; return }
        if (full) return
        val start = down ?: return
        if (!moved && dist(p, start) > slop) {
            moved = true
            // a drag that begins on an empty sheet puts the first point where the finger went down
            if (points.isEmpty() && required >= 2) points += start
        }
        cursor = p
    }

    /** The finger lifts at [p]: the point is placed (a drag with the first point already placed: the end of the drag). */
    fun up(at: Point2) {
        val p = onGrid(at)
        if (freehand) {
            if (down != null) {
                stroke += p
                // a stroke that makes nothing (a tap) leaves what was recognized before as it was
                SmartPen.recognize(stroke, span)?.let { recognized = it }
            }
            stroke.clear()
            down = null
            cursor = null
            return
        }
        val g = grabbed
        if (g != null) {
            points[g] = p
            grabbed = null
            cursor = null
            return
        }
        if (!full && down != null) points += p
        down = null
        moved = false
        cursor = null
    }

    /** A second finger came: the touch was a zoom or a move of the sheet, not a point. */
    fun cancelTouch() {
        stroke.clear()
        grabbed = null
        down = null
        moved = false
        cursor = null
    }

    /** Take the last placed point back. */
    fun undoPoint() {
        cancelTouch()
        if (freehand) recognized = null
        else if (points.isNotEmpty()) points.removeAt(points.lastIndex)
    }

    /** Is a touch (or a drag) going on that the panel should follow? */
    val touching: Boolean get() = down != null

    // ------------------------------------------------------------------------------------------- what is next

    fun prompt(): Prompt {
        val n = points.size
        return when (kind) {
            "LINE" -> if (n == 0) Prompt.START else if (n == 1) Prompt.END else Prompt.CONFIRM
            "CIRCLE2P" -> if (n == 0) Prompt.START else if (n == 1) Prompt.END else Prompt.CONFIRM
            "CIRCLE3P", "ARC3P" -> if (n == 0) Prompt.START else if (n == 1) Prompt.SECOND else if (n == 2) Prompt.THIRD else Prompt.CONFIRM
            "LEADER" -> if (n == 0) Prompt.ARROW else if (n == 1) Prompt.NEXT_POINT else Prompt.CONFIRM
            "SMARTPEN" -> if (recognized == null) Prompt.STROKE else Prompt.CONFIRM
            "RECT" -> if (n == 0) Prompt.CORNER else if (n == 1) Prompt.OPPOSITE else Prompt.CONFIRM
            "CIRCLE", "POLYGON" -> if (n == 0) Prompt.CENTER else if (n == 1) Prompt.RADIUS else Prompt.CONFIRM
            "ARC" -> if (n == 0) Prompt.CENTER else if (n == 1) Prompt.ARC_START else if (n == 2) Prompt.ARC_END else Prompt.CONFIRM
            "ELLIPSE" -> if (n == 0) Prompt.CENTER else if (n == 1) Prompt.MAJOR else if (n == 2) Prompt.MINOR else Prompt.CONFIRM
            "DIMENSION" -> if (n == 0) Prompt.START else if (n == 1) Prompt.SECOND else if (n == 2) Prompt.OFFSET else Prompt.CONFIRM
            "LWPOLYLINE" -> if (n == 0) Prompt.START else if (n == 1) Prompt.NEXT_POINT else Prompt.CONFIRM
            else -> if (n == 0) Prompt.POSITION else Prompt.CONFIRM
        }
    }

    /** The shape can be added to the drawing as it is. */
    fun canConfirm(): Boolean = params() != null

    // ------------------------------------------------------------------------------------------- geometry

    /** The placed points and the finger (when the finger would place one more). */
    private fun effective(): List<Point2> {
        val c = cursor
        return if (c != null && (unbounded || points.size < required)) points + c else points.toList()
    }

    private fun dist(a: Point2, b: Point2) = hypot(a.x - b.x, a.y - b.y)

    private fun angleDeg(from: Point2, to: Point2): Double {
        val a = Math.toDegrees(atan2(to.y - from.y, to.x - from.x))
        return if (a < 0) a + 360.0 else a
    }

    private fun polar(c: Point2, r: Double, deg: Double) = Point2(c.x + r * cos(Math.toRadians(deg)), c.y + r * sin(Math.toRadians(deg)))

    /** The end angle of an arc from [a0]: counter-clockwise, so always above [a0] by 0..360. */
    private fun ccwEnd(a0: Double, a1: Double): Double {
        var e = a1
        while (e <= a0) e += 360.0
        while (e > a0 + 360.0) e -= 360.0
        return e
    }

    private fun left(a: Point2, b: Point2): Point2 {
        val l = dist(a, b)
        return if (l == 0.0) Point2(0.0, 0.0) else Point2(-(b.y - a.y) / l, (b.x - a.x) / l)
    }

    /** The signed distance of [p] from the line a-b, positive on the left of a to b. */
    private fun signedOffset(a: Point2, b: Point2, p: Point2): Double {
        val n = left(a, b)
        return (p.x - a.x) * n.x + (p.y - a.y) * n.y
    }

    /** minor / major of an ellipse whose minor semi-axis ends at [m], in 0.01..1. */
    private fun ratioOf(c: Point2, major: Point2, m: Point2): Double {
        val len = dist(c, major)
        if (len == 0.0) return 0.5
        val minor = abs(signedOffset(c, major, m))
        return (minor / len).coerceIn(0.01, 1.0)
    }

    private fun ellipsePoints(c: Point2, major: Point2, ratio: Double): List<Point2> {
        val mx = major.x - c.x
        val my = major.y - c.y
        val nx = -my * ratio
        val ny = mx * ratio
        return (0 until 72).map {
            val t = 2 * PI * it / 72.0
            Point2(c.x + mx * cos(t) + nx * sin(t), c.y + my * cos(t) + ny * sin(t))
        }
    }

    private fun polygonPoints(c: Point2, r: Point2, n: Int): List<Point2> {
        val radius = dist(c, r)
        val rot = Math.toRadians(angleDeg(c, r))
        return (0 until n).map {
            val a = rot + 2 * PI * it / n
            Point2(c.x + radius * cos(a), c.y + radius * sin(a))
        }
    }

    /** What the canvas draws for the shape as it is now (the finger counts as the next point). */
    fun preview(): List<Prim> {
        if (freehand) {
            // the stroke while the finger draws, the shape it was taken for after the finger lifts
            return if (down != null && stroke.size >= 2) listOf(Prim.Poly(stroke.toList())) else recognized?.preview ?: emptyList()
        }
        val e = effective()
        if (e.isEmpty()) return emptyList()
        val out = ArrayList<Prim>()
        when (kind) {
            "LINE" -> if (e.size >= 2) out += Prim.Poly(listOf(e[0], e[1])) else out += Prim.Mark(e[0])
            "RECT" -> if (e.size >= 2) {
                val a = e[0]
                val b = e[1]
                out += Prim.Poly(listOf(a, Point2(b.x, a.y), b, Point2(a.x, b.y)), closed = true)
            } else out += Prim.Mark(e[0])
            "CIRCLE" -> if (e.size >= 2) out += Prim.Circle(e[0], dist(e[0], e[1])) else out += Prim.Mark(e[0])
            "POLYGON" -> if (e.size >= 2 && dist(e[0], e[1]) > 0) out += Prim.Poly(polygonPoints(e[0], e[1], sides), closed = true) else out += Prim.Mark(e[0])
            "ARC" -> {
                out += Prim.Mark(e[0])
                if (e.size >= 2) {
                    val r = dist(e[0], e[1])
                    val a0 = angleDeg(e[0], e[1])
                    out += Prim.Poly(listOf(e[0], e[1]))
                    if (e.size >= 3 && r > 0) {
                        out += Prim.Poly(listOf(e[0], polar(e[0], r, angleDeg(e[0], e[2]))))
                        out += Prim.Arc(e[0], r, a0, ccwEnd(a0, angleDeg(e[0], e[2])))
                    }
                }
            }
            "ELLIPSE" -> {
                out += Prim.Mark(e[0])
                if (e.size >= 2 && dist(e[0], e[1]) > 0) {
                    val ratio = if (e.size >= 3) ratioOf(e[0], e[1], e[2]) else 0.5
                    out += Prim.Poly(ellipsePoints(e[0], e[1], ratio), closed = true)
                    out += Prim.Poly(listOf(e[0], e[1]))
                }
            }
            "LWPOLYLINE" -> if (e.size >= 2) out += Prim.Poly(e, closed && e.size > 2) else out += Prim.Mark(e[0])
            "DIMENSION" -> {
                out += Prim.Mark(e[0])
                if (e.size >= 2) {
                    val a = e[0]
                    val b = e[1]
                    if (e.size >= 3) {
                        val n = left(a, b)
                        val off = signedOffset(a, b, e[2])
                        val a2 = Point2(a.x + n.x * off, a.y + n.y * off)
                        val b2 = Point2(b.x + n.x * off, b.y + n.y * off)
                        out += Prim.Poly(listOf(a, a2, b2, b))
                    } else {
                        out += Prim.Poly(listOf(a, b))
                    }
                }
            }
            "TEXT", "MTEXT" -> out += Prim.Text(e[0], text.ifEmpty { "Abc" }, textHeight, rotation)
            "CIRCLE2P" -> if (e.size >= 2 && dist(e[0], e[1]) > 0) {
                out += Prim.Circle(mid(e[0], e[1]), dist(e[0], e[1]) / 2)
                out += Prim.Poly(listOf(e[0], e[1]))
            } else out += Prim.Mark(e[0])
            "CIRCLE3P" -> {
                for (p in e) out += Prim.Mark(p)
                if (e.size >= 3) {
                    val c = ShapeFit.circumcircle(e[0], e[1], e[2])
                    if (c != null) out += Prim.Circle(c.center, c.radius) else out += Prim.Poly(e)
                } else if (e.size == 2) out += Prim.Poly(e)
            }
            "ARC3P" -> {
                for (p in e) out += Prim.Mark(p)
                if (e.size >= 3) {
                    val a = ShapeFit.arcThrough(e[0], e[1], e[2])
                    if (a != null) out += Prim.Arc(a.center, a.radius, a.a0, a.a1) else out += Prim.Poly(e)
                } else if (e.size == 2) out += Prim.Poly(e)
            }
            "LEADER" -> {
                if (e.size >= 2) {
                    out += Prim.Poly(e)
                    arrowhead(e[0], e[1])?.let { out += Prim.Poly(it, closed = true) }
                    if (text.isNotEmpty()) out += Prim.Text(noteAt(e), text, textHeight, 0.0)
                } else out += Prim.Mark(e[0])
            }
            "BLOCK" -> {
                out += Prim.Mark(e[0])
                if (blockName.isNotEmpty()) out += Prim.Text(e[0], blockName, textHeight, rotation)
            }
            else -> out += Prim.Mark(e[0])
        }
        return out
    }

    private fun mid(a: Point2, b: Point2) = Point2((a.x + b.x) / 2, (a.y + b.y) / 2)

    /** The arrow at [tip] pointing away from [next]: a small triangle as long as the text is high. */
    private fun arrowhead(tip: Point2, next: Point2): List<Point2>? {
        val len = dist(tip, next)
        if (len < 1e-12) return null
        val size = textHeight.coerceAtMost(len * 0.8)
        val ux = (next.x - tip.x) / len
        val uy = (next.y - tip.y) / len
        val bx = tip.x + ux * size
        val by = tip.y + uy * size
        val w = size / 6.0
        return listOf(tip, Point2(bx - uy * w, by + ux * w), Point2(bx + uy * w, by - ux * w))
    }

    /** Where the note of a leader starts: past the end of the path, on the side the path is heading to. */
    private fun noteAt(e: List<Point2>): Point2 {
        val last = e[e.size - 1]
        val prev = e[e.size - 2]
        val gap = textHeight * 0.4
        val longest = text.lines().maxOfOrNull { it.length } ?: 1
        return if (last.x >= prev.x) Point2(last.x + gap, last.y) else Point2(last.x - gap - longest * textHeight * 0.6, last.y)
    }

    /** The measure to show beside the finger, for example `L 120.5   30°`. Null when there is nothing to say yet. */
    fun liveLabel(): String? {
        if (freehand) return if (down != null) null else recognized?.label
        val e = effective()
        if (e.size < 2) return null
        return when (kind) {
            "LINE", "LWPOLYLINE", "LEADER" -> {
                val a = e[e.size - 2]
                val b = e[e.size - 1]
                "L ${num(dist(a, b))}   ${num(angleDeg(a, b))}°"
            }
            "RECT" -> "${num(abs(e[1].x - e[0].x))} × ${num(abs(e[1].y - e[0].y))}"
            "CIRCLE" -> "R ${num(dist(e[0], e[1]))}"
            "POLYGON" -> "R ${num(dist(e[0], e[1]))}   n=$sides"
            "ARC" -> if (e.size >= 3) {
                val a0 = angleDeg(e[0], e[1])
                "R ${num(dist(e[0], e[1]))}   ${num(a0)}° → ${num(ccwEnd(a0, angleDeg(e[0], e[2])) % 360.0)}°"
            } else "R ${num(dist(e[0], e[1]))}"
            "CIRCLE2P" -> "R ${num(dist(e[0], e[1]) / 2)}"
            "CIRCLE3P", "ARC3P" -> if (e.size >= 3) ShapeFit.circumcircle(e[0], e[1], e[2])?.let { "R ${num(it.radius)}" } else null
            "ELLIPSE" -> if (e.size >= 3) "${num(dist(e[0], e[1]))} : ${num(ratioOf(e[0], e[1], e[2]))}" else num(dist(e[0], e[1]))
            "DIMENSION" -> if (e.size >= 3) "${num(dist(e[0], e[1]))}   ↕ ${num(signedOffset(e[0], e[1], e[2]))}" else num(dist(e[0], e[1]))
            else -> null
        }
    }

    /** Where the canvas puts the label: at the finger, else at the last placed point. */
    fun labelAt(): Point2? = cursor ?: points.lastOrNull() ?: recognized?.points?.lastOrNull()

    // ------------------------------------------------------------------------------------------- numbers

    private fun offsets(): List<Point2> = when (kind) {
        "LINE" -> listOf(Point2(0.0, 0.0), Point2(span, 0.0))
        "RECT" -> listOf(Point2(0.0, 0.0), Point2(span, span * 0.6))
        "CIRCLE", "POLYGON" -> listOf(Point2(0.0, 0.0), Point2(span / 2, 0.0))
        "ARC" -> listOf(Point2(0.0, 0.0), Point2(span / 2, 0.0), Point2(0.0, span / 2))
        "ELLIPSE" -> listOf(Point2(0.0, 0.0), Point2(span / 2, 0.0), Point2(0.0, span / 4))
        "DIMENSION" -> listOf(Point2(0.0, 0.0), Point2(span, 0.0), Point2(span / 2, span / 5))
        "LWPOLYLINE" -> listOf(Point2(0.0, 0.0), Point2(span, 0.0), Point2(span, span * 0.6))
        "LEADER" -> listOf(Point2(0.0, 0.0), Point2(span / 2, span / 3))
        "CIRCLE2P" -> listOf(Point2(0.0, 0.0), Point2(span, 0.0))
        "CIRCLE3P", "ARC3P" -> listOf(Point2(0.0, 0.0), Point2(span / 2, span / 2), Point2(span, 0.0))
        else -> listOf(Point2(0.0, 0.0))
    }

    /** Typing a number into a shape that was not drawn yet makes the shape first: a usual one at the middle of the sheet. */
    private fun makeWhole() {
        if (points.size >= required) return
        val seeds = offsets()
        val first = points.firstOrNull() ?: origin
        for (i in points.size until required) {
            val o = seeds[i]
            points += Point2(first.x + o.x - seeds[0].x, first.y + o.y - seeds[0].y)
        }
    }

    private fun num(v: Double): String {
        val s = String.format(Locale.US, "%.3f", v).trimEnd('0').trimEnd('.')
        return if (s == "-0" || s.isEmpty()) "0" else s
    }

    private fun pt(p: Point2) = "${num(p.x)}, ${num(p.y)}"

    /** The numbers of the shape as it is now; the values are empty while the shape has no points to read them from. */
    fun fields(): List<Field> {
        val e = effective()
        val whole = e.size >= required
        fun n(f: () -> Double): String = if (whole) num(f()) else ""
        fun p(i: Int): String = if (e.size > i) pt(e[i]) else ""
        val out = ArrayList<Field>()
        fun add(key: String, fieldKind: Field.Kind, value: String) { out += Field(key, fieldKind, value) }
        if (freehand) {
            add("layer", Field.Kind.TEXT, layer)
            return out
        }
        when (kind) {
            "LINE" -> {
                add("start", Field.Kind.POINT, p(0))
                add("len", Field.Kind.NUMBER, n { dist(e[0], e[1]) })
                add("ang", Field.Kind.NUMBER, n { angleDeg(e[0], e[1]) })
            }
            "RECT" -> {
                add("corner", Field.Kind.POINT, p(0))
                add("w", Field.Kind.NUMBER, n { e[1].x - e[0].x })
                add("h", Field.Kind.NUMBER, n { e[1].y - e[0].y })
            }
            "CIRCLE" -> {
                add("center", Field.Kind.POINT, p(0))
                add("radius", Field.Kind.NUMBER, n { dist(e[0], e[1]) })
            }
            "ARC" -> {
                add("center", Field.Kind.POINT, p(0))
                add("radius", Field.Kind.NUMBER, n { dist(e[0], e[1]) })
                add("a0", Field.Kind.NUMBER, n { angleDeg(e[0], e[1]) })
                add("a1", Field.Kind.NUMBER, n { ccwEnd(angleDeg(e[0], e[1]), angleDeg(e[0], e[2])) % 360.0 })
            }
            "POLYGON" -> {
                add("center", Field.Kind.POINT, p(0))
                add("radius", Field.Kind.NUMBER, n { dist(e[0], e[1]) })
                add("sides", Field.Kind.INT, sides.toString())
                add("rot", Field.Kind.NUMBER, n { angleDeg(e[0], e[1]) })
            }
            "ELLIPSE" -> {
                add("center", Field.Kind.POINT, p(0))
                add("major", Field.Kind.NUMBER, n { dist(e[0], e[1]) })
                add("ang", Field.Kind.NUMBER, n { angleDeg(e[0], e[1]) })
                add("ratio", Field.Kind.NUMBER, n { ratioOf(e[0], e[1], e[2]) })
            }
            "LWPOLYLINE" -> {
                add("last", Field.Kind.POINT, if (e.isNotEmpty()) pt(e.last()) else "")
                add("closed", Field.Kind.FLAG, closed.toString())
            }
            "DIMENSION" -> {
                add("p1", Field.Kind.POINT, p(0))
                add("p2", Field.Kind.POINT, p(1))
                add("offset", Field.Kind.NUMBER, n { signedOffset(e[0], e[1], e[2]) })
            }
            "CIRCLE2P" -> {
                add("p1", Field.Kind.POINT, p(0))
                add("p2", Field.Kind.POINT, p(1))
                add("radius", Field.Kind.NUMBER, n { dist(e[0], e[1]) / 2 })
            }
            "CIRCLE3P", "ARC3P" -> {
                add("p1", Field.Kind.POINT, p(0))
                add("p2", Field.Kind.POINT, p(1))
                add("p3", Field.Kind.POINT, p(2))
                add("radius", Field.Kind.NUMBER, if (whole) ShapeFit.circumcircle(e[0], e[1], e[2])?.let { num(it.radius) } ?: "" else "")
            }
            "LEADER" -> {
                add("start", Field.Kind.POINT, p(0))
                add("last", Field.Kind.POINT, if (e.size >= 2) pt(e.last()) else "")
                add("height", Field.Kind.NUMBER, num(textHeight))
                add("text", Field.Kind.TEXT, text)
            }
            "BLOCK" -> {
                add("at", Field.Kind.POINT, p(0))
                add("block", Field.Kind.TEXT, blockName)
                add("scale", Field.Kind.NUMBER, num(scale))
                add("rot", Field.Kind.NUMBER, num(rotation))
            }
            "TEXT", "MTEXT" -> {
                add("at", Field.Kind.POINT, p(0))
                add("height", Field.Kind.NUMBER, num(textHeight))
                add("rot", Field.Kind.NUMBER, num(rotation))
                add("text", Field.Kind.TEXT, text)
            }
            else -> add("at", Field.Kind.POINT, p(0))
        }
        add("layer", Field.Kind.TEXT, layer)
        return out
    }

    private fun parse(raw: String): Double? = raw.trim().replace(',', '.').toDoubleOrNull()?.takeIf { it.isFinite() }

    private fun parsePoint(raw: String): Point2? {
        val parts = raw.split(',', ';', ' ').map { it.trim() }.filter { it.isNotEmpty() }
        if (parts.size < 2) return null
        val x = parse(parts[0]) ?: return null
        val y = parse(parts[1]) ?: return null
        return Point2(x, y)
    }

    /**
     * The person typed [raw] into the field [key]. Returns false when the text is not a valid value (the shape stays
     * as it was). Typing into a shape without points makes the whole shape first.
     */
    fun set(key: String, raw: String): Boolean {
        cancelTouch()
        when (key) {
            "layer" -> { layer = raw.trim().ifEmpty { "0" }; return true }
            "text" -> { text = raw; return true }
            "closed" -> { closed = raw == "true"; return true }
            "sides" -> { sides = raw.trim().toIntOrNull()?.coerceIn(3, 360) ?: return false; return true }
            "height" -> { textHeight = parse(raw)?.takeIf { it > 0 } ?: return false; return true }
            "rot" -> if (kind == "TEXT" || kind == "MTEXT" || kind == "BLOCK") { rotation = parse(raw) ?: return false; return true }
            "block" -> { blockName = raw.trim(); return true }
            "scale" -> { scale = parse(raw)?.takeIf { it != 0.0 } ?: return false; return true }
        }
        if (freehand) return false
        makeWhole()
        val p = points
        when (kind) {
            "LINE" -> {
                val a = p[0]
                val b = p[1]
                when (key) {
                    "start" -> { val s = parsePoint(raw) ?: return false; p[0] = s; p[1] = Point2(b.x + s.x - a.x, b.y + s.y - a.y) }
                    "len" -> { val l = parse(raw)?.takeIf { it > 0 } ?: return false; p[1] = polar(a, l, angleDeg(a, b)) }
                    "ang" -> { val g = parse(raw) ?: return false; p[1] = polar(a, dist(a, b), g) }
                    else -> return false
                }
            }
            "RECT" -> {
                val a = p[0]
                val b = p[1]
                when (key) {
                    "corner" -> { val s = parsePoint(raw) ?: return false; p[0] = s; p[1] = Point2(b.x + s.x - a.x, b.y + s.y - a.y) }
                    "w" -> { val w = parse(raw)?.takeIf { it != 0.0 } ?: return false; p[1] = Point2(a.x + w, b.y) }
                    "h" -> { val h = parse(raw)?.takeIf { it != 0.0 } ?: return false; p[1] = Point2(b.x, a.y + h) }
                    else -> return false
                }
            }
            "CIRCLE", "POLYGON" -> {
                val c = p[0]
                val r = p[1]
                when (key) {
                    "center" -> { val s = parsePoint(raw) ?: return false; p[0] = s; p[1] = Point2(r.x + s.x - c.x, r.y + s.y - c.y) }
                    "radius" -> { val v = parse(raw)?.takeIf { it > 0 } ?: return false; p[1] = polar(c, v, angleDeg(c, r)) }
                    "rot" -> if (kind == "POLYGON") { val g = parse(raw) ?: return false; p[1] = polar(c, dist(c, r), g) } else return false
                    else -> return false
                }
            }
            "ARC" -> {
                val c = p[0]
                val r = dist(c, p[1])
                val a0 = angleDeg(c, p[1])
                val a1 = angleDeg(c, p[2])
                when (key) {
                    "center" -> {
                        val s = parsePoint(raw) ?: return false
                        for (i in 1..2) p[i] = Point2(p[i].x + s.x - c.x, p[i].y + s.y - c.y)
                        p[0] = s
                    }
                    "radius" -> { val v = parse(raw)?.takeIf { it > 0 } ?: return false; p[1] = polar(c, v, a0); p[2] = polar(c, v, a1) }
                    "a0" -> { val g = parse(raw) ?: return false; p[1] = polar(c, r, g) }
                    "a1" -> { val g = parse(raw) ?: return false; p[2] = polar(c, r, g) }
                    else -> return false
                }
            }
            "ELLIPSE" -> {
                val c = p[0]
                val major = dist(c, p[1])
                val ang = angleDeg(c, p[1])
                val ratio = ratioOf(c, p[1], p[2])
                fun minorEnd(m: Double, g: Double, k: Double): Point2 = polar(c, m * k, g + 90.0)
                when (key) {
                    "center" -> {
                        val s = parsePoint(raw) ?: return false
                        for (i in 1..2) p[i] = Point2(p[i].x + s.x - c.x, p[i].y + s.y - c.y)
                        p[0] = s
                    }
                    "major" -> { val v = parse(raw)?.takeIf { it > 0 } ?: return false; p[1] = polar(c, v, ang); p[2] = minorEnd(v, ang, ratio) }
                    "ang" -> { val g = parse(raw) ?: return false; p[1] = polar(c, major, g); p[2] = minorEnd(major, g, ratio) }
                    "ratio" -> { val k = parse(raw)?.takeIf { it > 0 && it <= 1 } ?: return false; p[2] = minorEnd(major, ang, k) }
                    else -> return false
                }
            }
            "LWPOLYLINE" -> when (key) {
                "last" -> { val s = parsePoint(raw) ?: return false; p[p.lastIndex] = s }
                else -> return false
            }
            "LEADER" -> when (key) {
                "start" -> { val s = parsePoint(raw) ?: return false; p[0] = s }
                "last" -> { val s = parsePoint(raw) ?: return false; p[p.lastIndex] = s }
                else -> return false
            }
            "CIRCLE2P" -> when (key) {
                "p1" -> { p[0] = parsePoint(raw) ?: return false }
                "p2" -> { p[1] = parsePoint(raw) ?: return false }
                "radius" -> {
                    val v = parse(raw)?.takeIf { it > 0 } ?: return false
                    val c = mid(p[0], p[1])
                    val a = angleDeg(c, p[1])
                    p[0] = polar(c, v, a + 180.0)
                    p[1] = polar(c, v, a)
                }
                else -> return false
            }
            "CIRCLE3P", "ARC3P" -> when (key) {
                "p1" -> { p[0] = parsePoint(raw) ?: return false }
                "p2" -> { p[1] = parsePoint(raw) ?: return false }
                "p3" -> { p[2] = parsePoint(raw) ?: return false }
                else -> return false
            }
            "DIMENSION" -> {
                val a = p[0]
                val b = p[1]
                val off = signedOffset(a, b, p[2])
                fun third(a2: Point2, b2: Point2, o: Double): Point2 {
                    val n = left(a2, b2)
                    return Point2((a2.x + b2.x) / 2 + n.x * o, (a2.y + b2.y) / 2 + n.y * o)
                }
                when (key) {
                    "p1" -> { val s = parsePoint(raw) ?: return false; p[0] = s; p[2] = third(s, b, off) }
                    "p2" -> { val s = parsePoint(raw) ?: return false; p[1] = s; p[2] = third(a, s, off) }
                    "offset" -> { val o = parse(raw) ?: return false; p[2] = third(a, b, o) }
                    else -> return false
                }
            }
            else -> when (key) { // POINT, TEXT, MTEXT
                "at" -> p[0] = parsePoint(raw) ?: return false
                else -> return false
            }
        }
        return true
    }

    // ------------------------------------------------------------------------------------------- the request

    private fun arr(p: Point2) = JSONArray().put(p.x).put(p.y)

    /** The `params` of the API request `add` for the shape, or null while it cannot be added (too few points, no size, no text). */
    fun params(): JSONObject? {
        if (!complete) return null
        if (freehand) return recognized?.params?.let { JSONObject(it.toString()) }
        val p = points
        val eps = 1e-9
        val out = JSONObject()
        when (kind) {
            "LINE" -> {
                if (dist(p[0], p[1]) < eps) return null
                out.put("start", arr(p[0])).put("end", arr(p[1]))
            }
            "RECT" -> {
                if (abs(p[0].x - p[1].x) < eps || abs(p[0].y - p[1].y) < eps) return null
                out.put("p1", arr(p[0])).put("p2", arr(p[1]))
            }
            "CIRCLE" -> {
                val r = dist(p[0], p[1])
                if (r < eps) return null
                out.put("center", arr(p[0])).put("radius", r)
            }
            "ARC" -> {
                val r = dist(p[0], p[1])
                val a0 = angleDeg(p[0], p[1])
                val a1 = ccwEnd(a0, angleDeg(p[0], p[2]))
                if (r < eps || dist(p[0], p[2]) < eps || abs(a1 - a0 - 360.0) < 1e-6 || abs(a1 - a0) < 1e-6) return null
                out.put("center", arr(p[0])).put("radius", r).put("a0", a0).put("a1", a1)
            }
            "POLYGON" -> {
                val r = dist(p[0], p[1])
                if (r < eps) return null
                out.put("center", arr(p[0])).put("radius", r).put("sides", sides).put("rot", angleDeg(p[0], p[1]))
            }
            "ELLIPSE" -> {
                if (dist(p[0], p[1]) < eps) return null
                out.put("center", arr(p[0]))
                    .put("major", JSONArray().put(p[1].x - p[0].x).put(p[1].y - p[0].y))
                    .put("ratio", ratioOf(p[0], p[1], p[2]))
            }
            "LWPOLYLINE" -> {
                val rows = JSONArray()
                p.forEach { rows.put(arr(it)) }
                out.put("pts", rows).put("closed", closed && p.size > 2)
            }
            "DIMENSION" -> {
                if (dist(p[0], p[1]) < eps) return null
                out.put("p1", arr(p[0])).put("p2", arr(p[1])).put("offset", signedOffset(p[0], p[1], p[2])).put("kind", "aligned")
            }
            "TEXT", "MTEXT" -> {
                if (text.isEmpty() || textHeight <= 0) return null
                out.put("at", arr(p[0])).put("height", textHeight).put("text", text).put("rot", rotation)
            }
            "POINT" -> out.put("at", arr(p[0]))
            "CIRCLE2P" -> {
                val d = dist(p[0], p[1])
                if (d < eps) return null
                val c = mid(p[0], p[1])
                out.put("center", arr(c)).put("radius", d / 2)
            }
            "CIRCLE3P" -> {
                val c = ShapeFit.circumcircle(p[0], p[1], p[2]) ?: return null
                out.put("center", arr(c.center)).put("radius", c.radius)
            }
            "ARC3P" -> {
                val a = ShapeFit.arcThrough(p[0], p[1], p[2]) ?: return null
                out.put("center", arr(a.center)).put("radius", a.radius).put("a0", a.a0).put("a1", a.a1)
            }
            "LEADER" -> {
                for (i in 1 until p.size) if (dist(p[i - 1], p[i]) < eps) return null
                val rows = JSONArray()
                p.forEach { rows.put(arr(it)) }
                out.put("pts", rows).put("height", textHeight)
                if (text.isNotBlank()) out.put("text", text)
            }
            "BLOCK" -> {
                if (blockName.isEmpty() || scale == 0.0) return null
                out.put("block", blockName).put("at", arr(p[0])).put("scale", scale).put("rot", rotation)
            }
            else -> return null
        }
        return out
    }
}
