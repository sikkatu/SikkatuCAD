// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.widget.AutoCompleteTextView
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import androidx.core.content.ContextCompat
import org.json.JSONArray
import org.json.JSONObject
import java.util.Locale

/** One layer of a wall as the person edits it: the name of its material, its thickness in millimetres, an air gap or not. */
data class WallLayer(val material: String, val mm: Double, val ventilated: Boolean = false)

/**
 * C14.2: the layers of a wall in millimetres, between the screen and the core. Plain Kotlin (no Android classes), so a
 * JVM test runs it; [WallLayersDialog] is the screen.
 */
object WallLayers {
    /** The layers of a wall type of `palette` (`layers: [{name, thickness (m), ventilated}]`). */
    fun fromType(type: JSONObject): List<WallLayer> {
        val a = type.optJSONArray("layers") ?: return emptyList()
        return List(a.length()) { i ->
            val l = a.getJSONObject(i)
            WallLayer(l.optString("name").ifEmpty { l.optString("material") }, round(l.optDouble("thickness") * 1000.0), l.optBoolean("ventilated"))
        }
    }

    /** The layers of a wall from `quick_report` (`layers: [{material, thickness, ventilated}]`), or one layer of its thickness. */
    fun fromReport(q: JSONObject): List<WallLayer> {
        val a = q.optJSONArray("layers")
        if (a == null || a.length() == 0) {
            val t = q.optDouble("thickness", 0.2)
            return listOf(WallLayer("", round(t * 1000.0)))
        }
        return List(a.length()) { i ->
            val l = a.getJSONObject(i)
            WallLayer(l.optString("material"), round(l.optDouble("thickness") * 1000.0), l.optBoolean("ventilated"))
        }
    }

    /** `layers` of `add_wall` and `set_wall_layers`: metres. */
    fun toParams(layers: List<WallLayer>): JSONArray = JSONArray().apply {
        layers.forEach { put(JSONObject().put("material", it.material.trim()).put("thickness", it.mm / 1000.0).put("ventilated", it.ventilated)) }
    }

    fun totalMm(layers: List<WallLayer>): Double = layers.sumOf { it.mm }

    /** A number of millimetres as it is shown: whole, or with the tenths it has. */
    fun mmText(v: Double): String = if (v == Math.rint(v)) v.toLong().toString() else String.format(Locale.ROOT, "%.1f", v)

    /** What is wrong with the layers: null when they can go to the core; else the index (from 1) and the problem. */
    fun problem(layers: List<WallLayer>): Pair<Int, String>? {
        if (layers.isEmpty()) return 0 to "empty"
        layers.forEachIndexed { i, l ->
            if (l.material.isBlank()) return (i + 1) to "material"
            if (!(l.mm > 0.0 && l.mm <= 2000.0)) return (i + 1) to "mm"
        }
        return null
    }

    /**
     * The person's own palette (`palette.user.json`, or null when there is none) with the wall type [name] put in or
     * replaced (the same name is the same type). Its id is made from the name. The core checks the file when it is added.
     */
    fun putUserType(palette: String?, name: String, layers: List<WallLayer>): String {
        val root = palette?.takeIf { it.isNotBlank() }?.let { JSONObject(it) } ?: JSONObject().put("version", 1).put("categories", JSONArray())
        if (!root.has("categories")) root.put("categories", JSONArray())
        val old = root.optJSONArray("wall_types") ?: JSONArray()
        val kept = JSONArray()
        for (i in 0 until old.length()) {
            val t = old.getJSONObject(i)
            if (t.optString("name") != name.trim()) kept.put(t)
        }
        val type = JSONObject()
            .put("id", idOf(name))
            .put("name", name.trim())
            .put("layers", toParams(layers))
        kept.put(type)
        root.put("wall_types", kept)
        return root.toString(2)
    }

    /** `user_` and the letters and digits of the name (any alphabet), then a short hash so that two names never meet. */
    fun idOf(name: String): String {
        val word = name.trim().lowercase(Locale.ROOT).map { if (it.isLetterOrDigit()) it else '_' }.joinToString("").trim('_').take(32)
        val hash = Integer.toHexString(name.trim().hashCode()).padStart(8, '0')
        return "user_${word}_$hash"
    }

    private fun round(v: Double): Double = Math.round(v * 10.0) / 10.0
}

/**
 * The editor of the layers of a wall: one row per layer (material, millimetres, remove), "+ layer", the total thickness
 * live, and "save as my wall type" with its name. [materials] are offered while typing; a material of one's own words
 * is taken as it is. [airGaps] are the names of the materials that are ventilated air gaps.
 */
class WallLayersDialog(
    base: Context,
    private val title: String,
    initial: List<WallLayer>,
    private val materials: List<String>,
    private val airGaps: Set<String>,
    private val allowSave: Boolean,
    private val onError: (String) -> Unit,
    private val onOk: (layers: List<WallLayer>, saveAs: String?) -> Unit,
) {
    private val context: Context = CadUi.dialogContext(base)
    private fun dp(v: Int) = CadUi.dp(context, v)
    private val rows = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
    private val total = TextView(context).apply {
        setPadding(0, dp(8), 0, dp(4))
        setTextColor(ContextCompat.getColor(context, R.color.panelTextSecondary))
    }
    private val save = CheckBox(context).apply { text = context.getString(R.string.ifc_layers_save) }
    private val saveName = EditText(context).apply {
        hint = context.getString(R.string.ifc_layers_save_name)
        CadUi.styleInput(this)
        inputType = InputType.TYPE_CLASS_TEXT
        visibility = View.GONE
    }

    private class Row(val view: View, val material: AutoCompleteTextView, val mm: EditText)

    private val list = ArrayList<Row>()

    init {
        (if (initial.isEmpty()) listOf(WallLayer("", 200.0)) else initial).forEach { addRow(it) }
        save.setOnCheckedChangeListener { _, on -> saveName.visibility = if (on) View.VISIBLE else View.GONE }
    }

    private fun addRow(l: WallLayer) {
        val line = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(2), 0, dp(2))
        }
        val mat = AutoCompleteTextView(context).apply {
            setText(l.material)
            hint = context.getString(R.string.ifc_layer_material)
            CadUi.styleInput(this)
            inputType = InputType.TYPE_CLASS_TEXT
            threshold = 1
            setAdapter(CadUi.DarkList(context, materials, android.R.layout.simple_dropdown_item_1line))
            setOnFocusChangeListener { v, has -> if (has && (v as AutoCompleteTextView).text.isEmpty()) v.post { v.showDropDown() } }
            setOnClickListener { showDropDown() }
        }
        val mm = EditText(context).apply {
            setText(WallLayers.mmText(l.mm))
            hint = context.getString(R.string.ifc_layer_mm)
            CadUi.styleInput(this)
            inputType = InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL
            setSelectAllOnFocus(true)
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun afterTextChanged(s: Editable?) = showTotal()
            })
        }
        val unit = TextView(context).apply {
            text = context.getString(R.string.ifc_layer_mm)
            setPadding(dp(4), 0, dp(8), 0)
            setTextColor(ContextCompat.getColor(context, R.color.panelTextSecondary))
        }
        val remove = TextView(context).apply {
            text = "✕"
            textSize = 18f
            contentDescription = context.getString(R.string.ifc_layer_remove)
            setPadding(dp(8), dp(4), dp(4), dp(4))
            setTextColor(ContextCompat.getColor(context, R.color.panelTextSecondary))
        }
        line.addView(mat, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        line.addView(mm, LinearLayout.LayoutParams(dp(72), ViewGroup.LayoutParams.WRAP_CONTENT))
        line.addView(unit)
        line.addView(remove)
        val row = Row(line, mat, mm)
        remove.setOnClickListener {
            rows.removeView(line)
            list.remove(row)
            showTotal()
        }
        list.add(row)
        rows.addView(line)
        showTotal()
    }

    private fun layers(): List<WallLayer> = list.map { r ->
        val name = r.material.text.toString().trim()
        WallLayer(name, r.mm.text.toString().trim().replace(',', '.').toDoubleOrNull() ?: Double.NaN, name in airGaps)
    }

    private fun showTotal() {
        val sum = layers().filter { !it.mm.isNaN() }.sumOf { it.mm }
        total.text = context.getString(R.string.ifc_layers_total, WallLayers.mmText(Math.round(sum * 10.0) / 10.0))
    }

    fun show() {
        val body = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            val pad = dp(16)
            setPadding(pad, pad / 2, pad, 0)
        }
        body.addView(TextView(context).apply {
            text = context.getString(R.string.ifc_layers_hint)
            textSize = 12f
            setPadding(0, 0, 0, dp(6))
            setTextColor(ContextCompat.getColor(context, R.color.panelTextSecondary))
        })
        body.addView(rows)
        body.addView(CadUi.pill(context, context.getString(R.string.ifc_layer_add), CadUi.Look.NORMAL, null) { addRow(WallLayer("", 10.0)) })
        body.addView(total)
        if (allowSave) {
            body.addView(save)
            body.addView(saveName)
        }
        val scroll = ScrollView(context).apply { addView(body) }
        val dialog = AlertDialog.Builder(context)
            .setTitle(title)
            .setView(scroll)
            .setPositiveButton(R.string.ed_apply, null)
            .setNegativeButton(R.string.s0134, null)
            .create()
        dialog.setOnShowListener {
            // the dialog stays open while a layer is wrong
            dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
                val got = layers()
                val bad = WallLayers.problem(got)
                val name = saveName.text.toString().trim()
                when {
                    bad != null -> onError(
                        when (bad.second) {
                            "empty" -> context.getString(R.string.ifc_layers_empty)
                            "material" -> context.getString(R.string.ifc_layers_bad, bad.first, context.getString(R.string.ifc_layer_need_material))
                            else -> context.getString(R.string.ifc_layers_bad, bad.first, context.getString(R.string.ifc_layer_need_mm))
                        }
                    )
                    save.isChecked && name.isEmpty() -> onError(context.getString(R.string.ifc_layers_save_name))
                    else -> {
                        dialog.dismiss()
                        onOk(got, if (save.isChecked) name else null)
                    }
                }
            }
        }
        dialog.show()
    }
}
