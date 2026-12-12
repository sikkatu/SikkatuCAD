// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * The shapes of the ghost of what is not in the model yet: the box of an element that is being placed, the pieces of
 * a run that is being drawn, the mark of the point a finger is at. Triangles and lines as flat lists of x, y, z
 * (centre-relative metres, like the model), three numbers a vertex; the 3D view draws them in the ghost's colour.
 * Pure Kotlin: tested on the JVM.
 */
class PreviewShapes {

    private val tris = ArrayList<Float>()
    private val lines = ArrayList<Float>()

    val triangles: FloatArray get() = tris.toFloatArray()
    val edges: FloatArray get() = lines.toFloatArray()
    val isEmpty: Boolean get() = tris.isEmpty() && lines.isEmpty()

    /**
     * A box standing on the plane z = [z0], its middle at ([cx], [cy]), [sx] by [sy] by [sz], turned by [deg]
     * (counter-clockwise seen from above) about its middle: the place an element of that size will take.
     */
    fun box(cx: Double, cy: Double, z0: Double, sx: Double, sy: Double, sz: Double, deg: Double = 0.0): PreviewShapes {
        val (c, s) = Math.toRadians(deg).let { cos(it) to sin(it) }
        val hx = abs(sx) / 2
        val hy = abs(sy) / 2
        val h = abs(sz)
        fun corner(i: Int): DoubleArray {
            val x = if (i and 1 == 0) -hx else hx
            val y = if (i and 2 == 0) -hy else hy
            val z = if (i and 4 == 0) 0.0 else h
            return doubleArrayOf(cx + c * x - s * y, cy + s * x + c * y, z0 + z)
        }
        solid(Array(8) { corner(it) })
        return this
    }

    /**
     * A straight piece of a run from [a] to [b] (x, y, z), [w] wide and [h] high across it (a pipe: its diameter
     * both ways), at least [MIN_SIDE] so that a thin pipe still shows.
     */
    fun piece(a: DoubleArray, b: DoubleArray, w: Double, h: Double): PreviewShapes {
        val ux = b[0] - a[0]
        val uy = b[1] - a[1]
        val uz = b[2] - a[2]
        val len = sqrt(ux * ux + uy * uy + uz * uz)
        if (len < 1e-6) return this
        val u = doubleArrayOf(ux / len, uy / len, uz / len)
        // across: horizontal and square to the piece; a vertical piece takes the x axis
        var v = doubleArrayOf(-u[1], u[0], 0.0)
        val vl = sqrt(v[0] * v[0] + v[1] * v[1])
        v = if (vl < 1e-6) doubleArrayOf(1.0, 0.0, 0.0) else doubleArrayOf(v[0] / vl, v[1] / vl, 0.0)
        val up = doubleArrayOf(u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0])
        val hw = maxOf(abs(w), MIN_SIDE) / 2
        val hh = maxOf(abs(h), MIN_SIDE) / 2
        fun corner(i: Int): DoubleArray {
            val end = if (i and 1 == 0) a else b
            val sv = if (i and 2 == 0) -hw else hw
            val su = if (i and 4 == 0) -hh else hh
            return DoubleArray(3) { k -> end[k] + v[k] * sv + up[k] * su }
        }
        solid(Array(8) { corner(it) })
        return this
    }

    /** A cross of three lines [r] long each way through ([x], [y], [z]): where the finger is. */
    fun mark(x: Double, y: Double, z: Double, r: Double): PreviewShapes {
        line(doubleArrayOf(x - r, y, z), doubleArrayOf(x + r, y, z))
        line(doubleArrayOf(x, y - r, z), doubleArrayOf(x, y + r, z))
        line(doubleArrayOf(x, y, z), doubleArrayOf(x, y, z + 2 * r))
        return this
    }

    fun line(a: DoubleArray, b: DoubleArray): PreviewShapes {
        for (p in listOf(a, b)) for (k in 0..2) lines.add(p[k].toFloat())
        return this
    }

    /**
     * Eight corners numbered by bits (bit 0: x or along, bit 1: y or across, bit 2: up): twelve triangles and the
     * twelve edges.
     */
    private fun solid(p: Array<DoubleArray>) {
        val faces = arrayOf(
            intArrayOf(0, 1, 3, 2), intArrayOf(4, 6, 7, 5), // bottom, top
            intArrayOf(0, 4, 5, 1), intArrayOf(2, 3, 7, 6), // the sides
            intArrayOf(0, 2, 6, 4), intArrayOf(1, 5, 7, 3),
        )
        for (f in faces) {
            for (i in intArrayOf(f[0], f[1], f[2], f[0], f[2], f[3])) for (k in 0..2) tris.add(p[i][k].toFloat())
        }
        val edges = arrayOf(0 to 1, 1 to 3, 3 to 2, 2 to 0, 4 to 5, 5 to 7, 7 to 6, 6 to 4, 0 to 4, 1 to 5, 2 to 6, 3 to 7)
        for ((i, j) in edges) line(p[i], p[j])
    }

    companion object {
        /** The thinnest side of a piece of a run as the ghost draws it, metres. */
        const val MIN_SIDE = 0.04
    }
}
