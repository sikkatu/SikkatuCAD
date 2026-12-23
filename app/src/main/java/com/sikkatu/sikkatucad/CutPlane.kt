// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt
import org.json.JSONArray
import org.json.JSONObject

/**
 * A plane that cuts the model on the screen: what lies beyond it, where [normal] (of unit length) points, is not drawn.
 * [at] is its place along the normal, in the frame that its user works in: of the world (kept, sent to the core) or of
 * the mesh, whose centre is at 0 (drawn, touched). Pure Kotlin, unit-tested on the JVM.
 */
class CutPlane(val normal: DoubleArray, val at: Double) {

    /** How deep a point lies in what is kept; below 0 it is cut away. */
    fun depth(x: Double, y: Double, z: Double): Double = at - (normal[0] * x + normal[1] * y + normal[2] * z)

    /** Nothing of the box is left. */
    fun removes(lo: FloatArray, hi: FloatArray): Boolean = at < reach(normal, lo, hi).start

    /** The same plane told from the other centre: from the mesh to the world with [by] = 1, back with -1. */
    fun moved(centre: DoubleArray, by: Int): CutPlane = CutPlane(normal, at + by * dot(normal, centre))

    /** The same place, the other side goes. */
    fun turnedOver(): CutPlane = CutPlane(DoubleArray(3) { -normal[it] }, -at)

    /** As the core takes it (`section`), told in the world. */
    fun json(): JSONObject = JSONObject().put("normal", JSONArray().put(normal[0]).put(normal[1]).put(normal[2])).put("at", at)

    fun encode(): String = (normal.toList() + at).joinToString(" ")

    /** Where the plane goes through the box: the corners of a flat figure in their order; empty when it goes past it. */
    fun outline(lo: FloatArray, hi: FloatArray): List<DoubleArray> {
        fun corner(k: Int) = DoubleArray(3) { (if (k shr it and 1 == 0) lo[it] else hi[it]).toDouble() }
        val points = ArrayList<DoubleArray>()
        for (a in 0..7) for (axis in 0..2) {
            if (a shr axis and 1 != 0) continue
            val p = corner(a)
            val q = corner(a or (1 shl axis))
            val (dp, dq) = depth(p[0], p[1], p[2]) to depth(q[0], q[1], q[2])
            if ((dp < 0) == (dq < 0)) continue
            val t = dp / (dp - dq)
            points += DoubleArray(3) { p[it] + (q[it] - p[it]) * t }
        }
        if (points.size < 3) return emptyList()
        val c = DoubleArray(3) { k -> points.sumOf { it[k] } / points.size }
        val u = points.map { p -> DoubleArray(3) { p[it] - c[it] } }.maxBy { dot(it, it) }
        val v = cross(normal, u)
        return points.sortedBy { p -> DoubleArray(3) { p[it] - c[it] }.let { d -> atan2(dot(d, v) / sqrt(dot(v, v)), dot(d, u) / sqrt(dot(u, u))) } }
    }

    companion object {
        /** A level cut: what is above [z] goes. */
        fun level(z: Double) = CutPlane(doubleArrayOf(0.0, 0.0, 1.0), z)

        fun decode(text: String): CutPlane? {
            val n = text.split(' ').mapNotNull { it.toDoubleOrNull()?.takeIf(Double::isFinite) }
            return if (n.size == 4 && abs(n[0] * n[0] + n[1] * n[1] + n[2] * n[2] - 1.0) < 1e-6) CutPlane(doubleArrayOf(n[0], n[1], n[2]), n[3]) else null
        }

        fun dot(a: DoubleArray, b: DoubleArray): Double = a[0] * b[0] + a[1] * b[1] + a[2] * b[2]

        fun cross(a: DoubleArray, b: DoubleArray) =
            doubleArrayOf(a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])

        /** From where to where the box reaches along a direction. */
        fun reach(n: DoubleArray, lo: FloatArray, hi: FloatArray): ClosedFloatingPointRange<Double> {
            var a = 0.0
            var b = 0.0
            for (k in 0..2) {
                val (p, q) = n[k] * lo[k] to n[k] * hi[k]
                a += minOf(p, q)
                b += maxOf(p, q)
            }
            return a..b
        }

        /**
         * The direction in which the walls of the model run, as an angle from the x axis in radians, 0 up to a quarter turn:
         * the one that most of the upright surface follows. A house that is turned on its plot is cut along its own walls.
         */
        fun runOf(m: MeshModel): Double {
            val vb = m.vertexData
            val ib = m.indexData
            val share = DoubleArray(BINS)
            val sums = Array(BINS) { DoubleArray(2) }
            for (i in 0 until m.indexCount / 3) {
                val p = Array(3) { k ->
                    val o = ib.getInt((i * 3 + k) * 4) * MeshModel.STRIDE
                    doubleArrayOf(vb.getFloat(o).toDouble(), vb.getFloat(o + 4).toDouble(), vb.getFloat(o + 8).toDouble())
                }
                val n = cross(DoubleArray(3) { p[1][it] - p[0][it] }, DoubleArray(3) { p[2][it] - p[0][it] })
                val area = sqrt(dot(n, n))
                if (area < 1e-9 || abs(n[2]) > 0.05 * area) continue
                // four times the angle: a wall and the one across it, seen from either side, count as one direction
                val four = 4 * atan2(n[1], n[0])
                val turn = ((four / (2 * Math.PI)) % 1.0 + 1.0) % 1.0
                val bin = ((turn * BINS).toInt()).coerceIn(0, BINS - 1)
                share[bin] += area
                sums[bin][0] += area * cos(four)
                sums[bin][1] += area * sin(four)
            }
            // a direction on the border of two bins counts in both
            val best = (0 until BINS).maxBy { share[it] + share[(it + 1) % BINS] }
            val x = sums[best][0] + sums[(best + 1) % BINS][0]
            val y = sums[best][1] + sums[(best + 1) % BINS][1]
            if (x == 0.0 && y == 0.0) return 0.0
            val angle = atan2(y, x) / 4
            return if (angle < -1e-9) angle + Math.PI / 2 else maxOf(angle, 0.0)
        }

        private const val BINS = 90
    }
}
