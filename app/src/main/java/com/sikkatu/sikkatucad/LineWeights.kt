// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * How thick a line is drawn on the screen. A weight is in 1/100 mm, as in the file (the core reports it as `lw` and
 * leaves the key out for the default 0.25 mm). The screen has no millimetres of its own, so the weights are shown
 * in proportion: the default weight is the stroke the canvas always had, a weight twice as big is twice as thick,
 * and a hairline (0) is still one pixel. The thickness does not change with the zoom, as in AutoCAD.
 */
object LineWeights {
    /** The default weight, 0.25 mm. */
    const val DEFAULT = 25

    /** The stroke of the default weight, in pixels (what the canvas drew before weights were shown). */
    const val BASE_PX = 2f

    /** The thickest stroke of a weight, in pixels: 2.11 mm is the largest weight a drawing has. */
    const val MAX_PX = 14f

    /** The stroke of [weight] (1/100 mm) in pixels. A negative weight (by layer, by block) is the default one. */
    fun strokePx(weight: Int): Float {
        if (weight < 0) return BASE_PX
        return (BASE_PX * weight / DEFAULT).coerceIn(1f, MAX_PX)
    }

    /**
     * The stroke of a polyline: its own weight, or its geometric width (in drawing units, [geomWidth]; 0 = none)
     * when that is wider on the screen at [pxPerUnit] pixels per unit.
     */
    fun polylinePx(weight: Int, geomWidth: Double, pxPerUnit: Double): Float {
        val own = strokePx(weight)
        if (geomWidth <= 0.0 || !geomWidth.isFinite() || !pxPerUnit.isFinite()) return own
        return maxOf(own, (geomWidth * pxPerUnit).toFloat().coerceAtMost(MAX_PX * 3))
    }

    /** True when a line of [weight] and [geomWidth] is drawn with the plain stroke, so the shared paint will do. */
    fun isPlain(weight: Int, geomWidth: Double): Boolean = (weight < 0 || weight == DEFAULT) && geomWidth <= 0.0
}
