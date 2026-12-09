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
 * The two buttons that stay on the sheet while a picked object is carried with a finger: cancel, and the numbers form
 * for an exact shift. They live on the view (the side panel steps aside at the first touch), like [MeasureBar].
 */
class MoveBar(
    private val context: Context,
    private val host: FrameLayout,
    private val onCancel: () -> Unit,
    private val onNumbers: () -> Unit,
) {
    private var bar: LinearLayout? = null

    val isShown: Boolean get() = bar != null

    /** [bottomMarginPx]: how far above the bottom of the host the buttons stand (the 3D view has bars of its own there). */
    fun show(bottomMarginPx: Int = CadUi.dp(context, 12)) {
        hide()
        val row = LinearLayout(context)
        row.orientation = LinearLayout.HORIZONTAL
        row.gravity = Gravity.CENTER
        row.add(R.string.s0134, CadUi.Look.DANGER) { onCancel() }
        row.add(R.string.ed_move_numbers, CadUi.Look.PRIMARY) { onNumbers() }
        val lp = FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT,
            Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL
        )
        lp.bottomMargin = bottomMarginPx
        host.addView(row, lp)
        bar = row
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
