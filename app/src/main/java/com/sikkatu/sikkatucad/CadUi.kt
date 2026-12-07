// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.content.ContextCompat

/** The look of the buttons and lists of the side panels, in one place. */
object CadUi {

    enum class Look { NORMAL, PRIMARY, DANGER }

    fun dp(context: Context, v: Int): Int = (v * context.resources.displayMetrics.density + 0.5f).toInt()

    /**
     * A small oval button: coloured, with a visible edge, no wider than its text (never white: a white box is a text field).
     * Put it into a [SideColumn] and neighbours stand side by side.
     */
    fun pill(context: Context, label: String, look: Look = Look.NORMAL, onClick: () -> Unit): Pill {
        val background = when (look) {
            Look.NORMAL -> R.drawable.bg_btn
            Look.PRIMARY -> R.drawable.bg_btn_primary
            Look.DANGER -> R.drawable.bg_btn_danger
        }
        val text = when (look) {
            Look.NORMAL -> R.color.btn_text
            Look.PRIMARY -> R.color.btn_text_primary
            Look.DANGER -> R.color.btn_text_danger
        }
        val view = Pill(context)
        view.text = label
        view.textSize = 13f
        view.gravity = Gravity.CENTER
        view.maxLines = 1
        view.ellipsize = TextUtils.TruncateAt.END
        view.minHeight = dp(context, 38)
        view.setPadding(dp(context, 14), dp(context, 6), dp(context, 14), dp(context, 6))
        view.setTextColor(ContextCompat.getColorStateList(context, text))
        view.background = ContextCompat.getDrawable(context, background)
        view.isClickable = true
        view.isFocusable = true
        view.setOnClickListener { onClick() }
        return view
    }

    /** A full-width row of a list (a file, a folder, a search hit): dark, with an edge. Not a toolbar button. */
    fun listRow(context: Context, label: String, onClick: () -> Unit): TextView {
        val view = TextView(context)
        view.text = label
        view.textSize = 13f
        view.gravity = Gravity.CENTER_VERTICAL
        view.maxLines = 2
        view.ellipsize = TextUtils.TruncateAt.MIDDLE
        view.minHeight = dp(context, 42)
        view.setPadding(dp(context, 12), dp(context, 8), dp(context, 12), dp(context, 8))
        view.setTextColor(ContextCompat.getColor(context, R.color.panelTextPrimary))
        view.background = ContextCompat.getDrawable(context, R.drawable.bg_list_row)
        view.isClickable = true
        view.isFocusable = true
        val lp = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        lp.bottomMargin = dp(context, 5)
        view.layoutParams = lp
        view.setOnClickListener { onClick() }
        return view
    }

    /** A framed block (the same frame as a group of buttons) around a form and its button. */
    fun frame(context: Context, vararg views: View): LinearLayout {
        val box = LinearLayout(context)
        box.orientation = LinearLayout.VERTICAL
        box.background = ContextCompat.getDrawable(context, R.drawable.bg_group)
        box.setPadding(dp(context, 10), dp(context, 4), dp(context, 10), dp(context, 10))
        val lp = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        lp.bottomMargin = dp(context, 8)
        box.layoutParams = lp
        for (v in views) box.addView(v)
        return box
    }
}
