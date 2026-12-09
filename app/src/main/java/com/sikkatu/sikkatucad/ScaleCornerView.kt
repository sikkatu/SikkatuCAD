// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Typeface
import android.util.AttributeSet
import android.view.View

/**
 * The scale corner: an L whose arms are one and two cells long, with what one and two cells are worth in mm, cm or m
 * (see [ScaleBar]). The cells are those of the grid of the sheet (2D) or the length at the middle of the view (3D).
 * It never takes a touch: the view under it gets them.
 */
class ScaleCornerView @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) : View(context, attrs) {

    private var cell: ScaleBar.Cell? = null
    private val density = resources.displayMetrics.density

    private val ink = 0xFFE6EEF8.toInt()
    private val shade = 0xCC08111F.toInt()

    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = ink
        style = Paint.Style.STROKE
        strokeWidth = 2f * density
        strokeCap = Paint.Cap.SQUARE
    }
    private val lineShade = Paint(line).apply {
        color = shade
        strokeWidth = 5f * density
    }
    private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = ink
        textSize = android.util.TypedValue.applyDimension(android.util.TypedValue.COMPLEX_UNIT_SP, 12f, resources.displayMetrics)
        typeface = Typeface.DEFAULT_BOLD
    }
    private val textShade = Paint(text).apply {
        style = Paint.Style.STROKE
        strokeWidth = 3.5f * density
        color = shade
    }

    init {
        isClickable = false
        isFocusable = false
        contentDescription = null
    }

    /** The cell to show (null: nothing to show); it redraws only when what is drawn changes. */
    fun update(next: ScaleBar.Cell?) {
        val old = cell
        val same = (next == null && old == null) ||
            (next != null && old != null && next.stepPx == old.stepPx && next.one == old.one && next.two == old.two)
        if (same) return
        cell = next
        postInvalidate()
    }

    private fun dp(v: Float): Float = v * density

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val maxStep = (ScaleBar.DEFAULT_TARGET_PX * ScaleBar.MAX_RATIO).toFloat()
        val w = dp(8f) + 2f * maxStep + dp(10f) + dp(22f) + dp(8f) + dp(84f)
        val h = dp(8f) + maxOf(maxStep, dp(40f)) + dp(10f)
        setMeasuredDimension(resolveSize(w.toInt(), widthMeasureSpec), resolveSize(h.toInt(), heightMeasureSpec))
    }

    override fun onDraw(canvas: Canvas) {
        val c = cell ?: return
        val s = c.stepPx.toFloat()
        val pad = dp(8f)
        val x0 = pad
        val y0 = height - pad
        val tick = dp(6f)

        val path = Path().apply {
            moveTo(x0, y0 - s)
            lineTo(x0, y0)
            lineTo(x0 + 2f * s, y0)
            moveTo(x0, y0 - s)
            lineTo(x0 + tick, y0 - s)
            moveTo(x0 + s, y0)
            lineTo(x0 + s, y0 - tick)
            moveTo(x0 + 2f * s, y0)
            lineTo(x0 + 2f * s, y0 - tick)
        }
        canvas.drawPath(path, lineShade)
        canvas.drawPath(path, line)

        // two rows to the right of the L: the cell and two cells, each with a little picture of what it counts
        val g = dp(7f)
        val rowGap = dp(18f)
        val left = x0 + 2f * s + dp(12f)
        rows(canvas, left, y0 - dp(3f), 2, g, c.two)
        rows(canvas, left, y0 - dp(3f) - rowGap, 1, g, c.one)
    }

    private fun rows(canvas: Canvas, left: Float, baseline: Float, cells: Int, g: Float, label: ScaleBar.Label) {
        val top = baseline - g
        val glyph = Path()
        for (i in 0 until cells) {
            glyph.addRect(left + i * g, top, left + (i + 1) * g, baseline, Path.Direction.CW)
        }
        canvas.drawPath(glyph, lineShade)
        canvas.drawPath(glyph, line)
        val x = left + dp(22f)
        val s = describe(label)
        canvas.drawText(s, x, baseline, textShade)
        canvas.drawText(s, x, baseline, text)
    }

    private fun describe(label: ScaleBar.Label): String {
        val unit = when (label.unit) {
            ScaleBar.Unit.MM -> R.string.scale_unit_mm
            ScaleBar.Unit.CM -> R.string.scale_unit_cm
            ScaleBar.Unit.M -> R.string.scale_unit_m
            ScaleBar.Unit.KM -> R.string.scale_unit_km
            ScaleBar.Unit.UNITS -> R.string.scale_unit_units
        }
        return ScaleBar.format(label.value) + " " + context.getString(unit)
    }
}

/** Whether the scale corner is shown: one choice for the sheet and the 3D view, kept on the device. */
object ScaleCornerPrefs {
    private const val FILE = "view_options"
    private const val KEY = "scale_corner_on"

    fun isOn(context: Context): Boolean =
        context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE).getBoolean(KEY, true)

    fun set(context: Context, on: Boolean) {
        context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit().putBoolean(KEY, on).apply()
    }
}
