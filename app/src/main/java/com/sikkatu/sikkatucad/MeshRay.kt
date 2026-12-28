// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/**
 * Where a ray meets the model: the point of the 3D view that a finger or a cursor is on, for a measurement.
 *
 * The triangles are the ones the GPU draws ([MeshModel]: vertices already in the world, relative to the model centre), so
 * the point is the one that the person sees. Plain loops over the buffers, walking the elements in the order of the index
 * buffer and rejecting a whole element by its box, so that a house costs a few milliseconds; it runs off the UI thread.
 * Glass and other translucent elements count only when nothing solid lies on the ray (a click through a window is a click
 * on the wall behind it). Pure Kotlin, unit-tested on the JVM.
 */
object MeshRay {

    /**
     * [t] is the distance along the ray, [point] the hit (centre-relative), [v0], [v1], [v2] the vertices of the triangle,
     * [element] the id of what is hit.
     */
    class Hit(val t: Double, val point: DoubleArray, val v0: Int, val v1: Int, val v2: Int, val translucent: Boolean, val element: Int)

    /**
     * The first hit of the ray `[o + t d]` ([d] of unit length) with the model, or null. [cuts]: the planes (centre-relative)
     * beyond which nothing is drawn, so nothing can be hit there either; [touches]: whether an element can be hit at all.
     */
    fun cast(m: MeshModel, o: DoubleArray, d: DoubleArray, cuts: List<CutPlane> = emptyList(), touches: (Int) -> Boolean = { true }): Hit? {
        var solid: Hit? = null
        var glass: Hit? = null
        var first = 0
        for (e in m.elements) {
            val n = e.triangleCount * 3
            val at = first
            first += n
            if (n == 0 || !touches(e.id) || cuts.any { it.removes(e.lo, e.hi) }) continue
            val limit = if (e.transparent) glass?.t else solid?.t
            if (!boxHit(e.lo, e.hi, o, d, limit ?: Double.POSITIVE_INFINITY)) continue
            val hit = triangles(m, at, n, o, d, cuts, limit, e.transparent, e.id) ?: continue
            if (e.transparent) glass = hit else solid = hit
        }
        return solid ?: glass
    }

    /**
     * What a finger can mean, by id: the elements on the first of [rays] (`[ox, oy, oz, dx, dy, dz]`) from the eye on, then those that
     * only the other rays meet, which go past beside it. Bars are left out: they have a way of their own to be gone through.
     */
    fun along(m: MeshModel, rays: List<DoubleArray>, cuts: List<CutPlane> = emptyList(), touches: (Int) -> Boolean = { true }): List<Int> {
        val out = LinkedHashSet<Int>()
        for (r in rays) {
            val o = doubleArrayOf(r[0], r[1], r[2])
            val d = doubleArrayOf(r[3], r[4], r[5])
            val met = ArrayList<Pair<Double, Int>>()
            var first = 0
            for (e in m.elements) {
                val n = e.triangleCount * 3
                val at = first
                first += n
                if (n == 0 || e.sides > 0 || e.id in out || !touches(e.id) || cuts.any { it.removes(e.lo, e.hi) }) continue
                if (!boxHit(e.lo, e.hi, o, d, Double.POSITIVE_INFINITY)) continue
                triangles(m, at, n, o, d, cuts, null, e.transparent, e.id)?.let { met += it.t to e.id }
            }
            met.sortedBy { it.first }.mapTo(out) { it.second }
        }
        return out.toList()
    }

    private fun triangles(
        m: MeshModel, firstIndex: Int, count: Int, o: DoubleArray, d: DoubleArray, cuts: List<CutPlane>, below: Double?, translucent: Boolean, element: Int,
    ): Hit? {
        val vb = m.vertexData
        val ib = m.indexData
        var bestT = below ?: Double.POSITIVE_INFINITY
        var best: Hit? = null
        var i = firstIndex
        val end = firstIndex + count
        while (i < end) {
            val a = ib.getInt(i * 4)
            val b = ib.getInt((i + 1) * 4)
            val c = ib.getInt((i + 2) * 4)
            i += 3
            val ao = a * MeshModel.STRIDE
            val bo = b * MeshModel.STRIDE
            val co = c * MeshModel.STRIDE
            val ax = vb.getFloat(ao).toDouble(); val ay = vb.getFloat(ao + 4).toDouble(); val az = vb.getFloat(ao + 8).toDouble()
            val e1x = vb.getFloat(bo) - ax; val e1y = vb.getFloat(bo + 4) - ay; val e1z = vb.getFloat(bo + 8) - az
            val e2x = vb.getFloat(co) - ax; val e2y = vb.getFloat(co + 4) - ay; val e2z = vb.getFloat(co + 8) - az
            // Moeller-Trumbore, both faces
            val px = d[1] * e2z - d[2] * e2y
            val py = d[2] * e2x - d[0] * e2z
            val pz = d[0] * e2y - d[1] * e2x
            val det = e1x * px + e1y * py + e1z * pz
            if (abs(det) < 1e-12) continue
            val inv = 1.0 / det
            val tx = o[0] - ax; val ty = o[1] - ay; val tz = o[2] - az
            val u = (tx * px + ty * py + tz * pz) * inv
            if (u < 0.0 || u > 1.0) continue
            val qx = ty * e1z - tz * e1y
            val qy = tz * e1x - tx * e1z
            val qz = tx * e1y - ty * e1x
            val v = (d[0] * qx + d[1] * qy + d[2] * qz) * inv
            if (v < 0.0 || u + v > 1.0) continue
            val t = (e2x * qx + e2y * qy + e2z * qz) * inv
            if (t <= 1e-9 || t >= bestT) continue
            val hit = doubleArrayOf(o[0] + t * d[0], o[1] + t * d[1], o[2] + t * d[2])
            if (cuts.any { it.depth(hit[0], hit[1], hit[2]) < 0.0 }) continue
            bestT = t
            best = Hit(t, hit, a, b, c, translucent, element)
        }
        return best
    }

    /** The slab test: does the ray meet the box before [limit]? */
    private fun boxHit(lo: FloatArray, hi: FloatArray, o: DoubleArray, d: DoubleArray, limit: Double): Boolean {
        var t0 = 0.0
        var t1 = limit
        for (k in 0..2) {
            val l = lo[k].toDouble()
            val h = hi[k].toDouble()
            if (abs(d[k]) < 1e-12) {
                if (o[k] < l || o[k] > h) return false
            } else {
                val a = (l - o[k]) / d[k]
                val b = (h - o[k]) / d[k]
                t0 = max(t0, min(a, b))
                t1 = min(t1, max(a, b))
                if (t0 > t1) return false
            }
        }
        return true
    }

    /**
     * The corner of the hit triangle that lies within [radius] (world units) of the hit, nearest first; the hit point itself
     * when no corner is that near. A finger lands on a corner of a wall without being exact.
     */
    fun snap(m: MeshModel, hit: Hit, radius: Double): DoubleArray {
        var best: DoubleArray? = null
        var bestD = radius
        for (v in intArrayOf(hit.v0, hit.v1, hit.v2)) {
            val o = v * MeshModel.STRIDE
            val x = m.vertexData.getFloat(o).toDouble()
            val y = m.vertexData.getFloat(o + 4).toDouble()
            val z = m.vertexData.getFloat(o + 8).toDouble()
            val dd = Math.sqrt((x - hit.point[0]) * (x - hit.point[0]) + (y - hit.point[1]) * (y - hit.point[1]) + (z - hit.point[2]) * (z - hit.point[2]))
            if (dd <= bestD) {
                bestD = dd
                best = doubleArrayOf(x, y, z)
            }
        }
        return best ?: hit.point
    }

    /** The direction in which the hit surface looks, on the side that the ray [d] came from; of unit length. */
    fun normal(m: MeshModel, hit: Hit, d: DoubleArray): DoubleArray {
        fun at(v: Int) = DoubleArray(3) { m.vertexData.getFloat(v * MeshModel.STRIDE + it * 4).toDouble() }
        val a = at(hit.v0)
        val n = CutPlane.cross(at(hit.v1).let { p -> DoubleArray(3) { p[it] - a[it] } }, at(hit.v2).let { p -> DoubleArray(3) { p[it] - a[it] } })
        val long = Math.sqrt(CutPlane.dot(n, n)) * if (CutPlane.dot(n, d) > 0) -1 else 1
        return DoubleArray(3) { n[it] / long }
    }

    /** True when [snap] moved the point to a corner. */
    fun isCorner(hit: Hit, p: DoubleArray): Boolean = p !== hit.point
}
