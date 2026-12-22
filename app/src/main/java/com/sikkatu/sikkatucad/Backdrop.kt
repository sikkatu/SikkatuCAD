// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.Matrix
import android.graphics.Paint

/** The picture that the canvas draws under everything else ([Underlay]). [changed]: it has to be drawn again. */
class Backdrop(private val changed: () -> Unit) {

    class Picture(val bitmap: Bitmap, val place: Underlay)

    var picture: Picture? = null
        set(value) {
            field = value
            paint.alpha = (value?.place?.opacity ?: 100) * 255 / 100
            paint.colorFilter = if (value?.place?.negative == true) NEGATIVE else null
            changed()
        }

    /** What it takes of the sheet; null when there is nothing to see. */
    val area: RectBounds? get() = picture?.place?.takeIf { it.shown }?.bounds

    private val paint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)

    /** [shift]: how far a finger has carried it, drawing units. [at] says where a point of the drawing is on the screen. */
    fun draw(canvas: Canvas, shift: Point2?, at: (Point2) -> Pair<Float, Float>) {
        val p = picture ?: return
        if (!p.place.shown) return
        val place = if (shift == null) p.place else p.place.movedBy(shift.x, shift.y)
        val (w, h) = Pair(p.bitmap.width.toFloat(), p.bitmap.height.toFloat())
        val corners = place.corners.map(at)
        val matrix = Matrix()
        matrix.setPolyToPoly(floatArrayOf(0f, 0f, w, 0f, 0f, h), 0, floatArrayOf(corners[0].first, corners[0].second, corners[1].first, corners[1].second, corners[3].first, corners[3].second), 0, 3)
        canvas.drawBitmap(p.bitmap, matrix, paint)
    }

    private companion object {
        /** White becomes black and black white: a scan of a plan is dark lines on a light sheet, the canvas is dark. */
        val NEGATIVE = ColorMatrixColorFilter(
            ColorMatrix(floatArrayOf(-1f, 0f, 0f, 0f, 255f, 0f, -1f, 0f, 0f, 255f, 0f, 0f, -1f, 0f, 255f, 0f, 0f, 0f, 1f, 0f)),
        )
    }
}
