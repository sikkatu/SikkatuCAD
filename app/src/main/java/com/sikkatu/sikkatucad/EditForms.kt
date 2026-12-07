// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.text.InputType
import android.view.View
import android.view.ViewGroup
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

/** One input of a form. [key] is the name of the parameter of the API. */
data class FormField(
    val key: String,
    val label: String,
    val kind: Kind,
    /** NUMBER and INT: the number; TEXT: the text; POINT: `x, y` or `x, y, z` (z is kept as it is); POINT3: `x, y, z` all three shown; POINTS: one `x, y[, bulge]` per line; FLAG: `true` / `false`. */
    val initial: String = ""
) {
    enum class Kind { NUMBER, INT, TEXT, POINT, POINT3, POINTS, FLAG }
}

/** A form that is built from [FormField]s and answers with the JSON the API takes. */
class EditForm(private val context: Context, private val fields: List<FormField>) {

    val view = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        val pad = (16 * context.resources.displayMetrics.density).toInt()
        setPadding(pad, pad / 2, pad, 0)
    }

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
                    row.addView(x, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    row.addView(y, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    view.addView(row)
                    listOf(x, y)
                }
                FormField.Kind.POINT3 -> {
                    val parts = f.initial.split(',').map { it.trim() }
                    val row = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL }
                    val boxes = (0 until 3).map { edit(parts.getOrElse(it) { "" }, decimal = true) }
                    boxes.forEach { row.addView(it, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)) }
                    view.addView(row)
                    boxes
                }
                FormField.Kind.POINTS -> listOf(edit(f.initial, multiline = true, decimal = true))
                FormField.Kind.FLAG -> listOf(CheckBox(context).apply {
                    text = f.label
                    isChecked = f.initial == "true"
                })
            }
            if (f.kind != FormField.Kind.POINT && f.kind != FormField.Kind.POINT3) created.forEach { view.addView(it) }
            inputs[f.key] = created
        }
    }

    private fun caption(text: String) = TextView(context).apply {
        this.text = text
        textSize = 12f
        setPadding(0, (8 * context.resources.displayMetrics.density).toInt(), 0, 0)
    }

    private fun edit(value: String, decimal: Boolean = false, multiline: Boolean = false) = EditText(context).apply {
        setText(value)
        setSelectAllOnFocus(true)
        inputType = when {
            multiline && decimal -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            multiline -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            decimal -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED
            else -> InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_SIGNED
        }
    }

    private fun text(v: View) = (v as EditText).text.toString().trim()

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
