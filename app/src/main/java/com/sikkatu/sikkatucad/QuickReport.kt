// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONObject

/**
 * C14.6: the reply of `quick_report` as lines for the screen ("Сведения"). Plain Kotlin apart from the string ids, so a
 * JVM test runs it with any [Say] that turns an id and its arguments into text.
 */
object QuickReport {
    private fun n(x: Double, digits: Int): String = AppLanguage.formatNumber(x, digits)

    fun lines(q: JSONObject, say: Say): List<String> {
        val out = ArrayList<String>()
        val m = say.word(R.string.scale_unit_m)
        val mm = say.word(R.string.scale_unit_mm)
        val m2 = say(R.string.unit_squared, arrayOf(m))
        val m3 = say(R.string.unit_cubed, arrayOf(m))
        fun put(label: Int, key: String, unit: String, digits: Int = 2) {
            if (!q.has(key) || q.isNull(key)) return
            val v = q.optDouble(key, Double.NaN)
            if (v.isNaN()) return
            out += "${say(label, emptyArray())}: ${n(v, digits)} $unit"
        }
        when (q.optString("kind")) {
            "wall" -> {
                put(R.string.q_length, "length", m, 3)
                put(R.string.q_thickness, "thickness", m, 3)
                put(R.string.q_height, "height", m, 3)
                put(R.string.q_area_gross, "area_gross", m2)
                put(R.string.q_area_net, "area_net", m2)
                put(R.string.q_volume, "volume", m3, 3)
                if (q.has("openings")) out += "${say(R.string.q_openings, emptyArray())}: ${q.optInt("openings")}"
                if (q.optBoolean("not_cut")) out += say.word(R.string.q_not_cut)
                q.optJSONArray("layers")?.let { a ->
                    out += "${say(R.string.q_layers, emptyArray())}:"
                    for (i in 0 until a.length()) {
                        val l = a.getJSONObject(i)
                        out += "  ${l.optString("material")} — ${n(l.optDouble("thickness") * 1000.0, 0)} $mm"
                    }
                }
                // insulation and facing that are elements of their own, from the wall outwards
                q.optJSONArray("in_front")?.let { a ->
                    out += "${say.word(R.string.q_in_front)}:"
                    for (i in 0 until a.length()) {
                        val l = a.getJSONObject(i)
                        val kind = when (l.optString("kind")) { "INSULATION" -> say.word(R.string.q_insulation); "CLADDING" -> say.word(R.string.q_facing); else -> null }
                        val what = listOfNotNull(kind, VersionChanges.text(l, "material")).ifEmpty { listOf(VersionChanges.classWord("IfcCovering", say)) }.joinToString(": ")
                        out += "  $what — ${n(l.optDouble("thickness") * 1000.0, 0)} $mm"
                    }
                }
            }
            "space" -> {
                put(R.string.q_area, "area", m2)
                put(R.string.q_perimeter, "perimeter", m)
                put(R.string.q_height, "height", m)
                put(R.string.q_volume, "volume", m3)
                q.optJSONArray("walls")?.let { out += "${say(R.string.q_walls, emptyArray())}: ${it.length()}" }
            }
            "slab" -> {
                put(R.string.q_area, "area", m2)
                put(R.string.q_area_plan, "area_plan", m2)
                put(R.string.q_perimeter, "perimeter", m)
                put(R.string.q_thickness, "thickness", m, 3)
                put(R.string.q_volume, "volume", m3, 3)
                if (q.optBoolean("not_cut")) out += say.word(R.string.q_not_cut)
            }
            "run" -> {
                put(R.string.q_length, "length", m, 3)
                if (q.has("diameter")) out += "${say(R.string.q_diameter, emptyArray())}: ${n(q.optDouble("diameter") * 1000.0, 0)} $mm"
                q.optJSONArray("systems")?.takeIf { it.length() > 0 }?.let { a ->
                    out += "${say(R.string.q_systems, emptyArray())}: " + List(a.length()) { a.optString(it) }.joinToString(", ")
                }
                q.optJSONObject("run")?.let { r ->
                    out += say(R.string.q_run, arrayOf(r.optInt("elements"), n(r.optDouble("length"), 2)))
                }
            }
            "rebar" -> {
                fun size(x: Double) = "${AppLanguage.formatNumber(x * 1000.0, 1, minDecimals = 0)} $mm"
                if (q.has("diameter")) out += "${say.word(R.string.q_bar_diameter)}: ${size(q.optDouble("diameter"))}"
                q.optJSONArray("bars")?.let { a ->
                    for (i in 0 until a.length()) {
                        val b = a.getJSONObject(i)
                        out += say(R.string.q_bars_of, arrayOf(b.optInt("count"), size(b.optDouble("diameter")), n(b.optDouble("length"), 3)))
                    }
                }
                if (!q.isNull("steel")) out += "${say.word(R.string.takeoff_steel_grade)}: ${q.optString("steel")}"
                val count = q.optInt("count")
                if (count > 1) out += "${say.word(R.string.takeoff_bars)}: $count"
                put(R.string.q_bar_length, "bar_length", m, 3)
                if (count > 1 || !q.has("bar_length")) put(R.string.q_length_all, "length", m, 3)
                put(R.string.q_mass, "mass", say.word(R.string.takeoff_unit_kg), 3)
                q.optJSONObject("host")?.let { h -> out += "${say.word(R.string.q_host)}: ${h.optString("name").ifBlank { h.optString("guid") }}" }
                if (q.optBoolean("differs")) out += say.word(R.string.q_differs)
            }
            else -> put(R.string.q_volume, "volume", m3, 3)
        }
        if (q.optString("strength") == "not_checked") out += say.word(R.string.cc_not_reckoned)
        if (out.isEmpty()) out += q.optString("class")
        return out
    }
}
