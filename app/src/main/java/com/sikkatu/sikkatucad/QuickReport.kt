// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONObject
import java.util.Locale

/**
 * C14.6: the reply of `quick_report` as lines for the screen ("Сведения"). Plain Kotlin apart from the string ids, so a
 * JVM test runs it with any [say] that turns an id and its arguments into text.
 */
object QuickReport {
    private fun n(x: Double, digits: Int): String = String.format(Locale.ROOT, "%.${digits}f", x)

    fun lines(q: JSONObject, say: (Int, Array<Any>) -> String): List<String> {
        val out = ArrayList<String>()
        fun put(label: Int, key: String, unit: String, digits: Int = 2) {
            if (!q.has(key) || q.isNull(key)) return
            val v = q.optDouble(key, Double.NaN)
            if (v.isNaN()) return
            out += "${say(label, emptyArray())}: ${n(v, digits)} $unit".trimEnd()
        }
        when (q.optString("kind")) {
            "wall" -> {
                put(R.string.q_length, "length", "m", 3)
                put(R.string.q_thickness, "thickness", "m", 3)
                put(R.string.q_height, "height", "m", 3)
                put(R.string.q_area_gross, "area_gross", "m²")
                put(R.string.q_area_net, "area_net", "m²")
                put(R.string.q_volume, "volume", "m³", 3)
                if (q.has("openings")) out += "${say(R.string.q_openings, emptyArray())}: ${q.optInt("openings")}"
                q.optJSONArray("layers")?.let { a ->
                    out += "${say(R.string.q_layers, emptyArray())}:"
                    for (i in 0 until a.length()) {
                        val l = a.getJSONObject(i)
                        out += "  ${l.optString("material")} — ${n(l.optDouble("thickness") * 1000.0, 0)} mm"
                    }
                }
            }
            "space" -> {
                put(R.string.q_area, "area", "m²")
                put(R.string.q_perimeter, "perimeter", "m")
                put(R.string.q_height, "height", "m")
                put(R.string.q_volume, "volume", "m³")
                q.optJSONArray("walls")?.let { out += "${say(R.string.q_walls, emptyArray())}: ${it.length()}" }
            }
            "slab" -> {
                put(R.string.q_area, "area", "m²")
                put(R.string.q_perimeter, "perimeter", "m")
                put(R.string.q_thickness, "thickness", "m", 3)
                put(R.string.q_volume, "volume", "m³", 3)
            }
            "run" -> {
                put(R.string.q_length, "length", "m", 3)
                if (q.has("diameter")) out += "${say(R.string.q_diameter, emptyArray())}: ${n(q.optDouble("diameter") * 1000.0, 0)} mm"
                q.optJSONArray("systems")?.takeIf { it.length() > 0 }?.let { a ->
                    out += "${say(R.string.q_systems, emptyArray())}: " + List(a.length()) { a.optString(it) }.joinToString(", ")
                }
                q.optJSONObject("run")?.let { r ->
                    out += say(R.string.q_run, arrayOf(r.optInt("elements"), n(r.optDouble("length"), 2)))
                }
            }
            else -> put(R.string.q_volume, "volume", "m³", 3)
        }
        if (out.isEmpty()) out += q.optString("class")
        return out
    }
}
