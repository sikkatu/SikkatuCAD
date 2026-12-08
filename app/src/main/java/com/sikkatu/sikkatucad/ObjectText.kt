// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONObject
import java.util.Locale

/** The values of an object (`get` of the core) as the words of a CAD program, not as JSON. */
object ObjectText {

    /** `{"aci":252}` -> `ACI 252`; 256 is ByLayer, 0 ByBlock, 257 none; `{"rgb":[255,0,0]}` -> `RGB 255, 0, 0`. */
    fun color(value: Any?): String {
        val o = value as? JSONObject ?: return "-"
        val rgb = o.optJSONArray("rgb")
        if (rgb != null && rgb.length() >= 3) return "RGB ${rgb.optInt(0)}, ${rgb.optInt(1)}, ${rgb.optInt(2)}"
        if (!o.has("aci")) return "-"
        return when (val aci = o.optInt("aci", 256)) {
            256 -> "ByLayer"
            0 -> "ByBlock"
            257 -> "None"
            else -> "ACI $aci"
        }
    }

    /** DXF lineweight in 1/100 mm: 13 -> `0.13 mm`; -1 ByLayer, -2 ByBlock, -3 default. */
    fun lineweight(value: Int): String = when (value) {
        -1 -> "ByLayer"
        -2 -> "ByBlock"
        -3 -> "Default"
        else -> String.format(Locale.US, "%.2f mm", value / 100.0)
    }

    /** The GlobalId of an IFC object, or null when the object has none (JSON `null` is not the text "null"). */
    fun guid(info: JSONObject): String? {
        if (info.isNull("g")) return null
        return info.optString("g").takeIf { it.isNotBlank() }
    }

    /** The short sign of the unit that the core names in full (`$INSUNITS`); null when the drawing declares none. */
    fun unitSign(name: String?): String? = when (name) {
        "Inches" -> "in"
        "Feet" -> "ft"
        "Miles" -> "mi"
        "Millimeters" -> "mm"
        "Centimeters" -> "cm"
        "Meters" -> "m"
        "Kilometers" -> "km"
        "Yards" -> "yd"
        "Decimeters" -> "dm"
        "Micrometers" -> "µm"
        "Nanometers" -> "nm"
        else -> null
    }

    private fun trimmed(v: Double): String {
        val s = String.format(Locale.US, "%.3f", v).trimEnd('0').trimEnd('.')
        return if (s == "-0" || s.isEmpty()) "0" else s
    }

    /** One number of `measure` with its unit: lengths in the unit, areas in the unit squared (`12.5 mm²`). */
    fun measureValue(v: Double, units: String?, area: Boolean): String {
        val sign = unitSign(units) ?: return trimmed(v)
        return trimmed(v) + " " + sign + if (area) "²" else ""
    }

    /**
     * The numbers of `measure` as (key, text) rows, in the order a person reads them; the keys are `length`, `perimeter`,
     * `area`, `area_if_closed` and `sector_area` (the caller puts the words to them). Empty when there is nothing.
     */
    fun measureRows(reply: JSONObject): List<Pair<String, String>> {
        val units = if (reply.isNull("units")) null else reply.optString("units")
        val rows = ArrayList<Pair<String, String>>()
        for (key in listOf("length", "perimeter", "area", "area_if_closed", "sector_area")) {
            if (!reply.has(key) || reply.isNull(key)) continue
            val v = reply.optDouble(key, Double.NaN)
            if (v.isNaN()) continue
            rows += key to measureValue(v, units, area = key.contains("area"))
        }
        return rows
    }
}
