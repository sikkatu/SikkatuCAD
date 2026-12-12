// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.widget.TooltipCompat
import androidx.core.content.ContextCompat
import androidx.core.widget.TextViewCompat

/** The look of the buttons and lists of the side panels, in one place. */
object CadUi {

    enum class Look { NORMAL, PRIMARY, DANGER }

    fun dp(context: Context, v: Int): Int = (v * context.resources.displayMetrics.density + 0.5f).toInt()

    /**
     * A small oval button: coloured, with a visible edge, no wider than its text (never white: a white box is a text field).
     * Put it into a [SideColumn] and neighbours stand side by side. With a [glyph] it carries a small drawing in front of
     * the text and a tooltip (hover, or a long press on a touch screen); without one the tooltip is the label.
     */
    fun pill(context: Context, label: String, look: Look = Look.NORMAL, glyph: Glyph? = null, onClick: () -> Unit): Pill {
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
        if (glyph != null) {
            view.setCompoundDrawablesRelativeWithIntrinsicBounds(ContextCompat.getDrawable(context, glyph.icon), null, null, null)
            view.compoundDrawablePadding = dp(context, 6)
            TextViewCompat.setCompoundDrawableTintList(view, ContextCompat.getColorStateList(context, text))
            view.setPadding(dp(context, 11), dp(context, 6), dp(context, 14), dp(context, 6))
        }
        TooltipCompat.setTooltipText(view, if (glyph != null) context.getString(glyph.tip) else label)
        return view
    }

    /**
     * Tooltips for the views made in a layout file: the content description of a view, else the text of a button.
     * Call it once after `setContentView`, before the explicit tooltips of [tip] are set.
     */
    fun tooltipsIn(root: View) {
        val tip = root.contentDescription?.toString()?.takeIf { it.isNotBlank() }
            ?: (root as? TextView)?.takeIf { it.isClickable && it !is EditText }?.text?.toString()?.takeIf { it.isNotBlank() }
        if (tip != null) TooltipCompat.setTooltipText(root, tip)
        if (root is ViewGroup) for (i in 0 until root.childCount) tooltipsIn(root.getChildAt(i))
    }

    /** One tooltip on a view (hover, or a long press on a touch screen). */
    fun tip(view: View, text: String) = TooltipCompat.setTooltipText(view, text)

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

    /**
     * The context to build the content of a dialog with: the dialog's own colours (dark and a little transparent, like
     * the side panels), so that a text, a list or a box made without colours of its own is light on the dark window.
     */
    fun dialogContext(context: Context): Context = android.view.ContextThemeWrapper(context, R.style.ThemeOverlay_SikkatuCAD_Dialog)

    /** A text box as on the side panels: a light box with dark text (nobody takes it for a button). */
    fun styleInput(e: EditText) {
        val c = e.context
        e.setTextColor(ContextCompat.getColor(c, R.color.textPrimary))
        e.setHintTextColor(ContextCompat.getColor(c, R.color.textSecondary))
        e.background = ContextCompat.getDrawable(c, R.drawable.bg_input)
        e.setPadding(dp(c, 10), dp(c, 8), dp(c, 10), dp(c, 8))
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
