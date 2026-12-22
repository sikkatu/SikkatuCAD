// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Color
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
import android.widget.CheckBox
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import androidx.core.content.ContextCompat
import androidx.core.widget.TextViewCompat

/**
 * What surrounds the canvas while a shape is drawn with a finger (phase 6A): a small card in the top right corner with
 * the numbers of the shape (they follow the finger, and typing into them gives the exact geometry), and a bar at the
 * bottom with the line that says what to touch next and the buttons Add, Undo point and Cancel.
 *
 * The panel owns no geometry: [DrawTool] does. The panel only shows `fields()` and writes back with `set`.
 */
class DrawPanel(
    private val context: Context,
    private val host: FrameLayout,
    private val callbacks: Callbacks
) {
    interface Callbacks {
        /** The person pressed Add (only possible while the shape is complete). */
        fun onDrawConfirm()

        /** The person pressed Cancel. */
        fun onDrawCancel()

        /** A number was typed and the tool changed: the canvas draws the shape again. */
        fun onDrawTyped()

        /** The layers of the drawing, for the picker of the layer of the new object (empty: a text box instead). */
        fun drawLayers(): List<String>

        /** The person chose [name] as the layer of the new objects. */
        fun onDrawLayerPicked(name: String)
    }

    private var tool: DrawTool? = null
    private var words: DrawWords? = null
    private var card: LinearLayout? = null
    private var bar: LinearLayout? = null
    private var prompt: TextView? = null
    private var add: TextView? = null
    private var undo: TextView? = null
    private var body: ScrollView? = null
    private var collapsed = false
    private var updating = false

    /** One row of the card: the field of the tool and the boxes that show it. */
    private class Row(val field: DrawTool.Field, val boxes: List<View>)

    private val rows = ArrayList<Row>()

    private fun dp(v: Int): Int = CadUi.dp(context, v)

    val isShown: Boolean get() = tool != null

    /**
     * Show the panel for [tool]. The first time on a narrow screen the card starts folded: it would cover too much. A shape
     * that is not for the drawing has [words] of its own, and no card: its numbers mean nothing yet.
     */
    fun show(tool: DrawTool, words: DrawWords? = null) {
        hide()
        this.tool = tool
        this.words = words
        val narrow = context.resources.configuration.smallestScreenWidthDp < 600
        collapsed = narrow
        if (words == null) buildCard(tool)
        buildBar()
        refresh()
    }

    fun hide() {
        card?.let { host.removeView(it) }
        bar?.let { host.removeView(it) }
        card = null
        bar = null
        prompt = null
        add = null
        undo = null
        body = null
        rows.clear()
        tool = null
    }

    /** The shape changed (a finger, or a number): bring the numbers, the line and the buttons up to date. */
    fun refresh() {
        val t = tool ?: return
        updating = true
        try {
            val now = t.fields().associateBy { it.key }
            for (row in rows) {
                val f = now[row.field.key] ?: continue
                when (row.field.kind) {
                    DrawTool.Field.Kind.FLAG -> (row.boxes[0] as CheckBox).isChecked = f.value == "true"
                    DrawTool.Field.Kind.POINT -> {
                        val parts = f.value.split(',').map { it.trim() }
                        show(row.boxes[0] as EditText, parts.getOrElse(0) { "" })
                        show(row.boxes[1] as EditText, parts.getOrElse(1) { "" })
                    }
                    else -> {
                        val first = row.boxes[0]
                        if (first is EditText) show(first, f.value) else (first as TextView).text = f.value
                    }
                }
            }
        } finally {
            updating = false
        }
        prompt?.setText(words?.prompts?.get(t.prompt()) ?: promptText(t.prompt()))
        add?.isEnabled = t.canConfirm()
        undo?.isEnabled = t.started
    }

    /** A finger went onto the sheet: a number that was being typed is finished (the keyboard goes away). */
    fun blur() {
        val focused = card?.findFocus() ?: return
        focused.clearFocus()
        val input = context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
        input?.hideSoftInputFromWindow(host.windowToken, 0)
    }

    /** A box shows [text] unless the person is typing in it right now (that would move the cursor under the finger). */
    private fun show(box: EditText, text: String) {
        if (box.hasFocus()) return
        if (box.text.toString() != text) box.setText(text)
        box.setTextColor(ContextCompat.getColor(context, R.color.textPrimary))
    }

    @StringRes
    private fun promptText(p: DrawTool.Prompt): Int = when (p) {
        DrawTool.Prompt.START -> R.string.dr_p_START
        DrawTool.Prompt.END -> R.string.dr_p_END
        DrawTool.Prompt.CORNER -> R.string.dr_p_CORNER
        DrawTool.Prompt.OPPOSITE -> R.string.dr_p_OPPOSITE
        DrawTool.Prompt.CENTER -> R.string.dr_p_CENTER
        DrawTool.Prompt.RADIUS -> R.string.dr_p_RADIUS
        DrawTool.Prompt.ARC_START -> R.string.dr_p_ARC_START
        DrawTool.Prompt.ARC_END -> R.string.dr_p_ARC_END
        DrawTool.Prompt.MAJOR -> R.string.dr_p_MAJOR
        DrawTool.Prompt.MINOR -> R.string.dr_p_MINOR
        DrawTool.Prompt.NEXT_POINT -> R.string.dr_p_NEXT_POINT
        DrawTool.Prompt.POSITION -> R.string.dr_p_POSITION
        DrawTool.Prompt.SECOND -> R.string.dr_p_SECOND
        DrawTool.Prompt.OFFSET -> R.string.dr_p_OFFSET
        DrawTool.Prompt.CONFIRM -> R.string.dr_p_CONFIRM
        DrawTool.Prompt.THIRD -> R.string.dr_p_THIRD
        DrawTool.Prompt.ARROW -> R.string.dr_p_ARROW
        DrawTool.Prompt.STROKE -> R.string.dr_p_STROKE
    }

    @StringRes
    private fun labelOf(key: String): Int = when (key) {
        "start" -> R.string.dr_f_start
        "len" -> R.string.dr_f_len
        "ang" -> R.string.dr_f_ang
        "corner" -> R.string.dr_f_corner
        "w" -> R.string.dr_f_w
        "h" -> R.string.dr_f_h
        "center" -> R.string.dr_f_center
        "radius" -> R.string.dr_f_radius
        "a0" -> R.string.dr_f_a0
        "a1" -> R.string.dr_f_a1
        "sides" -> R.string.dr_f_sides
        "rot" -> R.string.dr_f_rot
        "major" -> R.string.dr_f_major
        "ratio" -> R.string.dr_f_ratio
        "last" -> R.string.dr_f_last
        "closed" -> R.string.dr_f_closed
        "p1" -> R.string.dr_f_p1
        "p2" -> R.string.dr_f_p2
        "p3" -> R.string.dr_f_p3
        "block" -> R.string.dr_f_block
        "scale" -> R.string.dr_f_scale
        "offset" -> R.string.dr_f_offset
        "at" -> R.string.dr_f_at
        "height" -> R.string.dr_f_height
        "text" -> R.string.dr_f_text
        "layer" -> R.string.dr_f_layer
        else -> R.string.dr_f_text
    }

    // ------------------------------------------------------------------------------------------- the card

    private fun buildCard(t: DrawTool) {
        val box = LinearLayout(context)
        box.orientation = LinearLayout.VERTICAL
        box.background = ContextCompat.getDrawable(context, R.drawable.bg_draw_card)
        box.setPadding(dp(8), dp(4), dp(8), dp(6))
        box.isClickable = true // a touch on the card is not a point of the shape

        val header = TextView(context)
        header.setText(R.string.dr_numbers)
        header.textSize = 12f
        header.setTextColor(ContextCompat.getColor(context, R.color.panelTextPrimary))
        header.gravity = Gravity.CENTER_VERTICAL
        header.minHeight = dp(34)
        header.compoundDrawablePadding = dp(6)
        header.setCompoundDrawablesRelativeWithIntrinsicBounds(ContextCompat.getDrawable(context, R.drawable.ic_sliders), null, null, null)
        TextViewCompat.setCompoundDrawableTintList(header, ContextCompat.getColorStateList(context, R.color.btn_text))
        header.isClickable = true
        header.isFocusable = true
        CadUi.tip(header, context.getString(R.string.tip_draw_numbers))
        box.addView(header)

        val list = LinearLayout(context)
        list.orientation = LinearLayout.VERTICAL
        t.fields().forEach { f -> list.addView(buildRow(t, f)) }
        val scroll = LimitedScrollView(context) { host.height * 55 / 100 }
        scroll.isVerticalScrollBarEnabled = false
        scroll.addView(list)
        scroll.visibility = if (collapsed) View.GONE else View.VISIBLE
        box.addView(scroll)
        body = scroll

        header.setOnClickListener {
            collapsed = !collapsed
            scroll.visibility = if (collapsed) View.GONE else View.VISIBLE
        }

        val lp = FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.END)
        lp.setMargins(0, dp(8), dp(8), 0)
        host.addView(box, lp)
        card = box
    }

    private fun buildRow(t: DrawTool, f: DrawTool.Field): View {
        val row = LinearLayout(context)
        row.orientation = LinearLayout.HORIZONTAL
        row.gravity = Gravity.CENTER_VERTICAL
        row.setPadding(0, dp(2), 0, dp(2))

        if (f.kind == DrawTool.Field.Kind.FLAG) {
            val check = CheckBox(context)
            check.setText(labelOf(f.key))
            check.textSize = 12f
            check.setTextColor(ContextCompat.getColor(context, R.color.panelTextPrimary))
            check.setOnCheckedChangeListener { _, on ->
                if (updating) return@setOnCheckedChangeListener
                t.set(f.key, on.toString())
                callbacks.onDrawTyped()
                refresh()
            }
            row.addView(check)
            rows += Row(f, listOf(check))
            return row
        }

        val label = TextView(context)
        label.setText(labelOf(f.key))
        label.textSize = 11f
        label.setTextColor(ContextCompat.getColor(context, R.color.panelTextSecondary))
        row.addView(label, LinearLayout.LayoutParams(dp(72), ViewGroup.LayoutParams.WRAP_CONTENT))

        val boxes: List<View>
        when (f.kind) {
            DrawTool.Field.Kind.POINT -> {
                val x = box(InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED, 74)
                val y = box(InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED, 74)
                val push = { send(t, f.key, "${x.text}, ${y.text}", x, y) }
                x.addTextChangedListener(watcher(x, push))
                y.addTextChangedListener(watcher(y, push))
                row.addView(x)
                row.addView(gap())
                row.addView(y)
                boxes = listOf(x, y)
            }
            DrawTool.Field.Kind.TEXT -> {
                if (f.key == "layer" && callbacks.drawLayers().isNotEmpty()) {
                    // the layer is chosen from the layers of the drawing; the button shows the one now chosen
                    val pick = CadUi.pill(
                        context, f.value, CadUi.Look.NORMAL, Glyph(R.drawable.ic_layers, R.string.tip_draw_layer)
                    ) { chooseLayer(t) }
                    pick.maxWidth = dp(154)
                    row.addView(pick)
                    boxes = listOf(pick)
                } else {
                    val e = box(InputType.TYPE_CLASS_TEXT, 154)
                    e.addTextChangedListener(watcher(e) { send(t, f.key, e.text.toString(), e) })
                    row.addView(e)
                    boxes = listOf(e)
                }
            }
            DrawTool.Field.Kind.INT -> {
                val e = box(InputType.TYPE_CLASS_NUMBER, 74)
                e.addTextChangedListener(watcher(e) { send(t, f.key, e.text.toString(), e) })
                row.addView(e)
                boxes = listOf(e)
            }
            else -> {
                val e = box(InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED, 74)
                e.addTextChangedListener(watcher(e) { send(t, f.key, e.text.toString(), e) })
                row.addView(e)
                boxes = listOf(e)
            }
        }
        rows += Row(f, boxes)
        return row
    }

    private fun chooseLayer(t: DrawTool) {
        val names = callbacks.drawLayers()
        AlertDialog.Builder(context)
            .setTitle(R.string.dr_f_layer)
            .setSingleChoiceItems(CadUi.dialogChoices(context, names), names.indexOf(t.layer)) { dialog, i ->
                t.set("layer", names[i])
                callbacks.onDrawLayerPicked(names[i])
                dialog.dismiss()
                refresh()
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** A small light text box (never mistaken for a button). */
    private fun box(inputType: Int, widthDp: Int): EditText {
        val e = EditText(context)
        e.inputType = inputType
        e.setSingleLine(true)
        e.textSize = 12f
        e.minHeight = dp(34)
        e.setTextColor(ContextCompat.getColor(context, R.color.textPrimary))
        e.setHintTextColor(ContextCompat.getColor(context, R.color.textSecondary))
        e.hint = "–"
        e.background = ContextCompat.getDrawable(context, R.drawable.bg_input)
        e.setPadding(dp(8), dp(4), dp(8), dp(4))
        e.setSelectAllOnFocus(true)
        e.layoutParams = LinearLayout.LayoutParams(dp(widthDp), ViewGroup.LayoutParams.WRAP_CONTENT)
        return e
    }

    private fun gap(): View = View(context).apply { layoutParams = LinearLayout.LayoutParams(dp(5), 1) }

    /** Only what the person types counts: a change that the panel makes itself (following the finger) is not sent back. */
    private fun watcher(source: EditText, onUser: () -> Unit) = object : TextWatcher {
        override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
        override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
        override fun afterTextChanged(s: Editable?) {
            if (updating || !source.hasFocus()) return
            onUser()
        }
    }

    private fun send(t: DrawTool, key: String, raw: String, vararg boxes: EditText) {
        val ok = t.set(key, raw)
        val color = if (ok) R.color.textPrimary else R.color.inputInvalid
        boxes.forEach { it.setTextColor(ContextCompat.getColor(context, color)) }
        if (ok) {
            callbacks.onDrawTyped()
            refresh()
        }
    }

    // ------------------------------------------------------------------------------------------- the bar

    private fun buildBar() {
        val column = LinearLayout(context)
        column.orientation = LinearLayout.VERTICAL
        column.gravity = Gravity.CENTER_HORIZONTAL

        val line = TextView(context)
        line.textSize = 13f
        line.setTextColor(Color.WHITE)
        line.gravity = Gravity.CENTER
        line.background = ContextCompat.getDrawable(context, R.drawable.bg_overlay_chip)
        line.setPadding(dp(14), dp(7), dp(14), dp(7))
        val lineLp = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
        lineLp.bottomMargin = dp(8)
        column.addView(line, lineLp)
        prompt = line

        val buttons = LinearLayout(context)
        buttons.orientation = LinearLayout.HORIZONTAL
        buttons.gravity = Gravity.CENTER
        val addPill = CadUi.pill(
            context, context.getString(words?.confirm ?: R.string.ed_add), CadUi.Look.PRIMARY,
            Glyph(R.drawable.ic_check, words?.confirm ?: R.string.tip_draw_add)
        ) { callbacks.onDrawConfirm() }
        val undoPill = CadUi.pill(
            context, context.getString(R.string.dr_undo_point), CadUi.Look.NORMAL,
            Glyph(R.drawable.ic_undo, R.string.tip_draw_undo)
        ) {
            tool?.undoPoint()
            callbacks.onDrawTyped()
            refresh()
        }
        val cancelPill = CadUi.pill(
            context, context.getString(R.string.dr_cancel), CadUi.Look.DANGER,
            Glyph(R.drawable.ic_close, R.string.tip_draw_cancel)
        ) { callbacks.onDrawCancel() }
        for (pill in listOf(addPill, undoPill, cancelPill)) {
            val lp = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            lp.marginStart = dp(4)
            lp.marginEnd = dp(4)
            buttons.addView(pill, lp)
        }
        // WRAP_CONTENT on purpose: the default of a vertical LinearLayout is MATCH_PARENT, which squeezed this row into
        // the width of the hint line above it (the last button was cut to "O..."). Same cause as in MeasureBar.
        column.addView(buttons, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        add = addPill
        undo = undoPill

        val lp = FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
        lp.bottomMargin = dp(12)
        host.addView(column, lp)
        bar = column
    }

    /** A scroll view that is no taller than [limit] pixels (the card must not cover the whole sheet). */
    private class LimitedScrollView(context: Context, private val limit: () -> Int) : ScrollView(context) {
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val cap = limit().coerceAtLeast(CadUi.dp(context, 120))
            super.onMeasure(widthMeasureSpec, MeasureSpec.makeMeasureSpec(cap, MeasureSpec.AT_MOST))
        }
    }
}
