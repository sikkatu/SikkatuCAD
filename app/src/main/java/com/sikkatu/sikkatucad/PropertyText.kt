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
        data class Section(val title: String) : Row()
        data class Item(val name: String, val value: String) : Row()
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
    )

    /** Attributes worth showing; the rest are references and bookkeeping. */
    private val SHOWN_ATTRIBUTES = setOf("Description", "ObjectType", "Tag", "PredefinedType", "LongName", "Category", "NominalValue")

    fun fromIfc(get: JSONObject, l: Labels): Panel {
        val cls = text(get, "class")
        val name = text(get, "name")
        val rows = ArrayList<Row>()
        rows.add(Row.Section(l.identity))
        if (cls != null) rows.add(Row.Item(l.cls, cls))
        if (name != null) rows.add(Row.Item(l.name, name))
        text(get, "guid")?.let { rows.add(Row.Item(l.guid, it)) }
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
                attrs.add(Row.Item(n, v))
            }
        }
        if (attrs.isNotEmpty()) {
            rows.add(Row.Section(l.attributes))
            rows.addAll(attrs)
        }

        sets(get.optJSONArray("property_sets"), rows) { p, prefix, out -> propertyRows(p, prefix, out, l) }
        sets(get.optJSONArray("quantity_sets"), rows) { q, prefix, out -> quantityRows(q, prefix, out, l) }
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

    private fun sets(arr: JSONArray?, rows: MutableList<Row>, each: (JSONObject, String, MutableList<Row>) -> Unit) {
        if (arr == null) return
        for (i in 0 until arr.length()) {
            val s = arr.optJSONObject(i) ?: continue
            val title = text(s, "name") ?: "?"
            val source = text(s, "source")
            rows.add(Row.Section(if (source != null && source != "occurrence") "$title · $source" else title))
            val items = ArrayList<Row>()
            val list = s.optJSONArray("properties") ?: s.optJSONArray("quantities")
            if (list != null) {
                for (k in 0 until list.length()) {
                    val e = list.optJSONObject(k) ?: continue
                    each(e, "", items)
                }
            }
            rows.addAll(items)
        }
    }

    private fun propertyRows(p: JSONObject, prefix: String, out: MutableList<Row>, l: Labels) {
        val name = prefix + (text(p, "name") ?: "?")
        when (text(p, "kind")) {
            "single" -> out.add(Row.Item(name, measure(p.opt("value")) ?: l.noValue))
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
                        inner.optJSONObject(i)?.let { propertyRows(it, "$name / ", out, l) }
                    }
                }
            }
            else -> out.add(Row.Item(name, "(" + (text(p, "type") ?: text(p, "kind") ?: "?") + ")"))
        }
    }

    private fun quantityRows(q: JSONObject, prefix: String, out: MutableList<Row>, l: Labels) {
        val name = prefix + (text(q, "name") ?: "?")
        when (text(q, "kind")) {
            "complex" -> {
                val inner = q.optJSONArray("quantities")
                if (inner != null) for (i in 0 until inner.length()) inner.optJSONObject(i)?.let { quantityRows(it, "$name / ", out, l) }
            }
            "unsupported", "other" -> out.add(Row.Item(name, "(" + (text(q, "type") ?: "?") + ")"))
            else -> out.add(Row.Item(name, scalar(q.opt("value")) ?: l.noValue))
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
