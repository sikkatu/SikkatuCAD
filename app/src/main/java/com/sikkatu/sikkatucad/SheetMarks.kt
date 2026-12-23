// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.graphics.Paint

/**
 * Words and numbers that the app writes over a drawing and that are no part of its file: the areas and the sides of a
 * house sketch ([SketchNumbers]), the answer on a sheet of plans ([PlanSheet]). They keep the size of letters whatever
 * the zoom, so where each one goes is worked out for the sheet as it stands on the screen.
 */
interface SheetMarks {
    fun on(screen: SheetScreen): List<SheetMark>
}

/**
 * One of them: [text] (rows parted by a line break) with its middle at ([x], [y]), pixels. [instead]: the handle of a text
 * of the drawing that gives its place to this one. Without words of its own it only takes that text off the sheet.
 */
data class SheetMark(val x: Float, val y: Float, val text: String, val size: Float, val tone: Tone, val angle: Float = 0f, val instead: String? = null) {
    enum class Tone { AREA, SIDE, SIZE, ANSWER, PLACE }

    val rows: List<String> get() = text.split('\n')

    companion object {
        /** The angle of words along a line that goes by ([dx], [dy]) pixels: read from left to right, a steep one from the bottom up. */
        fun angle(dx: Float, dy: Float): Float {
            val a = Math.toDegrees(Math.atan2(dy.toDouble(), dx.toDouble())).toFloat()
            return if (a > 89f) a - 180f else if (a < -91f) a + 180f else a
        }
    }
}

/** The sheet on the screen: [at] says where a point of the drawing is, [measure] how wide a text of a size is, pixels. */
class SheetScreen(
    val width: Int,
    val height: Int,
    val pxPerUnit: Double,
    val dp: Float,
    val at: (Point2) -> Pair<Float, Float>,
    val measure: (String, Float) -> Float,
    /** The sizes are written along the lines of the drawing ([SheetSizes]): nobody else has to say them. */
    val sized: Boolean = false,
) {
    /** How wide, pixels, a row of the drawing itself is seen; [width] is what the core laid it out with, when it did. */
    fun rowWidth(text: String, height: Double, width: Double?): Float =
        if (width != null && width > 0.0) (width * pxPerUnit).toFloat()
        else measure(text, DrawingText.textSize(height * pxPerUnit, DrawingText.DEFAULT_CAP_RATIO))

    companion object {
        /** The top of the sheet is under a row of buttons, dp: what is written there is not seen. */
        const val BUTTONS = 50f

        /** The screen with the sheet at [place]; what is written is measured with [letters]. */
        internal fun of(place: SheetPlace, dp: Float, letters: Paint, sized: Boolean) = SheetScreen(
            place.width, place.height, place.k, dp,
            at = { place.x(it.x) to place.y(it.y) },
            measure = { text, size -> letters.textSize = size; letters.measureText(text) },
            sized = sized,
        )
    }
}

/** What a mark takes on the screen. */
internal data class MarkBox(val left: Float, val top: Float, val right: Float, val bottom: Float) {
    fun meets(o: MarkBox): Boolean = left < o.right && o.left < right && top < o.bottom && o.top < bottom

    val corners: List<Pair<Float, Float>> get() = listOf(left to top, right to top, right to bottom, left to bottom)

    companion object {
        /** The height of a row over the size of its letters. */
        const val ROW = 1.3f

        fun of(m: SheetMark, screen: SheetScreen): MarkBox {
            val w = m.rows.maxOf { screen.measure(it, m.size) } + 8f * screen.dp
            val h = m.rows.size * m.size * ROW
            val a = Math.toRadians(m.angle.toDouble())
            val hw = ((Math.abs(Math.cos(a)) * w + Math.abs(Math.sin(a)) * h) / 2).toFloat()
            val hh = ((Math.abs(Math.sin(a)) * w + Math.abs(Math.cos(a)) * h) / 2).toFloat()
            return MarkBox(m.x - hw, m.y - hh, m.x + hw, m.y + hh)
        }
    }
}
