// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * С22: how the canvas draws one row of a drawing's text. The core gives the row already placed by the alignment of the
 * file: `position` is the left end of its baseline, `height` the height of a capital, `width` (when the place depended
 * on it) the width the core laid the row out with. The canvas draws its own font, so it makes its capitals as high as
 * the file says and stretches the row to the core's width: the text then sits where the core, the 3D view and the
 * picture of `view` put it. Pure arithmetic, no Android, tested on the JVM.
 */
object DrawingText {
    /** Capitals smaller than this on the screen are not drawn as letters (a thin frame shows where the row is). */
    const val MIN_CAP_PX = 3.0

    /** Below this even the frame is left out: the row is less than a pixel high. */
    const val MIN_FRAME_PX = 1.0

    /** How a row is drawn at a zoom. */
    enum class Look { NONE, FRAME, LETTERS }

    fun look(capPx: Double): Look = when {
        !capPx.isFinite() || capPx < MIN_FRAME_PX -> Look.NONE
        capPx < MIN_CAP_PX -> Look.FRAME
        else -> Look.LETTERS
    }

    /**
     * The text size (em) of a font whose capitals are [capRatio] of its em, so that its capitals are [capPx] high.
     */
    fun textSize(capPx: Double, capRatio: Double): Float {
        val r = if (capRatio.isFinite() && capRatio > 0.05) capRatio else DEFAULT_CAP_RATIO
        return (capPx / r).toFloat()
    }

    /**
     * How much the row is stretched along itself: the core's width over the width of the screen's font, both in
     * pixels; 1 without a width of the core (a row on its left baseline keeps the font as it comes).
     */
    fun scaleX(coreWidthPx: Double?, ownWidthPx: Double): Float {
        if (coreWidthPx == null || !coreWidthPx.isFinite() || coreWidthPx <= 0.0) return 1f
        if (!ownWidthPx.isFinite() || ownWidthPx <= 1e-6) return 1f
        return (coreWidthPx / ownWidthPx).toFloat().coerceIn(0.05f, 20f)
    }

    /** The width of a row in drawing units for its frame: the core's, else an estimate (0.6 of a capital a letter). */
    fun frameWidth(text: String, height: Double, width: Double?): Double =
        width?.takeIf { it.isFinite() && it > 0.0 } ?: (text.length.coerceAtLeast(1) * height * 0.6)

    /** The capitals of Roboto (the screen's font) are about this part of its em, when the font cannot be measured. */
    const val DEFAULT_CAP_RATIO = 0.711
}
