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
 * The buttons that stay on the 3D view while taps give points (stage C10): placing a ready element (cancel, numbers)
 * and drawing a route (cancel, remove the last point, done). The same kind of bar as [MoveBar], with any buttons.
 */
class TapBar(private val context: Context, private val host: FrameLayout) {

    /** One button: its label (with the glyph of [ButtonGlyphs]), its look, what it does. */
    class Button(@StringRes val label: Int, val look: CadUi.Look, val onClick: () -> Unit)

    private var bar: LinearLayout? = null

    val isShown: Boolean get() = bar != null

    fun show(buttons: List<Button>, bottomMarginPx: Int) {
        hide()
        val row = LinearLayout(context)
        row.orientation = LinearLayout.HORIZONTAL
        row.gravity = Gravity.CENTER
        for (b in buttons) {
            val pill = CadUi.pill(context, context.getString(b.label), b.look, ButtonGlyphs.of(b.label), b.onClick)
            val lp = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            lp.marginStart = CadUi.dp(context, 3)
            lp.marginEnd = CadUi.dp(context, 3)
            row.addView(pill, lp)
        }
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
}
