// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.util.AttributeSet
import android.view.View
import android.view.ViewGroup

/**
 * Children are placed left to right and wrap into the next row when the row is full
 * (small buttons side by side, as in the toolbars of a CAD program). Child margins are not used: [hGap] and [vGap] are.
 */
open class FlowLayout @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) : ViewGroup(context, attrs) {

    var hGap: Int = 0
    var vGap: Int = 0

    private var lefts = IntArray(0)
    private var tops = IntArray(0)

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val unlimited = View.MeasureSpec.getMode(widthMeasureSpec) == View.MeasureSpec.UNSPECIFIED
        val limit = if (unlimited) Int.MAX_VALUE else View.MeasureSpec.getSize(widthMeasureSpec) - paddingLeft - paddingRight
        val childWidth = if (unlimited) {
            View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED)
        } else {
            View.MeasureSpec.makeMeasureSpec(maxOf(limit, 0), View.MeasureSpec.AT_MOST)
        }
        val childHeight = View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED)
        lefts = IntArray(childCount)
        tops = IntArray(childCount)
        var x = 0
        var y = 0
        var rowHeight = 0
        var widest = 0
        for (i in 0 until childCount) {
            val c = getChildAt(i)
            if (c.visibility == View.GONE) continue
            c.measure(childWidth, childHeight)
            val w = c.measuredWidth
            val h = c.measuredHeight
            if (x > 0 && x + w > limit) {
                x = 0
                y += rowHeight + vGap
                rowHeight = 0
            }
            lefts[i] = x
            tops[i] = y
            x += w
            widest = maxOf(widest, x)
            x += hGap
            rowHeight = maxOf(rowHeight, h)
        }
        val contentHeight = y + rowHeight
        setMeasuredDimension(
            View.resolveSize(widest + paddingLeft + paddingRight, widthMeasureSpec),
            View.resolveSize(contentHeight + paddingTop + paddingBottom, heightMeasureSpec)
        )
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        for (i in 0 until childCount) {
            val c = getChildAt(i)
            if (c.visibility == View.GONE || i >= lefts.size) continue
            val left = paddingLeft + lefts[i]
            val top = paddingTop + tops[i]
            c.layout(left, top, left + c.measuredWidth, top + c.measuredHeight)
        }
    }
}
