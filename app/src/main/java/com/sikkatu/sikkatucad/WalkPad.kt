// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.util.AttributeSet
import android.view.MotionEvent
import android.view.View
import kotlin.math.hypot
import kotlin.math.min

/** The round pad under the thumb of one who walks: the way the knob is pushed is the way to go, the farther the faster. */
class WalkPad @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) : View(context, attrs) {

    /** Forwards and to the right, -1 to 1; 0, 0 when the thumb is gone. */
    var onPush: ((Float, Float) -> Unit)? = null

    private var kx = 0f
    private var ky = 0f
    private val density = resources.displayMetrics.density
    private val disc = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0x590A1020 }
    private val rim = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0xB3FFFFFF.toInt()
        style = Paint.Style.STROKE
        strokeWidth = 1.5f * density
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val knob = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xE638BDF8.toInt() }
    private val radius get() = min(width, height) / 2f - 2 * density

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val side = (SIDE_DP * density).toInt()
        setMeasuredDimension(resolveSize(side, widthMeasureSpec), resolveSize(side, heightMeasureSpec))
    }

    override fun onDraw(canvas: Canvas) {
        val cx = width / 2f
        val cy = height / 2f
        val r = radius
        canvas.drawCircle(cx, cy, r, disc)
        canvas.drawCircle(cx, cy, r, rim)
        // four small arrowheads say what it is
        val a = 5 * density
        val at = r - 14 * density
        for ((dx, dy) in listOf(0f to -1f, 1f to 0f, 0f to 1f, -1f to 0f)) {
            val x = cx + dx * at
            val y = cy + dy * at
            canvas.drawLine(x - dx * a - dy * a, y - dy * a - dx * a, x, y, rim)
            canvas.drawLine(x - dx * a + dy * a, y - dy * a + dx * a, x, y, rim)
        }
        canvas.drawCircle(cx + kx * r * REACH, cy + ky * r * REACH, r * KNOB, knob)
    }

    @SuppressLint("ClickableViewAccessibility") // the keys of a keyboard and a touch of the floor do the same
    override fun onTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE -> {
                // the knob is fully out before the thumb is at the rim
                val x = (e.x - width / 2f) / (radius * REACH)
                val y = (e.y - height / 2f) / (radius * REACH)
                val far = hypot(x, y).coerceAtLeast(1f)
                push(x / far, y / far)
                parent?.requestDisallowInterceptTouchEvent(true)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> push(0f, 0f)
        }
        return true
    }

    private fun push(x: Float, y: Float) {
        kx = x
        ky = y
        onPush?.invoke(-y, x)
        invalidate()
    }

    override fun onVisibilityChanged(changedView: View, visibility: Int) {
        super.onVisibilityChanged(changedView, visibility)
        // a pad that goes while it is held does not go on pushing
        if (visibility != VISIBLE && (kx != 0f || ky != 0f)) push(0f, 0f)
    }

    private companion object {
        const val SIDE_DP = 148
        const val REACH = 0.62f
        const val KNOB = 0.3f
    }
}
