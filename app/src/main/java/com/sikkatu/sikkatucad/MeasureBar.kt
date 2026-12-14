// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.view.Gravity
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.annotation.StringRes

/**
 * The buttons that stay on the sheet while a measuring tool is on: Stop, Undo point, Clear and, for the area, Auto-close
 * and Finish. They live on the canvas (not in the side panel, which steps aside at the first touch), so the tool that
 * was picked can always be put down again.
 */
class MeasureBar(
    private val context: Context,
    private val host: FrameLayout,
    private val callbacks: Callbacks
) {
    interface Callbacks {
        fun onMeasureStop()
        fun onMeasureUndo()
        fun onMeasureClear()
        fun onMeasureFinishArea()
        fun onMeasureToggleAutoClose()

        /** The 3D view: one finger turns the view instead of aiming (or aims again). */
        fun onMeasureToggleRotate() {}
    }

    private var bar: LinearLayout? = null

    val isShown: Boolean get() = bar != null

    /**
     * Show the bar for [mode] (a bar that is already there is replaced: the buttons depend on the mode). [bottomMarginPx]: how
     * far above the bottom of the host it stands. [rotating] (the 3D view): a button says whether one finger turns the view
     * (true) or aims (false); null: no such button.
     */
    fun show(mode: MeasureMode, autoClose: Boolean, bottomMarginPx: Int = CadUi.dp(context, 12), rotating: Boolean? = null) {
        hide()
        if (mode == MeasureMode.NONE) return
        val column = LinearLayout(context)
        column.orientation = LinearLayout.VERTICAL
        column.gravity = Gravity.CENTER_HORIZONTAL

        fun line(): LinearLayout = LinearLayout(context).also {
            it.orientation = LinearLayout.HORIZONTAL
            it.gravity = Gravity.CENTER
        }

        val main = line()
        main.add(R.string.s0190, CadUi.Look.DANGER) { callbacks.onMeasureStop() }
        main.add(R.string.s0195, CadUi.Look.NORMAL) { callbacks.onMeasureUndo() }
        main.add(R.string.s0196, CadUi.Look.NORMAL) { callbacks.onMeasureClear() }
        if (rotating != null) main.add(if (rotating) R.string.m3_rotate else R.string.m3_aim, CadUi.Look.NORMAL) { callbacks.onMeasureToggleRotate() }
        if (mode == MeasureMode.AREA) {
            val area = line()
            area.add(if (autoClose) R.string.s0192 else R.string.s0193, CadUi.Look.NORMAL) { callbacks.onMeasureToggleAutoClose() }
            area.add(R.string.s0194, CadUi.Look.PRIMARY) { callbacks.onMeasureFinishArea() }
            val gap = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            gap.bottomMargin = CadUi.dp(context, 6)
            column.addView(area, gap)
        }
        // WRAP_CONTENT on purpose: the default of a vertical LinearLayout is MATCH_PARENT, which squeezed this row into
        // the width of the area row above it (the labels were cut with an ellipsis and the last button was lost).
        column.addView(main, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        val lp = FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
        lp.bottomMargin = bottomMarginPx
        host.addView(column, lp)
        bar = column
    }

    fun hide() {
        bar?.let { host.removeView(it) }
        bar = null
    }

    private fun LinearLayout.add(@StringRes label: Int, look: CadUi.Look, onClick: () -> Unit) {
        val pill = CadUi.pill(context, context.getString(label), look, ButtonGlyphs.of(label), onClick)
        val lp = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        lp.marginStart = CadUi.dp(context, 3)
        lp.marginEnd = CadUi.dp(context, 3)
        addView(pill, lp)
    }
}
