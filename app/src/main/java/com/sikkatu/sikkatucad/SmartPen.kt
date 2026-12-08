// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt

/**
 * The plane geometry that two tools share: the circle through three points (the 3-point circle and arc) and the
 * fitting of a circle and of a polyline to a freehand stroke (the smart pen). Pure Kotlin, no Android class.
 */
object ShapeFit {

    class Circle(val center: Point2, val radius: Double)

    /** An arc, counter-clockwise from [a0] to [a1] (degrees, [a1] above [a0] by 0..360). */
    class ArcSpec(val center: Point2, val radius: Double, val a0: Double, val a1: Double)

    fun dist(a: Point2, b: Point2) = hypot(a.x - b.x, a.y - b.y)

    fun angleDeg(from: Point2, to: Point2): Double {
        val a = Math.toDegrees(atan2(to.y - from.y, to.x - from.x))
        return if (a < 0) a + 360.0 else a
    }

    /** The end angle of an arc from [a0]: counter-clockwise, so above [a0] by 0..360. */
    fun ccwEnd(a0: Double, a1: Double): Double {
        var e = a1
        while (e <= a0) e += 360.0
        while (e > a0 + 360.0) e -= 360.0
        return e
    }

    /** The circle through three points, or null when they lie on a line (or two of them are the same). */
    fun circumcircle(a: Point2, b: Point2, c: Point2): Circle? {
        val d = 2.0 * (a.x * (b.y - c.y) + b.x * (c.y - a.y) + c.x * (a.y - b.y))
        val scale = max(max(dist(a, b), dist(b, c)), dist(a, c))
        if (scale == 0.0 || abs(d) < 1e-9 * scale * scale) return null
        val a2 = a.x * a.x + a.y * a.y
        val b2 = b.x * b.x + b.y * b.y
        val c2 = c.x * c.x + c.y * c.y
        val ux = (a2 * (b.y - c.y) + b2 * (c.y - a.y) + c2 * (a.y - b.y)) / d
        val uy = (a2 * (c.x - b.x) + b2 * (a.x - c.x) + c2 * (b.x - a.x)) / d
        val centre = Point2(ux, uy)
        return Circle(centre, dist(centre, a))
    }

    /**
     * The arc that starts at [a], passes [b] and ends at [c], as the counter-clockwise arc that the core draws (when
     * a, b, c turn clockwise, the arc is the one from c to a). Null for three points on a line.
     */
    fun arcThrough(a: Point2, b: Point2, c: Point2): ArcSpec? {
        val circle = circumcircle(a, b, c) ?: return null
        val cross = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
        val (from, to) = if (cross > 0) a to c else c to a
        val a0 = angleDeg(circle.center, from)
        return ArcSpec(circle.center, circle.radius, a0, ccwEnd(a0, angleDeg(circle.center, to)))
    }

    /**
     * Least squares circle through [pts] (Kåsa's fit: the linear problem x² + y² + D x + E y + F = 0). Returns the circle
     * and the root-mean-square distance of the points from it, or null when the points are on a line / too few.
     */
    fun fitCircle(pts: List<Point2>): Pair<Circle, Double>? {
        if (pts.size < 3) return null
        val mx = pts.sumOf { it.x } / pts.size
        val my = pts.sumOf { it.y } / pts.size
        var suu = 0.0; var suv = 0.0; var svv = 0.0; var suuu = 0.0; var svvv = 0.0; var suvv = 0.0; var svuu = 0.0
        for (p in pts) {
            val u = p.x - mx
            val v = p.y - my
            suu += u * u; suv += u * v; svv += v * v
            suuu += u * u * u; svvv += v * v * v; suvv += u * v * v; svuu += v * u * u
        }
        val det = suu * svv - suv * suv
        val scale = suu + svv
        if (scale == 0.0 || abs(det) < 1e-12 * scale * scale) return null
        val rhs1 = (suuu + suvv) / 2.0
        val rhs2 = (svvv + svuu) / 2.0
        val uc = (rhs1 * svv - rhs2 * suv) / det
        val vc = (rhs2 * suu - rhs1 * suv) / det
        val centre = Point2(mx + uc, my + vc)
        val dists = pts.map { dist(it, centre) }
        val r = dists.sum() / dists.size
        if (!r.isFinite() || r <= 0.0) return null
        val rms = sqrt(dists.sumOf { (it - r) * (it - r) } / dists.size)
        return Circle(centre, r) to rms
    }

    /** The distance of [p] from the segment a-b. */
    fun segmentDistance(p: Point2, a: Point2, b: Point2): Double {
        val dx = b.x - a.x
        val dy = b.y - a.y
        val l2 = dx * dx + dy * dy
        if (l2 == 0.0) return dist(p, a)
        val t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / l2).coerceIn(0.0, 1.0)
        return hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy))
    }

    /** Douglas-Peucker: the points of [pts] that keep the path within [eps] (the first and the last always stay). */
    fun simplify(pts: List<Point2>, eps: Double): List<Point2> {
        if (pts.size < 3) return pts.toList()
        val keep = BooleanArray(pts.size)
        keep[0] = true
        keep[pts.lastIndex] = true
        val stack = ArrayDeque<Pair<Int, Int>>()
        stack.addLast(0 to pts.lastIndex)
        while (stack.isNotEmpty()) {
            val (lo, hi) = stack.removeLast()
            var far = -1
            var farD = eps
            for (i in lo + 1 until hi) {
                val d = segmentDistance(pts[i], pts[lo], pts[hi])
                if (d > farD) { farD = d; far = i }
            }
            if (far >= 0) {
                keep[far] = true
                stack.addLast(lo to far)
                stack.addLast(far to hi)
            }
        }
        return pts.filterIndexed { i, _ -> keep[i] }
    }

    /** The corners of a closed stroke: the stroke is cut at its two most distant points and each half is simplified. */
    fun simplifyRing(pts: List<Point2>, eps: Double): List<Point2> {
        if (pts.size < 4) return pts.toList()
        var far = 0
        var farD = -1.0
        for (i in pts.indices) {
            val d = dist(pts[0], pts[i])
            if (d > farD) { farD = d; far = i }
        }
        if (far == 0) return listOf(pts[0])
        val first = simplify(pts.subList(0, far + 1), eps)
        val second = simplify(pts.subList(far, pts.size) + pts[0], eps)
        return first + second.subList(1, second.size - 1)
    }
}

/**
 * The smart pen: a finger draws a rough shape, and this turns the stroke into the shape that was meant: a straight
 * line, a circle, a rectangle, an arc, or else a polyline through the corners of the stroke. It decides by numbers
 * that scale with the size of the stroke, so the same hand makes the same shape small or large.
 */
object SmartPen {

    /** What the stroke was taken for. [params] are the `geom` of the API request `add` for [type]. */
    class Shape(
        val type: String,
        val params: JSONObject,
        val preview: List<DrawTool.Prim>,
        /** The numbers to show beside the finger, such as `R 12.5`. */
        val label: String,
        /** The points that define the shape (the dots the canvas draws). */
        val points: List<Point2>
    )

    private fun num(v: Double): String {
        val s = String.format(Locale.US, "%.3f", v).trimEnd('0').trimEnd('.')
        return if (s == "-0" || s.isEmpty()) "0" else s
    }

    private fun arr(p: Point2) = JSONArray().put(p.x).put(p.y)

    private fun line(a: Point2, b: Point2): Shape {
        val len = ShapeFit.dist(a, b)
        val ang = ShapeFit.angleDeg(a, b)
        return Shape(
            "LINE", JSONObject().put("start", arr(a)).put("end", arr(b)),
            listOf(DrawTool.Prim.Poly(listOf(a, b))), "L ${num(len)}   ${num(ang)}°", listOf(a, b)
        )
    }

    private fun circle(c: ShapeFit.Circle) = Shape(
        "CIRCLE", JSONObject().put("center", arr(c.center)).put("radius", c.radius),
        listOf(DrawTool.Prim.Circle(c.center, c.radius)), "R ${num(c.radius)}", listOf(c.center)
    )

    private fun arc(a: ShapeFit.ArcSpec, ends: List<Point2>) = Shape(
        "ARC", JSONObject().put("center", arr(a.center)).put("radius", a.radius).put("a0", a.a0).put("a1", a.a1),
        listOf(DrawTool.Prim.Arc(a.center, a.radius, a.a0, a.a1)), "R ${num(a.radius)}", ends
    )

    private fun rect(a: Point2, b: Point2) = Shape(
        "RECT", JSONObject().put("p1", arr(a)).put("p2", arr(b)),
        listOf(DrawTool.Prim.Poly(listOf(a, Point2(b.x, a.y), b, Point2(a.x, b.y)), closed = true)),
        "${num(abs(b.x - a.x))} × ${num(abs(b.y - a.y))}", listOf(a, b)
    )

    private fun polyline(pts: List<Point2>, closed: Boolean): Shape {
        val rows = JSONArray()
        pts.forEach { rows.put(arr(it)) }
        return Shape(
            "LWPOLYLINE", JSONObject().put("pts", rows).put("closed", closed),
            listOf(DrawTool.Prim.Poly(pts, closed)), "${pts.size} pts", pts
        )
    }

    /** A line within this angle (degrees) of the horizontal or the vertical is made exactly horizontal or vertical. */
    private const val AXIS_SNAP_DEG = 4.0

    /**
     * Turn [stroke] (the points of a finger's path, in drawing units) into a shape, or null when there is nothing to
     * make of it (a tap, a dot, a stroke much smaller than [span], about a fifth of the visible width).
     */
    fun recognize(stroke: List<Point2>, span: Double): Shape? {
        if (stroke.size < 2) return null
        // drop repeated points
        val pts = ArrayList<Point2>()
        for (p in stroke) if (pts.isEmpty() || ShapeFit.dist(pts.last(), p) > 1e-12) pts += p
        if (pts.size < 2) return null
        var len = 0.0
        for (i in 1 until pts.size) len += ShapeFit.dist(pts[i - 1], pts[i])
        val minX = pts.minOf { it.x }
        val maxX = pts.maxOf { it.x }
        val minY = pts.minOf { it.y }
        val maxY = pts.maxOf { it.y }
        val diag = hypot(maxX - minX, maxY - minY)
        if (diag < span * 0.03 || len <= 0.0) return null

        val first = pts.first()
        val last = pts.last()
        val chord = ShapeFit.dist(first, last)
        val closed = pts.size >= 8 && chord < 0.18 * len

        if (!closed) {
            // a straight line: no point strays far from the chord
            val bend = pts.maxOf { ShapeFit.segmentDistance(it, first, last) }
            if (chord > 0.0 && bend <= 0.045 * chord) return straight(first, last)

            // an arc: the points lie on a circle of a reasonable size and the stroke turns by a fair angle
            val fit = ShapeFit.fitCircle(pts)
            if (fit != null) {
                val (c, rms) = fit
                if (rms <= 0.04 * c.radius && c.radius <= 6.0 * diag) {
                    val mid = pts[pts.size / 2]
                    // counter-clockwise from the start when the stroke turns left, else from its end back to its start
                    val cross = (mid.x - first.x) * (last.y - first.y) - (mid.y - first.y) * (last.x - first.x)
                    val (from, to) = if (cross > 0) first to last else last to first
                    val a0 = ShapeFit.angleDeg(c.center, from)
                    val a1 = ShapeFit.ccwEnd(a0, ShapeFit.angleDeg(c.center, to))
                    if (a1 - a0 in 25.0..335.0) {
                        return arc(ShapeFit.ArcSpec(c.center, c.radius, a0, a1), listOf(first, mid, last))
                    }
                }
            }
            // otherwise the corners of the stroke
            val corners = ShapeFit.simplify(pts, 0.03 * diag).let { if (it.size > 200) ShapeFit.simplify(pts, 0.08 * diag) else it }
            if (corners.size == 2) return straight(corners[0], corners[1])
            return polyline(corners, false)
        }

        // a closed stroke: the end meets the start
        val ring = pts.toMutableList()
        val fit = ShapeFit.fitCircle(ring)
        if (fit != null) {
            val (c, rms) = fit
            if (rms <= 0.07 * c.radius) return circle(c)
        }
        val corners = cleanRing(ShapeFit.simplifyRing(ring, 0.05 * diag), 0.05 * diag, 0.06 * diag)
        if (corners.size == 4 && isRectangle(corners, diag)) {
            return rect(Point2(minX, minY), Point2(maxX, maxY))
        }
        if (corners.size >= 3) return polyline(corners, true)
        return polyline(ShapeFit.simplify(pts, 0.03 * diag), false)
    }

    /**
     * The corners of a closed stroke without the points that are no corner: where the finger started in the middle of a
     * side, or two corners that are the same one. A point goes when it is within [flat] of the line between its
     * neighbours, or within [close] of the one before it.
     */
    private fun cleanRing(corners: List<Point2>, flat: Double, close: Double): List<Point2> {
        val c = corners.toMutableList()
        var changed = true
        while (changed && c.size > 3) {
            changed = false
            for (i in c.indices) {
                val prev = c[(i + c.size - 1) % c.size]
                val next = c[(i + 1) % c.size]
                if (ShapeFit.dist(c[i], prev) < close || ShapeFit.segmentDistance(c[i], prev, next) <= flat) {
                    c.removeAt(i)
                    changed = true
                    break
                }
            }
        }
        return c
    }

    private fun straight(a: Point2, b: Point2): Shape {
        val ang = ShapeFit.angleDeg(a, b)
        val toAxis = min(ang % 90.0, 90.0 - ang % 90.0)
        if (toAxis <= AXIS_SNAP_DEG) {
            val horizontal = abs(b.x - a.x) >= abs(b.y - a.y)
            return if (horizontal) line(a, Point2(b.x, a.y)) else line(a, Point2(a.x, b.y))
        }
        return line(a, b)
    }

    /** Four corners that make an upright rectangle: every side is within 12° of the horizontal or the vertical. */
    private fun isRectangle(c: List<Point2>, diag: Double): Boolean {
        for (i in 0 until 4) {
            val a = c[i]
            val b = c[(i + 1) % 4]
            if (ShapeFit.dist(a, b) < 0.1 * diag) return false
            val ang = ShapeFit.angleDeg(a, b)
            val toAxis = min(ang % 90.0, 90.0 - ang % 90.0)
            if (toAxis > 12.0) return false
        }
        return true
    }
}
