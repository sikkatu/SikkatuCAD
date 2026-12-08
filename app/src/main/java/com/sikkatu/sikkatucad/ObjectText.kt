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
}
