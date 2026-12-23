// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject

/**
 * A circle that the drawing holds as straight pieces, [handle] is the one that was touched. The core finds it (`circle`
 * of a hit of `pick_at`); [all] is how many the drawing has. Lengths are in drawing units, [deviation] is how far the
 * farthest corner is from the circle.
 */
class LineCircle(val handle: String, val x: Double, val y: Double, val radius: Double, val pieces: Int, val deviation: Double, val all: Int) {

    /** What to outline in place of the one line that was [touched]: the whole circle. */
    fun outline(touched: Picked): Picked =
        Picked(touched.handle, touched.kind, touched.layer, touched.guid, doubleArrayOf(x - radius, y - radius, x + radius, y + radius), listOf(PickShape.Circle(x, y, radius)))

    /** The numbers of the circle as (string id of the label, text) rows, in the order a person reads them. */
    fun rows(units: String?, say: Say): List<Pair<Int, String>> = listOf(
        R.string.lc_diameter to DrawingUnits.length(2 * radius, units, say),
        R.string.ed_f_center to say(R.string.lc_center, arrayOf(DrawingUnits.number(x), DrawingUnits.number(y))),
        R.string.ed_m_perimeter to DrawingUnits.length(2 * Math.PI * radius, units, say),
        R.string.ed_m_area to DrawingUnits.area(Math.PI * radius * radius, units, say),
        R.string.lc_deviation to DrawingUnits.length(deviation, units, say),
    )

    companion object {
        /** From one entry of the `hits` of `pick_at`; null when the object is no piece of such a circle. */
        fun of(hit: JSONObject?): LineCircle? {
            val c = hit?.optJSONObject("circle") ?: return null
            val at = c.optJSONArray("center")?.takeIf { it.length() >= 2 } ?: return null
            val radius = c.optDouble("radius")
            val handle = hit.optString("h")
            if (!(radius > 0.0) || !radius.isFinite() || handle.isBlank()) return null
            return LineCircle(handle, at.optDouble(0), at.optDouble(1), radius, c.optInt("pieces"), c.optDouble("deviation", 0.0), hit.optInt("line_circles", 1))
        }
    }
}
