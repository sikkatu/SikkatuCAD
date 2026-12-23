// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import java.util.Locale

/**
 * The card that stays on the 3D view while an element is moved, turned or copied: the numbers of where it goes, live
 * (a finger that carries the element changes them as it goes, and a number typed in moves the ghost at once), a line
 * of what changes, buttons for steps of a turn, cancel and apply. Nothing is written before "Apply".
 * The same glass as the side panels; its boxes are light boxes with dark text, as on the panels.
 */
class LivePanel(private val context: Context, private val host: FrameLayout) {

    /** A number of the card: [key] for the callbacks, its caption, the value it starts with, how it is written. */
    class Field(val key: String, val label: String, val initial: Double, val decimals: Int = 3)

    /**
     * A small button under the numbers (a step of a turn, the switch between carrying along the floor and up and down).
     * [glyph]: the string resource of the label, for its icon and tooltip ([ButtonGlyphs]); [look]: lit when it is on.
     */
    class Step(val label: String, val glyph: Int? = null, val look: CadUi.Look = CadUi.Look.NORMAL, val onClick: () -> Unit)

    private var card: LinearLayout? = null
    private val boxes = LinkedHashMap<String, EditText>()
    private val formats = HashMap<String, Int>()
    private var info: TextView? = null
    private var title: TextView? = null
    private var hint: TextView? = null
    private var buttons: FlowLayout? = null
    private var cancel: (() -> Unit)? = null
    private var apply: (() -> Unit)? = null
    private var cancelText = ""
    private var applyText: String? = null
    /** True while the card writes a number itself: a box changed by a finger is no typing. */
    private var writing = false

    /** What a tool strip takes at the right edge of the host. */
    private var endMargin = 0

    val isShown: Boolean get() = card != null

    /**
     * Shows the card [bottomMarginPx] above the bottom of the host, [endMarginPx] from its right edge (a tool strip
     * may stand there). [onTyped] gets the key and the number of a box the person typed into (null while it is no
     * number yet). Without an [applyLabel] there is nothing to apply: the finger does it.
     */
    fun show(
        title: String,
        hint: String,
        fields: List<Field>,
        steps: List<Step>,
        applyLabel: String?,
        cancelLabel: String,
        bottomMarginPx: Int,
        endMarginPx: Int,
        onTyped: (String, Double?) -> Unit,
        onApply: () -> Unit,
        onCancel: () -> Unit,
    ) {
        hide()
        val c = CadUi.dialogContext(context)
        val pad = CadUi.dp(c, 14)
        val root = LinearLayout(c).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_side_panel)
            elevation = CadUi.dp(c, 12).toFloat()
            setPadding(pad, CadUi.dp(c, 10), pad, CadUi.dp(c, 10))
            isClickable = true // touches on the card do not reach the model under it
        }
        this.title = TextView(c).apply {
            text = title
            textSize = 15f
            setTypeface(typeface, android.graphics.Typeface.BOLD)
            CadUi.darkText(this)
        }
        root.addView(this.title)
        this.hint = TextView(c).apply {
            text = hint
            textSize = 12f
            CadUi.darkText(this, secondary = true)
            setPadding(0, CadUi.dp(c, 2), 0, CadUi.dp(c, 6))
        }
        root.addView(this.hint)
        val row = LinearLayout(c).apply { orientation = LinearLayout.HORIZONTAL }
        boxes.clear()
        formats.clear()
        fields.forEachIndexed { i, f ->
            val cell = LinearLayout(c).apply { orientation = LinearLayout.VERTICAL }
            cell.addView(TextView(c).apply {
                text = f.label
                textSize = 11f
                CadUi.darkText(this, secondary = true)
            })
            val box = EditText(c).apply {
                inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
                isSingleLine = true
                imeOptions = EditorInfo.IME_ACTION_DONE
                textSize = 15f
                CadUi.styleInput(this)
                setText(format(f.initial, f.decimals))
                setOnEditorActionListener { v, action, _ ->
                    if (action == EditorInfo.IME_ACTION_DONE) {
                        v.clearFocus()
                        (c.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager)?.hideSoftInputFromWindow(v.windowToken, 0)
                    }
                    false
                }
                addTextChangedListener(object : TextWatcher {
                    override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                    override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
                    override fun afterTextChanged(s: Editable?) {
                        if (!writing) onTyped(f.key, parse(s?.toString()))
                    }
                })
            }
            boxes[f.key] = box
            formats[f.key] = f.decimals
            cell.addView(box)
            val lp = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
            if (i > 0) lp.marginStart = CadUi.dp(c, 8)
            row.addView(cell, lp)
        }
        root.addView(row)
        info = TextView(c).apply {
            textSize = 13f
            CadUi.darkText(this)
            setPadding(0, CadUi.dp(c, 6), 0, 0)
            visibility = View.GONE
        }
        root.addView(info)
        val buttons = FlowLayout(c)
        buttons.hGap = CadUi.dp(c, 8)
        buttons.vGap = CadUi.dp(c, 6)
        this.buttons = buttons
        cancel = onCancel
        apply = onApply
        cancelText = cancelLabel
        applyText = applyLabel
        fillButtons(c, steps)
        root.addView(buttons, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = CadUi.dp(c, 8)
        })
        endMargin = endMarginPx
        val lp = FrameLayout.LayoutParams(cardWidth(), ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
        lp.bottomMargin = bottomMarginPx
        lp.rightMargin = endMarginPx / 2 // centred in the room the strip leaves
        host.addView(root, lp)
        card = root
        host.addOnLayoutChangeListener(hostResized)
    }

    /** As wide as the host lets it be beside the strip, and not wider than 620 dp. */
    private fun cardWidth(): Int {
        val room = host.width.takeIf { it > 0 } ?: context.resources.displayMetrics.widthPixels
        return (room - endMargin - CadUi.dp(context, 24)).coerceAtMost(CadUi.dp(context, 620))
    }

    /** The tablet was turned, or the window got another size: the card stays, with all its buttons in reach. */
    private val hostResized = View.OnLayoutChangeListener { _, left, _, right, _, oldLeft, _, oldRight, _ ->
        if (right - left != oldRight - oldLeft) {
            card?.post { card?.let { v -> v.layoutParams = v.layoutParams.apply { width = cardWidth() } } }
        }
    }

    private fun fillButtons(c: Context, steps: List<Step>) {
        val row = buttons ?: return
        row.removeAllViews()
        for (s in steps) row.addView(CadUi.pill(c, s.label, s.look, s.glyph?.let { ButtonGlyphs.of(it) }, s.onClick))
        row.addView(CadUi.pill(c, cancelText, CadUi.Look.DANGER, ButtonGlyphs.of(R.string.s0134)) { cancel?.invoke() })
        applyText?.let { row.addView(CadUi.pill(c, it, CadUi.Look.PRIMARY, ButtonGlyphs.of(R.string.ed_apply)) { apply?.invoke() }) }
    }

    /** New buttons under the numbers (a switch that was touched shows its new state); the numbers stay as they are. */
    fun setSteps(steps: List<Step>) {
        if (card == null) return
        fillButtons(CadUi.dialogContext(context), steps)
    }

    /** Writes [value] into the box [key] without counting it as typing (a finger carries the element). */
    fun setValue(key: String, value: Double) {
        val box = boxes[key] ?: return
        if (box.hasFocus()) return // the person is typing there: the finger does not overwrite it
        writing = true
        try {
            box.setText(format(value, formats[key] ?: 3))
        } finally {
            writing = false
        }
    }

    /** A finger takes over: the box being typed in lets go (and the keyboard goes), so every box follows the finger. */
    fun stopTyping() {
        val v = card ?: return
        val f = v.findFocus() ?: return
        f.clearFocus()
        (context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager)?.hideSoftInputFromWindow(f.windowToken, 0)
    }

    /** The number in the box [key], null when it is none. */
    fun value(key: String): Double? = parse(boxes[key]?.text?.toString())

    fun setTitle(text: String) {
        title?.text = text
    }

    fun setHint(text: String) {
        hint?.text = text
    }

    fun setInfo(text: String) {
        info?.text = text
        info?.visibility = if (text.isEmpty()) View.GONE else View.VISIBLE
    }

    fun hide() {
        card?.let { v ->
            v.findFocus()?.let { f ->
                (context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager)?.hideSoftInputFromWindow(f.windowToken, 0)
            }
            host.removeView(v)
            host.removeOnLayoutChangeListener(hostResized)
        }
        card = null
        boxes.clear()
        info = null
        title = null
        hint = null
        buttons = null
        cancel = null
        apply = null
    }

    companion object {
        /** A number as the boxes write it: [decimals] places, a point, no exponent, no "-0". */
        fun format(value: Double, decimals: Int): String {
            val s = String.format(Locale.ROOT, "%.${decimals}f", value)
            return if (s.trimStart('-').all { it == '0' || it == '.' }) s.trimStart('-') else s
        }

        /** A typed number: a comma is a point too; null for no number. */
        fun parse(text: String?): Double? = text?.trim()?.replace(',', '.')?.toDoubleOrNull()?.takeIf { it.isFinite() }
    }
}
