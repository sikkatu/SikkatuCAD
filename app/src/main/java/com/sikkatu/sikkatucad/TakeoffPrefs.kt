// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import org.json.JSONObject

/**
 * The waste that a bill of quantities adds to what has to be bought, in percent by kind. The app begins with the numbers
 * that estimators commonly begin with; the person's own ones stay on the device and hold for every model.
 */
object TakeoffPrefs {
    private const val FILE = "view_options"
    private const val KEY = "takeoff_waste"

    /** Concrete and masonry 5 %, what is cut to a size (timber, sheets, roofing, tiles, ducts, cables) 10 %. Pieces are bought as they are counted. */
    private val COMMON: Map<String, Double> = mapOf(
        "wall" to 5.0, "slab" to 5.0, "roof" to 10.0, "covering" to 10.0, "column" to 5.0, "beam" to 5.0, "member" to 10.0, "plate" to 10.0,
        "pile" to 5.0, "footing" to 5.0, "stair" to 5.0, "rebar" to 5.0, "pipe" to 5.0, "duct" to 10.0, "cable" to 10.0, "run" to 5.0,
        "window" to 0.0, "door" to 0.0, "railing" to 0.0, "fixing" to 0.0, "fitting" to 0.0, "equipment" to 0.0, "furniture" to 0.0, "other" to 0.0,
    )

    fun waste(context: Context): Map<String, Double> {
        val own = runCatching { JSONObject(prefs(context).getString(KEY, null) ?: "{}") }.getOrDefault(JSONObject())
        return COMMON.mapValues { (kind, common) -> own.optDouble(kind, common).takeIf { it in 0.0..100.0 } ?: common }
    }

    /** Keeps the numbers of [changed]; null is the common number again, and a kind that is not in it keeps what it had. */
    fun setWaste(context: Context, changed: Map<String, Double?>) {
        prefs(context).edit().putString(KEY, JSONObject((waste(context) + changed).filterValues { it != null }).toString()).apply()
    }

    private fun prefs(context: Context) = context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE)
}
