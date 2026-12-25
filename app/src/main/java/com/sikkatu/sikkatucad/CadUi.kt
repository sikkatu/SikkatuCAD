// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.drawable.ColorDrawable
import android.graphics.Typeface
import android.text.SpannableString
import android.text.Spanned
import android.text.TextUtils
import android.text.style.StyleSpan
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.ArrayAdapter
import android.widget.AutoCompleteTextView
import android.widget.CheckBox
import android.widget.CheckedTextView
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.Spinner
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

    /**
     * A list on a dark window (a dialog, the drop-down of a choice box, a side panel): every row sets its own light text
     * and the accent mark of a choice, so nothing depends on which colour the theme gives a list (it gave dark text on
     * the dark drop-down). [layout] is the row; [dropLayout] the row of the drop-down of a [Spinner].
     */
    class DarkList(context: Context, items: List<CharSequence>, layout: Int, dropLayout: Int? = null) :
        ArrayAdapter<CharSequence>(context, layout, ArrayList(items)) {

        init {
            if (dropLayout != null) setDropDownViewResource(dropLayout)
        }

        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View =
            light(super.getView(position, convertView, parent))

        override fun getDropDownView(position: Int, convertView: View?, parent: ViewGroup): View =
            light(super.getDropDownView(position, convertView, parent))

        private fun light(v: View): View {
            if (v is TextView) v.setTextColor(ContextCompat.getColor(v.context, R.color.panelTextPrimary))
            if (v is CheckedTextView) v.checkMarkTintList = ColorStateList.valueOf(ContextCompat.getColor(v.context, R.color.accent))
            return v
        }
    }

    /** The rows of a dialog that are commands (AlertDialog.Builder.setAdapter in place of setItems). */
    fun dialogItems(context: Context, items: List<CharSequence>): DarkList =
        DarkList(dialogContext(context), items, android.R.layout.select_dialog_item)

    /** A row of [dialogItems] that heads the ones under it. */
    fun headed(text: String, heading: Boolean): CharSequence =
        if (!heading) text else SpannableString(text).apply { setSpan(StyleSpan(Typeface.BOLD), 0, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }

    /** The rows of a dialog where one is chosen, with its mark (setSingleChoiceItems with an adapter). */
    fun dialogChoices(context: Context, items: List<CharSequence>): DarkList =
        DarkList(dialogContext(context), items, android.R.layout.select_dialog_singlechoice)

    /** A dialog where any number of [items] is ticked, first those that are [on]; [then] gets the numbers of the ticked ones. */
    fun chooseMany(context: Context, title: CharSequence, items: List<CharSequence>, on: Set<Int>, then: (List<Int>) -> Unit) {
        val c = dialogContext(context)
        val list = android.widget.ListView(c).apply {
            choiceMode = android.widget.ListView.CHOICE_MODE_MULTIPLE
            adapter = DarkList(c, items, android.R.layout.select_dialog_multichoice)
            on.forEach { setItemChecked(it, true) }
        }
        androidx.appcompat.app.AlertDialog.Builder(context)
            .setTitle(title)
            .setView(list)
            .setPositiveButton(R.string.ed_apply) { _, _ -> then(items.indices.filter { list.isItemChecked(it) }) }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** A choice box on a dark window: the chosen value and the rows of its drop-down light, the drop-down dark. */
    fun choiceBox(spinner: Spinner, items: List<CharSequence>) {
        val c = spinner.context
        spinner.adapter = DarkList(c, items, android.R.layout.simple_spinner_item, android.R.layout.simple_spinner_dropdown_item)
        spinner.setPopupBackgroundDrawable(ColorDrawable(ContextCompat.getColor(c, R.color.panelDark)))
        spinner.backgroundTintList = ColorStateList.valueOf(ContextCompat.getColor(c, R.color.panelTextSecondary))
    }

    /** The [words] that a text box offers while a person types in it: light on a dark list, like the rows of the other lists. */
    fun suggestions(box: AutoCompleteTextView, words: List<CharSequence>) {
        box.threshold = 1
        box.setDropDownBackgroundDrawable(ColorDrawable(ContextCompat.getColor(box.context, R.color.panelDark)))
        box.setAdapter(DarkList(box.context, words, android.R.layout.simple_dropdown_item_1line))
    }

    /** A check box on a dark window: light text, the box in the accent colour when ticked. */
    fun darkCheck(box: CheckBox) {
        val c = box.context
        box.setTextColor(ContextCompat.getColor(c, R.color.panelTextPrimary))
        box.buttonTintList = ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(ContextCompat.getColor(c, R.color.accent), ContextCompat.getColor(c, R.color.panelTextSecondary)),
        )
    }

    /** A slider on a dark window, in the accent colour. */
    fun darkSlider(bar: SeekBar) {
        val accent = ColorStateList.valueOf(ContextCompat.getColor(bar.context, R.color.accent))
        bar.progressTintList = accent
        bar.thumbTintList = accent
        bar.progressBackgroundTintList = ColorStateList.valueOf(ContextCompat.getColor(bar.context, R.color.panelTextSecondary))
    }

    /**
     * A square button with only its drawing (a strip of tools): the colours of [pill] of the same [look], the label as
     * what a screen reader says and, with the tip of its [glyph], as the tooltip (hover, or a long press on a touch
     * screen). Without a drawing it shows the first letters of the label.
     */
    fun iconButton(context: Context, label: String, look: Look = Look.NORMAL, glyph: Glyph? = null, onClick: () -> Unit): View {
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
        val view: View = if (glyph != null) {
            android.widget.ImageView(context).apply {
                setImageResource(glyph.icon)
                imageTintList = ContextCompat.getColorStateList(context, text)
                scaleType = android.widget.ImageView.ScaleType.CENTER_INSIDE
                val p = dp(context, 10)
                setPadding(p, p, p, p)
            }
        } else {
            TextView(context).apply {
                this.text = label.filter { it.isLetterOrDigit() }.take(2)
                gravity = Gravity.CENTER
                textSize = 13f
                setTextColor(ContextCompat.getColorStateList(context, text))
            }
        }
        view.background = ContextCompat.getDrawable(context, background)
        view.contentDescription = label
        view.isClickable = true
        view.isFocusable = true
        tip(view, if (glyph != null) label + " \u2014 " + context.getString(glyph.tip) else label)
        view.setOnClickListener { onClick() }
        return view
    }

    /** A text on a dark window: light ([secondary]: the lighter grey of captions). */
    fun darkText(view: TextView, secondary: Boolean = false) {
        view.setTextColor(ContextCompat.getColor(view.context, if (secondary) R.color.panelTextSecondary else R.color.panelTextPrimary))
    }

    /** A strip at the bottom of [over] with [text] and one button; the caller takes it away. */
    fun strip(over: FrameLayout, text: String, label: String, glyph: Glyph?, look: Look = Look.PRIMARY, onClick: () -> Unit): View {
        val c = over.context
        val bar = LinearLayout(c).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundResource(R.drawable.bg_warning)
            setPadding(dp(c, 14), dp(c, 8), dp(c, 10), dp(c, 8))
        }
        val words = TextView(c)
        words.text = text
        words.textSize = 13f
        words.setTextColor(ContextCompat.getColor(c, R.color.textPrimary))
        // the words give way to the button on a narrow screen
        bar.addView(words, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        bar.addView(pill(c, label, look, glyph, onClick), LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = dp(c, 12) })
        val lp = FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
        lp.setMargins(dp(c, 12), 0, dp(c, 12), dp(c, 12))
        over.addView(bar, lp)
        return bar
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

/** Where the person keeps the tools of "Edit" of the 3D viewer: in the side panel (the default) or as a strip on the right. */
object EditDockPrefs {
    private const val FILE = "view_options"
    private const val KEY = "edit_tools_docked"

    fun isOn(context: Context): Boolean =
        context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE).getBoolean(KEY, false)

    fun set(context: Context, on: Boolean) {
        context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit().putBoolean(KEY, on).apply()
    }
}
