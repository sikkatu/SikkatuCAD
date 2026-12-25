// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Canvas
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.util.AttributeSet
import android.view.View
import kotlin.math.max
import kotlin.math.min

/**
 * Draws a [ScreenOverlay] over the 3D view: the points and lines of a measurement, the ghost of a carried element, the
 * guides, the small window with the numbers at the finger. It sits above [GlSceneView] and takes no touches (they fall
 * through to the view below), so the overlay can never be in the way of the gestures.
 */
class GlOverlayView @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) : View(context, attrs) {

    private var shot = ScreenOverlay.EMPTY
    private val density = resources.displayMetrics.density
    private val path = Path()
    private val box = RectF()
    private val pins = PinPainter(density)

    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val tint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val dot = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val ring = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2f * density
    }
    private val tagBg = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        color = 0xF0FFFFFF.toInt()
    }
    private val tagEdge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1f * density
        color = 0xFF1565C0.toInt()
    }
    private val tagText = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0xFF0A1020.toInt()
        textSize = 14f * density
    }

    /** Replaces what is drawn (UI thread). */
    fun show(overlay: ScreenOverlay) {
        if (overlay.isEmpty && shot.isEmpty) return
        shot = overlay
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        if (shot.isEmpty) return
        for (s in shot.shapes) draw(canvas, s)
        taken.clear()
        for (t in shot.tags) if (t.style != OverlayStyle.NUMBER || hasRoom(t)) drawTag(canvas, t)
    }

    private val taken = ArrayList<RectF>()

    /** Whether the number [t] lies over none that is drawn already: the first ones have the first right. */
    private fun hasRoom(t: ScreenTag): Boolean {
        labelText.textSize = NUMBER_SP * density
        val half = labelText.measureText(t.text) / 2 + 2f * density
        val own = RectF(t.x - half, t.y - 17f * density, t.x + half, t.y)
        if (own.right < 0 || own.left > width || own.bottom < 0 || own.top > height || taken.any { RectF.intersects(it, own) }) return false
        taken += own
        return true
    }

    private fun colourOf(style: Int): Int = when (style) {
        OverlayStyle.MEASURE -> 0xFF1565C0.toInt()
        OverlayStyle.GHOST -> 0xFFEF6C00.toInt()
        OverlayStyle.GUIDE -> 0xFF607D8B.toInt()
        OverlayStyle.PREVIEW -> 0xFF2E7D32.toInt()
        OverlayStyle.CUT -> 0xFF0EA5E9.toInt()
        OverlayStyle.NUMBER -> 0xFF0A1020.toInt()
        OverlayStyle.AXIS -> 0xFFB02A2A.toInt()
        else -> 0xFFD32F2F.toInt()
    }

    private fun draw(canvas: Canvas, s: ScreenShape) {
        val colour = colourOf(s.style)
        if (s.dot) {
            val x = s.xy[0]
            val y = s.xy[1]
            if (s.style == OverlayStyle.AIM) {
                ring.color = colour
                canvas.drawCircle(x, y, 9f * density, ring)
                dot.color = colour
                canvas.drawCircle(x, y, 2.5f * density, dot)
            } else {
                dot.color = 0xFFFFFFFF.toInt()
                canvas.drawCircle(x, y, 6f * density, dot)
                dot.color = colour
                canvas.drawCircle(x, y, 4.5f * density, dot)
            }
            return
        }
        path.reset()
        path.moveTo(s.xy[0], s.xy[1])
        var i = 2
        while (i + 1 < s.xy.size) {
            path.lineTo(s.xy[i], s.xy[i + 1])
            i += 2
        }
        if (s.closed) path.close()
        if (s.fill && s.closed) {
            tint.color = (colour and 0x00FFFFFF) or 0x40000000
            canvas.drawPath(path, tint)
        }
        stroke.color = colour
        stroke.strokeWidth = (if (s.style == OverlayStyle.MEASURE) 3f else 2f) * density
        // the ghost, the guides and what is not placed yet are dashed: they are not in the model
        if (s.style == OverlayStyle.AXIS) {
            stroke.strokeWidth = 1.2f * density
            stroke.pathEffect = DashPathEffect(floatArrayOf(14f * density, 4f * density, 2f * density, 4f * density), 0f)
            canvas.drawPath(path, stroke)
            stroke.pathEffect = null
            return
        }
        stroke.pathEffect = if (s.style == OverlayStyle.MEASURE || s.style == OverlayStyle.CUT) null else DashPathEffect(floatArrayOf(8f * density, 6f * density), 0f)
        canvas.drawPath(path, stroke)
        stroke.pathEffect = null
    }

    private val labelText = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textSize = 15f * density
        isFakeBoldText = true
    }
    private val labelHalo = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textSize = 15f * density
        isFakeBoldText = true
        style = Paint.Style.STROKE
        strokeWidth = 3f * density
        color = 0xF0FFFFFF.toInt()
    }

    /** A word beside a point of the model (the "Z" at the end of the axis), with a light halo so it reads on any colour. */
    private fun drawLabel(canvas: Canvas, t: ScreenTag) {
        val size = (if (t.style == OverlayStyle.NUMBER) NUMBER_SP else 15f) * density
        labelText.textSize = size
        labelHalo.textSize = size
        // a number stands in the middle of its element, a word beside its point
        val x = if (t.style == OverlayStyle.NUMBER) t.x - labelText.measureText(t.text) / 2 else t.x + 6f * density
        val y = t.y - 4f * density
        canvas.drawText(t.text, x, y, labelHalo)
        labelText.color = colourOf(t.style)
        canvas.drawText(t.text, x, y, labelText)
    }

    /** The tag of an axis stands in a circle at the end of its line. */
    private fun drawAxisTag(canvas: Canvas, t: ScreenTag) {
        labelText.textSize = NUMBER_SP * density
        val r = max(labelText.measureText(t.text) / 2 + 4f * density, 11f * density)
        dot.color = 0xF0FFFFFF.toInt()
        canvas.drawCircle(t.x, t.y, r, dot)
        ring.color = colourOf(t.style)
        canvas.drawCircle(t.x, t.y, r, ring)
        labelText.color = colourOf(t.style)
        canvas.drawText(t.text, t.x - labelText.measureText(t.text) / 2, t.y - (labelText.ascent() + labelText.descent()) / 2, labelText)
    }

    /** The window stands above the finger (the finger would hide it below); at the top edge of the view it goes below. */
    private fun drawTag(canvas: Canvas, t: ScreenTag) {
        if (t.style == OverlayStyle.PIN) return pins.draw(canvas, t.x, t.y, t.text, NotePins.OPEN)
        if (t.style == OverlayStyle.AXIS) return drawAxisTag(canvas, t)
        if (t.plain) {
            drawLabel(canvas, t)
            return
        }
        val pad = 6f * density
        val lines = t.text.split('\n')
        val w = (lines.maxOfOrNull { tagText.measureText(it) } ?: 0f) + 2 * pad
        val lineH = tagText.fontSpacing
        val h = lineH * lines.size + 2 * pad
        val gap = 36f * density
        val left = min(max(t.x - w / 2f, 4f * density), max(width - w - 4f * density, 4f * density))
        var top = t.y - gap - h
        if (top < 4f * density) top = t.y + gap
        box.set(left, top, left + w, top + h)
        canvas.drawRoundRect(box, 6f * density, 6f * density, tagBg)
        canvas.drawRoundRect(box, 6f * density, 6f * density, tagEdge)
        var y = top + pad - tagText.ascent()
        for (line in lines) {
            canvas.drawText(line, left + pad, y, tagText)
            y += lineH
        }
    }

    private companion object {
        const val NUMBER_SP = 13f
    }
}
