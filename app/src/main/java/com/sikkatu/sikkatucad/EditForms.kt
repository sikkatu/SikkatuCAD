// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.text.InputType
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.ArrayAdapter
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Spinner
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

/** One input of a form. [key] is the name of the parameter of the API. */
data class FormField(
    val key: String,
    val label: String,
    val kind: Kind,
    /** NUMBER and INT: the number; TEXT: the text; POINT: `x, y` or `x, y, z` (z is kept as it is); POINT3: `x, y, z` all three shown; POINTS: one `x, y[, bulge]` per line; FLAG: `true` / `false`; CHOICE: one of [options]. */
    val initial: String = "",
    /** CHOICE: the values offered (the first empty one means "leave it out"). */
    val options: List<String> = emptyList()
) {
    enum class Kind { NUMBER, INT, TEXT, POINT, POINT3, POINTS, FLAG, CHOICE }
}

/**
 * A form that is built from [FormField]s and answers with the JSON the API takes.
 * [onPanel]: the form sits in a dark side panel (light text boxes with dark text, light captions);
 * otherwise it is in a dialog and keeps the colours of the dialog.
 */
class EditForm(private val context: Context, private val fields: List<FormField>, private val onPanel: Boolean = false) {

    val view = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        val pad = if (onPanel) 0 else (16 * context.resources.displayMetrics.density).toInt()
        setPadding(pad, pad / 2, pad, 0)
    }

    private fun dp(v: Int): Int = CadUi.dp(context, v)

    private val inputs = LinkedHashMap<String, List<View>>()
    private val hiddenZ = HashMap<String, Double>()

    init {
        fields.forEach { f ->
            if (f.kind != FormField.Kind.FLAG) view.addView(caption(f.label))
            val created: List<View> = when (f.kind) {
                FormField.Kind.NUMBER -> listOf(edit(f.initial, decimal = true))
                FormField.Kind.INT -> listOf(edit(f.initial, decimal = false))
                FormField.Kind.TEXT -> listOf(edit(f.initial, multiline = true))
                FormField.Kind.POINT -> {
                    val parts = f.initial.split(',').map { it.trim() }
                    hiddenZ[f.key] = parts.getOrNull(2)?.toDoubleOrNull() ?: 0.0
                    val row = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL }
                    val x = edit(parts.getOrElse(0) { "" }, decimal = true)
                    val y = edit(parts.getOrElse(1) { "" }, decimal = true)
                    row.addView(x, cell(last = false))
                    row.addView(y, cell(last = true))
                    view.addView(row)
                    listOf(x, y)
                }
                FormField.Kind.POINT3 -> {
                    val parts = f.initial.split(',').map { it.trim() }
                    val row = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL }
                    val boxes = (0 until 3).map { edit(parts.getOrElse(it) { "" }, decimal = true) }
                    boxes.forEachIndexed { i, box -> row.addView(box, cell(last = i == boxes.lastIndex)) }
                    view.addView(row)
                    boxes
                }
                FormField.Kind.POINTS -> listOf(edit(f.initial, multiline = true, decimal = true))
                FormField.Kind.FLAG -> listOf(CheckBox(context).apply {
                    text = f.label
                    isChecked = f.initial == "true"
                    if (onPanel) setTextColor(ContextCompat.getColor(context, R.color.panelTextPrimary))
                })
                FormField.Kind.CHOICE -> listOf(Spinner(context).apply {
                    adapter = ArrayAdapter(context, android.R.layout.simple_spinner_dropdown_item, f.options)
                    val at = f.options.indexOf(f.initial)
                    if (at >= 0) setSelection(at)
                })
            }
            if (f.kind != FormField.Kind.POINT && f.kind != FormField.Kind.POINT3) created.forEach { view.addView(it) }
            inputs[f.key] = created
        }
    }

    /** A cell of a row of boxes: equal width, a gap after every box but the last. */
    private fun cell(last: Boolean) = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
        if (!last) marginEnd = dp(6)
    }

    private fun caption(text: String) = TextView(context).apply {
        this.text = text
        textSize = 12f
        setPadding(0, dp(8), 0, dp(2))
        if (onPanel) setTextColor(ContextCompat.getColor(context, R.color.panelTextSecondary))
    }

    private fun edit(value: String, decimal: Boolean = false, multiline: Boolean = false) = EditText(context).apply {
        setText(value)
        // What is shown is a default or the old value: typing replaces it (a tap, the first focus of a dialog, the keyboard).
        setSelectAllOnFocus(true)
        setOnFocusChangeListener { v, hasFocus -> if (hasFocus) v.post { (v as EditText).selectAll() } }
        if (onPanel) {
            setTextColor(ContextCompat.getColor(context, R.color.textPrimary))
            setHintTextColor(ContextCompat.getColor(context, R.color.textSecondary))
            background = ContextCompat.getDrawable(context, R.drawable.bg_input)
            setPadding(dp(10), dp(8), dp(10), dp(8))
        }
        inputType = when {
            multiline && decimal -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            multiline -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            decimal -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
            else -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_SIGNED
        }
    }

    private fun text(v: View) = (v as EditText).text.toString().trim()

    /** The first text box gets the focus with its text selected (a dialog calls this when it is shown). */
    fun focusFirst() {
        val first = inputs.values.firstOrNull()?.firstOrNull() as? EditText ?: return
        first.requestFocus()
        first.post { first.selectAll() }
    }

    /**
     * The values as JSON. With [onlyChanged] a field that still shows its initial text is left out, so an edit
     * of one number does not rewrite the others. A bad number fails with the label of its field.
     */
    fun collect(onlyChanged: Boolean = false): Result<JSONObject> = runCatching {
        val out = JSONObject()
        for (f in fields) {
            val views = inputs.getValue(f.key)
            when (f.kind) {
                FormField.Kind.FLAG -> {
                    val now = (views[0] as CheckBox).isChecked
                    if (!onlyChanged || now != (f.initial == "true")) out.put(f.key, now)
                }
                FormField.Kind.NUMBER, FormField.Kind.INT -> {
                    val raw = text(views[0])
                    if (onlyChanged && raw == f.initial) continue
                    if (raw.isEmpty() && !onlyChanged) continue
                    val n = parse(raw) ?: throw IllegalArgumentException(f.label)
                    if (f.kind == FormField.Kind.INT) out.put(f.key, n.toLong()) else out.put(f.key, n)
                }
                FormField.Kind.TEXT -> {
                    val raw = (views[0] as EditText).text.toString()
                    if (onlyChanged && raw == f.initial) continue
                    out.put(f.key, raw)
                }
                FormField.Kind.POINT -> {
                    val xs = text(views[0])
                    val ys = text(views[1])
                    val parts = f.initial.split(',').map { it.trim() }
                    if (onlyChanged && xs == parts.getOrElse(0) { "" } && ys == parts.getOrElse(1) { "" }) continue
                    if (xs.isEmpty() && ys.isEmpty() && !onlyChanged) continue
                    val x = parse(xs) ?: throw IllegalArgumentException(f.label)
                    val y = parse(ys) ?: throw IllegalArgumentException(f.label)
                    out.put(f.key, JSONArray().put(x).put(y).put(hiddenZ[f.key] ?: 0.0))
                }
                FormField.Kind.POINT3 -> {
                    val raws = views.map { text(it) }
                    val parts = f.initial.split(',').map { it.trim() }
                    if (onlyChanged && raws.indices.all { raws[it] == parts.getOrElse(it) { "" } }) continue
                    if (raws.all { it.isEmpty() } && !onlyChanged) continue
                    val nums = raws.map { parse(it) ?: throw IllegalArgumentException(f.label) }
                    out.put(f.key, JSONArray(nums))
                }
                FormField.Kind.CHOICE -> {
                    val now = (views[0] as Spinner).selectedItem?.toString().orEmpty()
                    if (onlyChanged && now == f.initial) continue
                    if (now.isNotEmpty()) out.put(f.key, now)
                }
                FormField.Kind.POINTS -> {
                    val raw = (views[0] as EditText).text.toString()
                    if (onlyChanged && raw.trim() == f.initial.trim()) continue
                    val rows = JSONArray()
                    for (line in raw.lines().map { it.trim() }.filter { it.isNotEmpty() }) {
                        val nums = line.split(',', ';', ' ').filter { it.isNotBlank() }.map { parse(it) ?: throw IllegalArgumentException(f.label) }
                        if (nums.size !in 2..3) throw IllegalArgumentException(f.label)
                        rows.put(JSONArray(nums))
                    }
                    out.put(f.key, rows)
                }
            }
        }
        out
    }

    companion object {
        fun parse(raw: String): Double? = raw.trim().replace(',', '.').toDoubleOrNull()?.takeIf { it.isFinite() }

        /** A number as short text: `12.5`, not `12.500000`. */
        fun fmt(v: Double): String {
            val s = String.format(Locale.US, "%.6f", v).trimEnd('0').trimEnd('.')
            return if (s == "-0") "0" else s
        }

        /**
         * The fields of the `geom` of an entity (`get`): the keys are the ones `set_geom` takes.
         * [label] turns a key into the words of the user (a key it does not know is shown as it is).
         */
        fun fieldsOfGeom(geom: JSONObject, label: (String) -> String): List<FormField> {
            val out = ArrayList<FormField>()
            val keys = geom.keys()
            while (keys.hasNext()) {
                val k = keys.next()
                when (val v = geom.opt(k)) {
                    is Number -> out += FormField(k, label(k), FormField.Kind.NUMBER, fmt(v.toDouble()))
                    is Boolean -> out += FormField(k, label(k), FormField.Kind.FLAG, v.toString())
                    is String -> out += FormField(k, label(k), FormField.Kind.TEXT, v)
                    is JSONArray -> {
                        if (v.length() > 0 && v.opt(0) is JSONArray) {
                            val lines = (0 until v.length()).joinToString("\n") { i ->
                                DrawingEditor.numbers(v.optJSONArray(i)).joinToString(", ") { fmt(it) }
                            }
                            out += FormField(k, label(k), FormField.Kind.POINTS, lines)
                        } else {
                            out += FormField(k, label(k), FormField.Kind.POINT, DrawingEditor.numbers(v).joinToString(", ") { fmt(it) })
                        }
                    }
                    else -> Unit // null (an optional value that is not set): nothing to show
                }
            }
            return out
        }
    }
}

/**
 * A dialog around an [EditForm]: the first box has the focus and the keyboard, its default text is selected.
 * [message]: a line above the form (where the value lives); [neutralLabel] with [onNeutral]: a third button (remove).
 */
object FormDialog {
    fun show(
        context: Context,
        title: String,
        form: EditForm,
        okLabel: String,
        cancelLabel: String,
        message: String? = null,
        neutralLabel: String? = null,
        onNeutral: (() -> Unit)? = null,
        onOk: () -> Unit,
    ) {
        val scroll = ScrollView(context)
        scroll.addView(form.view)
        val builder = AlertDialog.Builder(context)
            .setTitle(title)
            .setView(scroll)
            .setPositiveButton(okLabel) { _, _ -> onOk() }
            .setNegativeButton(cancelLabel, null)
        if (!message.isNullOrEmpty()) builder.setMessage(message)
        if (neutralLabel != null && onNeutral != null) builder.setNeutralButton(neutralLabel) { _, _ -> onNeutral() }
        val dialog = builder.create()
        dialog.setOnShowListener { form.focusFirst() }
        dialog.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE)
        dialog.show()
    }
}
