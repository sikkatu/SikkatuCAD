// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

/** Linetype patterns of the scene (`lt`: drawing units, positive dash, negative gap, zero dot) for a dash effect. */
object LinePattern {
    /** The shortest period that is drawn, in pixels: a pattern that would come out smaller is enlarged, so a dashed line never looks solid. */
    const val MIN_PERIOD_PX = 14.0

    /**
     * The on / off lengths in pixels for `DashPathEffect`, or null for a solid line (no pattern, no length at all).
     * [pxPerUnit]: pixels of one drawing unit on the screen; [dotPx]: the length of a dot.
     */
    fun intervals(pattern: List<Double>?, pxPerUnit: Double, dotPx: Double = 2.0, minPeriodPx: Double = MIN_PERIOD_PX): FloatArray? {
        if (pattern == null || pattern.isEmpty() || !pxPerUnit.isFinite() || pxPerUnit <= 0.0) return null
        val total = pattern.sumOf { Math.abs(it) }
        if (!total.isFinite() || total <= 0.0) return null
        val k = maxOf(pxPerUnit, minPeriodPx / total)
        // A list of (on, length in px); the same kind next to each other becomes one.
        val parts = ArrayList<Pair<Boolean, Double>>()
        for (e in pattern) {
            val on = e >= 0.0
            val len = if (e == 0.0) dotPx else Math.abs(e) * k
            if (len <= 0.0) continue
            if (parts.isNotEmpty() && parts.last().first == on) {
                parts[parts.size - 1] = on to (parts.last().second + len)
            } else {
                parts += on to len
            }
        }
        if (parts.none { !it.first } || parts.none { it.first }) return null
        // DashPathEffect starts with "on" and needs pairs.
        if (!parts.first().first) parts.add(0, true to 0.01)
        if (parts.last().first) parts += false to 0.01
        val out = FloatArray(parts.size)
        for (i in parts.indices) out[i] = parts[i].second.toFloat()
        return out
    }

    /** Keeps one copy of each pattern, so a scene with thousands of dashed lines holds a handful of lists. */
    class Interner {
        private val seen = HashMap<List<Double>, List<Double>>()
        fun of(pattern: List<Double>): List<Double> = seen.getOrPut(pattern) { pattern }
    }
}
