// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject
import java.math.BigDecimal
import java.math.MathContext

/**
 * Turns the reply of the operation `get` (an IFC element with its attributes, property sets and
 * quantity sets, see `ifc_doc.rs`) into rows for the property panel of the 3D viewer. No Android
 * classes besides org.json: unit-tested on the JVM.
 *
 * Android's `JSONObject.optString` returns the text "null" for a JSON null (the reference
 * org.json returns the default), so nothing here reads a nullable field through `optString`.
 */
object PropertyText {

    sealed class Row {
        /** [pset]: the name of the property set the section shows, when a property can be added to it. */
        data class Section(val title: String, val pset: String? = null) : Row()
        /** [edit]: what a tap on the row changes; null for a row that is only read. */
        data class Item(val name: String, val value: String, val edit: Edit? = null) : Row()
    }

    /** What a tap on a row of the panel changes. [current] is the value as the box shows it ("" when there is none). */
    sealed class Edit {
        abstract val current: String

        /** An attribute of the element (`set_attr`); [type] is its declared type (IfcLabel, IfcWallTypeEnum ...). */
        data class Attr(val attribute: String, val type: String?, override val current: String) : Edit()

        /**
         * A value of a property set or a quantity set (`set_prop` with `type` = [measure], so the type of the value
         * stays). [fromType]: the set belongs to the type of the element; a new value is written to the element
         * itself and overrides the type's, and the type's value cannot be removed from here.
         */
        data class Prop(
            val set: String,
            val name: String,
            val measure: String?,
            override val current: String,
            val fromType: Boolean,
            val quantity: Boolean,
        ) : Edit()
    }

    /** How a value is typed in. */
    enum class Input { TEXT, NUMBER, INTEGER, FLAG }

    /**
     * The box for a value of the IFC type [type] (IFCLENGTHMEASURE, IfcLabel ...; null: unknown, typed as text).
     * Null for the types that are not one number or one text (a list of angles, a complex number, raw bits).
     */
    fun inputOf(type: String?): Input? {
        val t = type?.uppercase() ?: return Input.TEXT
        return when (t) {
            "IFCBOOLEAN", "IFCLOGICAL" -> Input.FLAG
            "IFCINTEGER", "IFCPOSITIVEINTEGER", "IFCTIMESTAMP" -> Input.INTEGER
            "IFCCOMPOUNDPLANEANGLEMEASURE", "IFCCOMPLEXNUMBER", "IFCBINARY" -> null
            "IFCDESCRIPTIVEMEASURE" -> Input.TEXT
            "IFCREAL" -> Input.NUMBER
            else -> if (t.endsWith("MEASURE")) Input.NUMBER else Input.TEXT
        }
    }

    /** Typed-in [text] as the JSON value of [input]: a String, Double, Long or Boolean; null when it is not one. */
    fun valueOf(input: Input, text: String): Any? {
        val t = text.trim()
        return when (input) {
            Input.TEXT -> text
            Input.NUMBER -> t.replace(',', '.').toDoubleOrNull()?.takeIf { it.isFinite() }
            Input.INTEGER -> t.toLongOrNull()
            Input.FLAG -> when (t.lowercase()) {
                "true", "1", "yes", "y", "да", "д", "是", ".t." -> true
                "false", "0", "no", "n", "нет", "н", "否", ".f." -> false
                else -> null
            }
        }
    }

    /**
     * A set of the standard (`Pset_*`, `Qto_*`, any case). The core changes or removes a value an element has in such a
     * set of its own, but adds no new property to it and writes no value of the type's set into it (both need the
     * template catalog, which the app does not have): those rows and sets get no pencil and no "+".
     */
    fun standardSet(name: String?): Boolean =
        name != null && (name.startsWith("Pset_", ignoreCase = true) || name.startsWith("Qto_", ignoreCase = true))

    /** The measure a quantity of [kind] (`get`: length, area, volume, count, weight, time, number) holds. */
    fun quantityMeasure(kind: String?): String? = when (kind) {
        "length" -> "IFCLENGTHMEASURE"
        "area" -> "IFCAREAMEASURE"
        "volume" -> "IFCVOLUMEMEASURE"
        "count" -> "IFCCOUNTMEASURE"
        "weight" -> "IFCMASSMEASURE"
        "time" -> "IFCTIMEMEASURE"
        "number" -> "IFCNUMERICMEASURE"
        else -> null
    }

    class Panel(val title: String, val subtitle: String, val rows: List<Row>)

    /** The words of the panel, supplied by the UI (string resources) so that this file stays language-free. */
    class Labels(
        val identity: String,
        val attributes: String,
        val cls: String,
        val guid: String,
        val name: String,
        val storey: String,
        val container: String,
        val type: String,
        val handle: String,
        val noValue: String,
        val rowsSuffix: String,
        /** What the core writes of an element that was changed after the calculation ([STRENGTH], [CHECKED]). */
        val strength: String = STRENGTH,
        val checked: String = CHECKED,
        val yes: String = "true",
        val no: String = "false",
    )

    /** The set and its one property that say whether somebody has reckoned an element since it was changed. */
    const val STRENGTH = "SKT_Strength"
    const val CHECKED = "Checked"

    /** Attributes worth showing; the rest are references and bookkeeping. */
    private val SHOWN_ATTRIBUTES = setOf("Description", "ObjectType", "Tag", "PredefinedType", "LongName", "Category", "NominalValue")

    /** Shown but not typed in: NominalValue is a choice of types, which `set_attr` does not write. */
    private val READ_ONLY_ATTRIBUTES = setOf("NominalValue")

    fun fromIfc(get: JSONObject, l: Labels): Panel {
        val cls = text(get, "class")
        val name = text(get, "name")
        val rows = ArrayList<Row>()
        rows.add(Row.Section(l.identity))
        if (cls != null) rows.add(Row.Item(l.cls, cls))
        val guid = text(get, "guid")
        // an element with no name gets the row too, so that one can be typed in
        if (name != null || guid != null) rows.add(Row.Item(l.name, name ?: l.noValue, Edit.Attr("Name", "IfcLabel", name ?: "")))
        guid?.let { rows.add(Row.Item(l.guid, it)) }
        ref(get.optJSONObject("storey"))?.let { rows.add(Row.Item(l.storey, it)) }
        ref(get.optJSONObject("container"))?.let { rows.add(Row.Item(l.container, it)) }
        ref(get.optJSONObject("type"))?.let { rows.add(Row.Item(l.type, it)) }

        val attrs = ArrayList<Row>()
        val attributes = get.optJSONArray("attributes")
        if (attributes != null) {
            for (i in 0 until attributes.length()) {
                val a = attributes.optJSONObject(i) ?: continue
                val n = text(a, "name") ?: continue
                if (n !in SHOWN_ATTRIBUTES) continue
                val v = scalar(a.opt("value")) ?: continue
                if (v.startsWith("#")) continue
                val edit = if (n in READ_ONLY_ATTRIBUTES) null else Edit.Attr(n, text(a, "type"), v)
                attrs.add(Row.Item(n, v, edit))
            }
        }
        if (attrs.isNotEmpty()) {
            rows.add(Row.Section(l.attributes))
            rows.addAll(attrs)
        }

        sets(get.optJSONArray("property_sets"), rows, l, quantities = false) { p, set, out -> propertyRows(p, "", set, out, l) }
        sets(get.optJSONArray("quantity_sets"), rows, l, quantities = true) { q, set, out -> quantityRows(q, "", set, out, l) }
        return Panel(name ?: cls ?: "?", if (name != null) cls ?: "" else "", rows)
    }

    /**
     * True when the element is pinned in the SIKKATU project: its property set `SKT_Element` says `locked` = true.
     * A program that owns the element will not take a change of it back, so the editor warns first.
     */
    fun isLocked(get: JSONObject): Boolean {
        val sets = get.optJSONArray("property_sets") ?: return false
        for (i in 0 until sets.length()) {
            val s = sets.optJSONObject(i) ?: continue
            if (text(s, "name") != "SKT_Element") continue
            val props = s.optJSONArray("properties") ?: continue
            for (k in 0 until props.length()) {
                val p = props.optJSONObject(k) ?: continue
                if (text(p, "name") != "locked") continue
                val v = (p.opt("value") as? JSONObject)?.opt("value")
                val on = when (v) {
                    is Boolean -> v
                    is String -> v.equals("true", true) || v == ".T." || v.equals("TRUE", true)
                    else -> false
                }
                if (on) return true
            }
        }
        return false
    }

    /** Drawings have no properties in phase 4B: the handle is all there is. */
    fun fromHandle(handle: String, l: Labels): Panel =
        Panel(handle, "", listOf(Row.Section(l.identity), Row.Item(l.handle, handle)))

    /** The set a row belongs to: its name (null when the file gives none) and whether it is the type's. */
    private class SetOf(val name: String?, val fromType: Boolean, val quantities: Boolean)

    private fun sets(
        arr: JSONArray?,
        rows: MutableList<Row>,
        l: Labels,
        quantities: Boolean,
        each: (JSONObject, SetOf, MutableList<Row>) -> Unit,
    ) {
        if (arr == null) return
        for (i in 0 until arr.length()) {
            val s = arr.optJSONObject(i) ?: continue
            val name = text(s, "name")
            val title = if (name == STRENGTH) l.strength else name ?: "?"
            // `get` gives "occurrence", or {"type_id": n} for a set of the element's type
            val raw = if (s.isNull("source")) null else s.opt("source")
            val fromType = raw != null && raw != "occurrence"
            val shown = when (raw) {
                null, "occurrence" -> title
                is String -> "$title · $raw"
                else -> "$title · ${l.type}"
            }
            // a property can be added to a set of the element's own, and to a standard set (from its definition, a new
            // set of the element when the type holds it); other quantities come with their kind, not typed in
            val addable = name != null && name != STRENGTH && (standardSet(name) || (!quantities && !fromType))
            rows.add(Row.Section(shown, if (addable) name else null))
            val set = SetOf(name, fromType, quantities)
            val items = ArrayList<Row>()
            val list = s.optJSONArray("properties") ?: s.optJSONArray("quantities")
            if (list != null) {
                for (k in 0 until list.length()) {
                    val e = list.optJSONObject(k) ?: continue
                    each(e, set, items)
                }
            }
            rows.addAll(items)
        }
    }

    private fun propertyRows(p: JSONObject, prefix: String, set: SetOf, out: MutableList<Row>, l: Labels) {
        val own = text(p, "name")
        val name = prefix + (own ?: "?")
        when (text(p, "kind")) {
            "single" -> {
                val v = measure(p.opt("value"))
                val m = (p.opt("value") as? JSONObject)?.let { text(it, "measure") }
                // a value inside a complex property has no name of its own in a set: it is only read
                // a value of the type's set goes to the element (the core writes the element's own set for it)
                val writable = true
                val edit = if (prefix.isEmpty() && own != null && set.name != null && inputOf(m) != null && writable) {
                    Edit.Prop(set.name, own, m, forEdit((p.opt("value") as? JSONObject)?.opt("value")) ?: "", set.fromType, quantity = false)
                } else {
                    null
                }
                if (set.name == STRENGTH && own == CHECKED) out.add(Row.Item(l.checked, if (v == "true") l.yes else l.no, edit)) else out.add(Row.Item(name, v ?: l.noValue, edit))
            }
            "enumerated", "list" -> out.add(Row.Item(name, measures(p.optJSONArray("values")).ifEmpty { l.noValue }))
            "bounded" -> {
                val lo = measure(p.opt("lower"))
                val hi = measure(p.opt("upper"))
                val sp = measure(p.opt("set_point"))
                val parts = ArrayList<String>()
                if (lo != null || hi != null) parts.add("${lo ?: "…"} … ${hi ?: "…"}")
                if (sp != null) parts.add("= $sp")
                out.add(Row.Item(name, parts.joinToString("  ").ifEmpty { l.noValue }))
            }
            "table" -> {
                val n = p.optJSONArray("defined")?.length() ?: 0
                out.add(Row.Item(name, "$n ${l.rowsSuffix}"))
            }
            "reference" -> out.add(Row.Item(name, "→ #" + (scalar(p.opt("reference")) ?: "?")))
            "complex" -> {
                val inner = p.optJSONArray("properties")
                if (inner == null || inner.length() == 0) {
                    out.add(Row.Item(name, l.noValue))
                } else {
                    for (i in 0 until inner.length()) {
                        inner.optJSONObject(i)?.let { propertyRows(it, "$name / ", set, out, l) }
                    }
                }
            }
            else -> out.add(Row.Item(name, "(" + (text(p, "type") ?: text(p, "kind") ?: "?") + ")"))
        }
    }

    private fun quantityRows(q: JSONObject, prefix: String, set: SetOf, out: MutableList<Row>, l: Labels) {
        val own = text(q, "name")
        val name = prefix + (own ?: "?")
        when (val kind = text(q, "kind")) {
            "complex" -> {
                val inner = q.optJSONArray("quantities")
                if (inner != null) for (i in 0 until inner.length()) inner.optJSONObject(i)?.let { quantityRows(it, "$name / ", set, out, l) }
            }
            "unsupported", "other" -> out.add(Row.Item(name, "(" + (text(q, "type") ?: "?") + ")"))
            else -> {
                val v = scalar(q.opt("value"))
                val m = quantityMeasure(kind)
                // a quantity the reader could not resolve is left as it is
                // a value of the type's set goes to the element (the core writes the element's own set for it)
                val writable = true
                val edit = if (prefix.isEmpty() && own != null && set.name != null && m != null && !q.has("unresolved") && writable) {
                    Edit.Prop(set.name, own, m, forEdit(q.opt("value")) ?: "", set.fromType, quantity = true)
                } else {
                    null
                }
                out.add(Row.Item(name, v ?: l.noValue, edit))
            }
        }
    }

    // ------------------------------------------------------------------ values

    /** `{"value": scalar, "measure": "IFCLABEL"}` -> text; null for a missing or null value. */
    private fun measure(o: Any?): String? {
        val m = o as? JSONObject ?: return null
        return scalar(m.opt("value"))
    }

    private fun measures(a: JSONArray?): String {
        if (a == null) return ""
        val parts = ArrayList<String>()
        for (i in 0 until a.length()) measure(a.opt(i))?.let { parts.add(it) }
        return parts.joinToString(", ")
    }

    /** A JSON scalar as display text; null for JSON null / missing; objects and arrays are not scalars. */
    fun scalar(v: Any?): String? = when {
        v == null || v === JSONObject.NULL -> null
        v is String -> v
        v is Boolean -> if (v) "true" else "false"
        v is Int || v is Long -> v.toString()
        v is Number -> number(v.toDouble())
        else -> null
    }

    /** A value for the box of an edit: numbers keep 12 significant digits (the panel shows 6), the rest as [scalar]. */
    fun forEdit(v: Any?): String? = when {
        v is Int || v is Long -> v.toString()
        v is Number && v.toDouble().isFinite() -> {
            val d = v.toDouble()
            if (d == 0.0) "0" else BigDecimal(d).round(MathContext(12)).stripTrailingZeros().toPlainString()
        }
        else -> scalar(v)
    }

    /** At most 6 significant digits, no exponent, no trailing zeros. */
    fun number(d: Double): String {
        if (d.isNaN() || d.isInfinite()) return d.toString()
        if (d == 0.0) return "0"
        return BigDecimal(d).round(MathContext(6)).stripTrailingZeros().toPlainString()
    }

    private fun text(o: JSONObject, key: String): String? = if (o.isNull(key)) null else o.optString(key).ifEmpty { null }

    private fun ref(o: JSONObject?): String? {
        if (o == null) return null
        val name = text(o, "name")
        val cls = text(o, "class")
        return when {
            name != null && cls != null -> "$name ($cls)"
            name != null -> name
            else -> cls
        }
    }
}
