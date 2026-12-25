// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.sqrt
import org.json.JSONArray
import org.json.JSONObject

/**
 * The axes of the building (`grid_axes`), in the space of the mesh. [line]: as the file has the axis; [drawn]: with its
 * ends out of the building, as a plan shows it. Pure Kotlin, unit-tested on the JVM.
 */
class GridAxis(val tag: String, val line: List<DoubleArray>, val drawn: List<DoubleArray>)

object GridAxes {
    fun parse(reply: JSONObject, centre: DoubleArray): List<GridAxis> {
        fun points(a: JSONArray): List<DoubleArray> = List(a.length()) { i -> a.getJSONArray(i).let { p -> DoubleArray(3) { p.getDouble(it) - centre[it] } } }
        val all = reply.optJSONArray("axes") ?: return emptyList()
        return List(all.length()) { all.getJSONObject(it) }
            .map { GridAxis(it.optString("tag"), points(it.getJSONArray("points")), points(it.getJSONArray("drawn"))) }
            .filter { it.line.size > 1 && it.drawn.size > 1 }
    }

    /** The lines and the tags at both ends; [level]: they lie on this height, that of the cut. */
    fun marks(axes: List<GridAxis>, level: Double?): List<OverlayItem> = axes.flatMap { a ->
        val at = a.drawn.map { p -> doubleArrayOf(p[0], p[1], level ?: p[2]) }
        val ends = if (a.tag.isEmpty()) emptyList() else listOf(at.first(), at.last()).map { OverlayItem.Label(it, a.tag, OverlayStyle.AXIS) }
        listOf(OverlayItem.Poly(at, OverlayStyle.AXIS)) + ends
    }

    /**
     * The point [p] moved sideways onto an axis no further than [radius] from it, and onto the crossing of two when both
     * are that near; null when none is. An axis stands as a plane through the building, so the height of the point stays.
     */
    fun snap(axes: List<GridAxis>, p: DoubleArray, radius: Double): DoubleArray? {
        val near = ArrayList<Pair<Double, DoubleArray>>() // how far, and the point with the direction of the axis there
        for (a in axes) {
            var best: Pair<Double, DoubleArray>? = null
            for (i in 1 until a.drawn.size) {
                val s = a.drawn[i - 1]
                val dx = a.drawn[i][0] - s[0]
                val dy = a.drawn[i][1] - s[1]
                val long = hypot(dx, dy)
                if (long < 1e-9) continue
                val t = (((p[0] - s[0]) * dx + (p[1] - s[1]) * dy) / (long * long)).coerceIn(0.0, 1.0)
                val x = s[0] + dx * t
                val y = s[1] + dy * t
                val far = hypot(p[0] - x, p[1] - y)
                if (far <= radius && far < (best?.first ?: Double.MAX_VALUE)) best = far to doubleArrayOf(x, y, dx / long, dy / long)
            }
            best?.let { near += it }
        }
        near.sortBy { it.first }
        val first = near.firstOrNull()?.second ?: return null
        for ((_, second) in near.drop(1)) {
            val turn = first[2] * second[3] - first[3] * second[2]
            if (abs(turn) < 0.05) continue
            val t = ((second[0] - first[0]) * second[3] - (second[1] - first[1]) * second[2]) / turn
            val x = first[0] + first[2] * t
            val y = first[1] + first[3] * t
            if (hypot(p[0] - x, p[1] - y) <= radius * sqrt(2.0)) return doubleArrayOf(x, y, p[2])
        }
        return doubleArrayOf(first[0], first[1], p[2])
    }
}
