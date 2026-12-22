// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * How far the sheet of a drawing may be moved over the screen: the arithmetic of [DxfCanvasView], in pixels, without
 * Android (tested on the JVM).
 *
 * The drawing takes [content] pixels of a canvas of `size` pixels. Without a move it stands in the middle, or [EDGE]
 * pixels from the left and from the bottom when it is larger than the canvas; `x` of the drawing grows to the right and `y`
 * up, while a move is counted as the screen counts it, right and down. So the two directions have limits of their own: a
 * tall sheet is pulled down to see its top.
 */
object SheetPan {
    /** The empty edge around a drawing that fills the screen. */
    const val EDGE = 32.0

    /** From the left edge (or from the bottom one) to the drawing, before any move. */
    fun offset(size: Int, content: Double): Double = ((size - content) / 2.0).coerceAtLeast(EDGE)

    /**
     * How much of the drawing stays on the screen however it is moved: a quarter of the canvas, or all of a smaller
     * drawing. Every place of the drawing can be brought to the middle, and it cannot be lost beyond an edge.
     */
    private fun kept(size: Int, content: Double): Double = minOf(content, size / 4.0)

    /** The moves allowed along the width: from the farthest left to the farthest right. */
    fun limitsX(size: Int, content: Double): ClosedFloatingPointRange<Double> {
        val keep = kept(size, content)
        val offset = offset(size, content)
        return (keep - offset - content)..(size - keep - offset)
    }

    /** The moves allowed along the height: from the farthest up to the farthest down. */
    fun limitsY(size: Int, content: Double): ClosedFloatingPointRange<Double> {
        val x = limitsX(size, content)
        return -x.endInclusive..-x.start
    }
}
