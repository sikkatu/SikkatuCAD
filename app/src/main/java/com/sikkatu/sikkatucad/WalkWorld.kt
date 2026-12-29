// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt

/**
 * What a person who walks through the model stands on and runs against: the triangles of the elements that [solid] lets
 * through, sorted into squares of the plan. Everything is relative to the centre of the model, like the mesh.
 *
 * A person is a cylinder of [RADIUS] that begins at the height of a step above the feet, so that stairs carry and walls stop.
 * Outside of [floors] (left, front, right, back of the house in plan) there is ground at the height [ground].
 */
class WalkWorld(private val m: MeshModel, solid: (MeshElement) -> Boolean, val ground: Double, val floors: List<FloatArray>) {

    private val cell: Double
    private val nx: Int
    private val ny: Int
    private val x0 = m.lo[0].toDouble()
    private val y0 = m.lo[1].toDouble()

    /** The triangles (by their first index) of the square i lie at [starts]`[i]` until [starts]`[i + 1]` in [parts]. */
    private val starts: IntArray
    private val parts: IntArray

    /** Triangles over so many squares that every place is asked for them. */
    private val wide: IntArray

    init {
        val w = max(m.hi[0] - x0, 0.0)
        val d = max(m.hi[1] - y0, 0.0)
        // a site of a kilometre has larger squares, so that there are not too many of them
        cell = max(CELL, sqrt(w * d / MOST_CELLS))
        nx = floor(w / cell).toInt() + 1
        ny = floor(d / cell).toInt() + 1
        val taken = ArrayList<IntArray>()
        var first = 0
        for (e in m.elements) {
            val n = e.triangleCount * 3
            if (n > 0 && e.sides == 0 && solid(e)) taken += intArrayOf(first, first + n)
            first += n
        }
        val count = IntArray(nx * ny + 1)
        val far = ArrayList<Int>()
        each(taken) { t, i0, j0, i1, j1 ->
            if ((i1 - i0 + 1).toLong() * (j1 - j0 + 1) > WIDE) far += t
            else for (j in j0..j1) for (i in i0..i1) count[j * nx + i + 1]++
        }
        for (i in 1..nx * ny) count[i] += count[i - 1]
        starts = count
        wide = far.toIntArray()
        parts = IntArray(count[nx * ny])
        val next = count.copyOf()
        each(taken) { t, i0, j0, i1, j1 ->
            if ((i1 - i0 + 1).toLong() * (j1 - j0 + 1) <= WIDE) for (j in j0..j1) for (i in i0..i1) parts[next[j * nx + i]++] = t
        }
    }

    /** Every triangle of [taken] with the squares that it lies over. */
    private inline fun each(taken: List<IntArray>, f: (Int, Int, Int, Int, Int) -> Unit) {
        for ((from, to) in taken) {
            var t = from
            while (t < to) {
                val ax = x(t); val bx = x(t + 1); val cx = x(t + 2)
                val ay = y(t); val by = y(t + 1); val cy = y(t + 2)
                f(t, column(min(ax, min(bx, cx))), row(min(ay, min(by, cy))), column(max(ax, max(bx, cx))), row(max(ay, max(by, cy))))
                t += 3
            }
        }
    }

    private fun column(x: Double) = floor((x - x0) / cell).toInt().coerceIn(0, nx - 1)
    private fun row(y: Double) = floor((y - y0) / cell).toInt().coerceIn(0, ny - 1)

    private fun corner(k: Int) = m.indexData.getInt(k * 4) * MeshModel.STRIDE
    private fun x(k: Int) = m.vertexData.getFloat(corner(k)).toDouble()
    private fun y(k: Int) = m.vertexData.getFloat(corner(k) + 4).toDouble()
    private fun z(k: Int) = m.vertexData.getFloat(corner(k) + 8).toDouble()

    /** The triangles near a place, some of them more than once. */
    private inline fun near(px: Double, py: Double, r: Double, f: (Int) -> Unit) {
        for (t in wide) f(t)
        if (px + r < x0 || py + r < y0 || px - r > x0 + nx * cell || py - r > y0 + ny * cell) return
        for (j in row(py - r)..row(py + r)) for (i in column(px - r)..column(px + r)) {
            for (k in starts[j * nx + i] until starts[j * nx + i + 1]) f(parts[k])
        }
    }

    private fun inHouse(px: Double, py: Double) = floors.any { px >= it[0] && py >= it[1] && px <= it[2] && py <= it[3] }

    /** The height of what carries a person at the place, not higher than [top]; null: nothing does. */
    fun floorAt(px: Double, py: Double, top: Double): Double? {
        var best = Double.NEGATIVE_INFINITY
        near(px, py, 0.0) { t ->
            val ax = x(t); val ay = y(t)
            val ux = x(t + 1) - ax; val uy = y(t + 1) - ay
            val vx = x(t + 2) - ax; val vy = y(t + 2) - ay
            val det = ux * vy - uy * vx
            if (abs(det) < 1e-9) return@near
            val qx = px - ax; val qy = py - ay
            val a = (qx * vy - qy * vx) / det
            val b = (ux * qy - uy * qx) / det
            if (a < -EDGE || b < -EDGE || a + b > 1.0 + EDGE) return@near
            val az = z(t)
            val uz = z(t + 1) - az
            val vz = z(t + 2) - az
            val h = az + a * uz + b * vz
            if (h > top || h <= best) return@near
            // steeper than one can stand on
            val nxx = uy * vz - uz * vy
            val nyy = uz * vx - ux * vz
            if (abs(det) < STEEP * sqrt(nxx * nxx + nyy * nyy + det * det)) return@near
            best = h
        }
        if (ground <= top && ground > best && (best == Double.NEGATIVE_INFINITY || !inHouse(px, py))) best = ground
        return best.takeIf { it != Double.NEGATIVE_INFINITY }
    }

    /** The lowest thing over a place that is higher than [from]; null: the sky. */
    fun overhead(px: Double, py: Double, from: Double): Double? {
        var best = Double.POSITIVE_INFINITY
        near(px, py, 0.0) { t ->
            val ax = x(t); val ay = y(t)
            val ux = x(t + 1) - ax; val uy = y(t + 1) - ay
            val vx = x(t + 2) - ax; val vy = y(t + 2) - ay
            val det = ux * vy - uy * vx
            if (abs(det) < 1e-9) return@near
            val a = ((px - ax) * vy - (py - ay) * vx) / det
            val b = (ux * (py - ay) - uy * (px - ax)) / det
            if (a < -EDGE || b < -EDGE || a + b > 1.0 + EDGE) return@near
            val az = z(t)
            val h = az + a * (z(t + 1) - az) + b * (z(t + 2) - az)
            if (h > from && h < best) best = h
        }
        return best.takeIf { it != Double.POSITIVE_INFINITY }
    }

    /** The floor under the feet, which are at [feet]: a gap between two boards is stepped over. */
    fun floorUnder(px: Double, py: Double, feet: Double): Double? {
        var best: Double? = null
        for ((dx, dy) in AROUND) floorAt(px + dx, py + dy, feet + STEP)?.let { if (best == null || it > best!!) best = it }
        return best
    }

    /** One who tries the way: each thread has its own, for the numbers in hand are kept in it. */
    inner class Steps {

        /** Free of walls: where a person at the place comes to stand, pushed off what is nearer than [RADIUS]; null: there is no room. */
        fun free(px: Double, py: Double, feet: Double, tall: Double = HEAD): DoubleArray? {
            var ax = px
            var ay = py
            val lo = feet + STEP
            val hi = feet + tall
            for (turn in 0 until TURNS) {
                var nearest = RADIUS
                var fromX = 0.0
                var fromY = 0.0
                near(ax, ay, RADIUS) { t ->
                    val d = distance(t, ax, ay, lo, hi, nearest)
                    if (d < nearest) {
                        nearest = d
                        fromX = atX
                        fromY = atY
                    }
                }
                if (nearest >= RADIUS - LET) return doubleArrayOf(ax, ay)
                // right on it there is no way that leads off
                if (nearest < 1e-6) return null
                val push = (RADIUS - nearest) / nearest
                ax += (ax - fromX) * push
                ay += (ay - fromY) * push
            }
            var left = Double.MAX_VALUE
            near(ax, ay, RADIUS) { t -> left = min(left, distance(t, ax, ay, lo, hi, RADIUS)) }
            return if (left >= RADIUS - TIGHT) doubleArrayOf(ax, ay) else null
        }

        /**
         * How high above the feet it is at the place where a person cannot stand upright though the legs have room, as under a beam
         * across a stair; null: it is not that what bars the way.
         */
        fun low(px: Double, py: Double, feet: Double): Double? {
            if (free(px, py, feet, STOOP) == null) return null
            val rim = (0 until 8).map { k -> RADIUS * kotlin.math.cos(k * Math.PI / 4) to RADIUS * kotlin.math.sin(k * Math.PI / 4) }
            return (rim + (0.0 to 0.0)).mapNotNull { (dx, dy) -> overhead(px + dx, py + dy, feet + STEP + 0.01) }.minOrNull()?.minus(feet)?.takeIf { it < HEAD + 0.05 }
        }

        private var atX = 0.0
        private var atY = 0.0
        private val ring = DoubleArray(18)
        private val cx = DoubleArray(3)
        private val cy = DoubleArray(3)
        private val cz = DoubleArray(3)

        /** How far in plan the part of a triangle between the heights [lo] and [hi] is; its nearest point is left in [atX], [atY]. */
        private fun distance(t: Int, px: Double, py: Double, lo: Double, hi: Double, most: Double): Double {
            val z0 = z(t); val z1 = z(t + 1); val z2 = z(t + 2)
            if (max(z0, max(z1, z2)) <= lo || min(z0, min(z1, z2)) >= hi) return Double.MAX_VALUE
            for (k in 0..2) {
                val c = corner(t + k)
                cx[k] = m.vertexData.getFloat(c).toDouble()
                cy[k] = m.vertexData.getFloat(c + 4).toDouble()
            }
            if (min(cx[0], min(cx[1], cx[2])) > px + most || max(cx[0], max(cx[1], cx[2])) < px - most) return Double.MAX_VALUE
            if (min(cy[0], min(cy[1], cy[2])) > py + most || max(cy[0], max(cy[1], cy[2])) < py - most) return Double.MAX_VALUE
            cz[0] = z0
            cz[1] = z1
            cz[2] = z2
            // what of its outline lies in the band
            var n = 0
            fun put(x: Double, y: Double) {
                ring[n * 2] = x
                ring[n * 2 + 1] = y
                n++
            }
            for (i in 0..2) {
                val j = (i + 1) % 3
                val a = cz[i]
                val b = cz[j]
                if (a in lo..hi) put(cx[i], cy[i])
                for (k in 0..1) {
                    val h = if ((k == 0) == (a < b)) lo else hi
                    if ((a < h && b > h) || (a > h && b < h)) {
                        val s = (h - a) / (b - a)
                        put(cx[i] + s * (cx[j] - cx[i]), cy[i] + s * (cy[j] - cy[i]))
                    }
                }
            }
            if (n == 0) return Double.MAX_VALUE
            var best = Double.MAX_VALUE
            var inside = n > 2
            var side = 0.0
            for (i in 0 until n) {
                val ax = ring[i * 2]; val ay = ring[i * 2 + 1]
                val j = (i + 1) % n
                val ux = ring[j * 2] - ax; val uy = ring[j * 2 + 1] - ay
                val qx = px - ax; val qy = py - ay
                val l = ux * ux + uy * uy
                val s = if (l < 1e-18) 0.0 else ((qx * ux + qy * uy) / l).coerceIn(0.0, 1.0)
                val d = hypot(qx - s * ux, qy - s * uy)
                if (d < best) {
                    best = d
                    atX = ax + s * ux
                    atY = ay + s * uy
                }
                val turn = ux * qy - uy * qx
                if (abs(turn) > 1e-12) {
                    if (side == 0.0) side = turn else if (side * turn < 0) inside = false
                }
            }
            if (inside && side != 0.0) {
                // a sloping soffit overhead: there is no edge to be pushed off
                atX = px
                atY = py
                return 0.0
            }
            return best
        }

        /** One step from a place where a person stands, at most [STRIDE] long; null: the way is barred, or there is nothing to stand on. */
        fun step(from: DoubleArray, x: Double, y: Double): DoubleArray? {
            val p = free(x, y, from[2]) ?: return null
            val z = floorUnder(p[0], p[1], from[2]) ?: return null
            if (z < from[2] - STEP) return null
            // up a step there has to be room too
            if (z > from[2] + 0.02 && free(p[0], p[1], z) == null) return null
            return doubleArrayOf(p[0], p[1], z)
        }

        /** Whether one walks straight from [a] to [b] without having to go round anything. */
        fun straight(a: DoubleArray, b: DoubleArray): Boolean {
            var at = a
            val n = max(1, ceil(hypot(b[0] - a[0], b[1] - a[1]) / STRIDE).toInt())
            for (i in 1..n) {
                val x = a[0] + (b[0] - a[0]) * i / n
                val y = a[1] + (b[1] - a[1]) * i / n
                at = step(at, x, y) ?: return false
                if (hypot(at[0] - x, at[1] - y) > LET + 0.02) return false
            }
            return abs(at[2] - b[2]) < STEP
        }

        /**
         * The way from [a] to [b], through doors and over stairs: the corners of it, without [a]. When [b] cannot be reached it ends
         * where one comes nearest to it; null: no step nearer.
         */
        fun way(a: DoubleArray, b: DoubleArray): List<DoubleArray>? {
            if (straight(a, b)) return listOf(b)
            class Node(val p: DoubleArray, val i: Int, val j: Int, val done: Double, val before: Node?) {
                val left = sqrt((b[0] - p[0]) * (b[0] - p[0]) + (b[1] - p[1]) * (b[1] - p[1]) + 4 * (b[2] - p[2]) * (b[2] - p[2]))
            }
            val open = java.util.PriorityQueue<Node>(compareBy { it.done + it.left })
            val seen = HashMap<Long, Double>()
            fun key(i: Int, j: Int, z: Double) = ((i + 100_000).toLong() shl 40) or ((j + 100_000).toLong() shl 20) or (floor(z / LEVEL).toLong() + 1000)
            val start = Node(a, 0, 0, 0.0, null)
            open += start
            seen[key(0, 0, a[2])] = 0.0
            var best = start
            var tried = 0
            while (open.isNotEmpty() && tried++ < MOST_NODES) {
                val at = open.poll()!!
                if (at.left < best.left) best = at
                if (at.left < GRID) break
                if (seen[key(at.i, at.j, at.p[2])]!! < at.done) continue
                for ((di, dj) in SIDES) {
                    val i = at.i + di
                    val j = at.j + dj
                    val x = a[0] + i * GRID
                    val y = a[1] + j * GRID
                    val long = if (di != 0 && dj != 0) GRID * 1.41421356 else GRID
                    val middle = step(at.p, 0.5 * (at.p[0] + x), 0.5 * (at.p[1] + y)) ?: continue
                    val p = step(middle, x, y) ?: continue
                    if (hypot(p[0] - x, p[1] - y) > 0.45 * GRID) continue
                    val k = key(i, j, p[2])
                    val done = at.done + long
                    if ((seen[k] ?: Double.MAX_VALUE) <= done + 1e-9) continue
                    seen[k] = done
                    open += Node(p, i, j, done, at)
                }
            }
            if (best === start || start.left - best.left < GRID) return null
            val all = generateSequence(best) { it.before }.map { it.p }.toList().asReversed()
            val out = ArrayList<DoubleArray>()
            var i = 0
            while (i < all.size - 1) {
                // the farthest one that is reached without a corner
                var j = i + 1
                var far = min(all.size - 1, i + LOOK_AHEAD)
                while (far > j) {
                    if (straight(all[i], all[far])) {
                        j = far
                        break
                    }
                    far -= max(1, (far - i) / 4)
                }
                out += all[j]
                i = j
            }
            if (best.left < GRID && straight(out.last(), b)) out += b
            return out
        }

        /** A place to stand on a floor between the heights [lo] and [hi], the nearest to [x], [y]; null: there is none. */
        fun standing(x: Double, y: Double, lo: Double, hi: Double): DoubleArray? {
            fun at(px: Double, py: Double): DoubleArray? {
                val z = floorAt(px, py, hi)?.takeIf { it >= lo } ?: return null
                return free(px, py, z)?.takeIf { hypot(it[0] - px, it[1] - py) < 0.01 }?.let { doubleArrayOf(px, py, z) }
            }
            at(x, y)?.let { return it }
            val reach = ceil(hypot(m.hi[0] - m.lo[0].toDouble(), m.hi[1] - m.lo[1].toDouble()) / ROUND).toInt().coerceAtMost(MOST_ROUND)
            for (r in 1..reach) {
                val n = 8 * r
                var best: DoubleArray? = null
                var off = Double.MAX_VALUE
                for (k in 0 until n) {
                    // the edge of a square round the place
                    val side = k / (2 * r)
                    val s = (k % (2 * r) - r) * ROUND
                    val e = r * ROUND
                    val (dx, dy) = when (side) { 0 -> s to -e; 1 -> e to s; 2 -> -s to e; else -> -e to -s }
                    val d = hypot(dx, dy)
                    if (d < off) at(x + dx, y + dy)?.let {
                        best = it
                        off = d
                    }
                }
                best?.let { return it }
            }
            return null
        }
    }

    companion object {
        /** Half the width of a person: a door leaf of 0.7 m lets one through. */
        const val RADIUS = 0.25

        /** What is not higher than this is stepped on. */
        const val STEP = 0.45
        const val HEAD = 1.8
        const val EYE = 1.6

        /** With the head down. */
        const val STOOP = 1.1

        /** The longest step that is judged at once, much less than the radius. */
        const val STRIDE = 0.1

        private const val CELL = 1.0
        private const val MOST_CELLS = 1_000_000.0
        private const val WIDE = 4096L

        /** At a common edge of two triangles one of them carries. */
        private const val EDGE = 1e-6

        /** The cosine of 60 degrees. */
        private const val STEEP = 0.5
        private const val TURNS = 6
        private const val LET = 0.005
        private const val TIGHT = 0.03

        private val AROUND = listOf(0.0 to 0.0, 0.12 to 0.0, -0.12 to 0.0, 0.0 to 0.12, 0.0 to -0.12)
        private val SIDES = listOf(1 to 0, -1 to 0, 0 to 1, 0 to -1, 1 to 1, 1 to -1, -1 to 1, -1 to -1)

        private const val GRID = 0.2
        private const val LEVEL = 0.5
        private const val MOST_NODES = 60_000
        private const val LOOK_AHEAD = 60
        private const val ROUND = 0.25
        private const val MOST_ROUND = 200
    }
}
