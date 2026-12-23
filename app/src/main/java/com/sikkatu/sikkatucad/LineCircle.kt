// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject

/**
 * A circle or an arc that the drawing holds as straight pieces, [handle] is the one that was touched. The core finds it
 * (`circle` or `arc` of a hit of `pick_at`); [all] is how many the drawing has. Lengths are in drawing units, [deviation]
 * is how far the farthest corner is from the curve.
 */
class LineCircle(val handle: String, val x: Double, val y: Double, val radius: Double, val arc: Sweep?, val pieces: Int, val deviation: Double, val all: Int) {

    /** An arc goes counter-clockwise from [from] to [to], degrees. */
    class Sweep(val from: Double, val to: Double) {
        val degrees: Double get() = (to - from).mod(360.0)
    }

    /** What to outline in place of the one line that was [touched]: the whole curve. */
    fun outline(touched: Picked): Picked =
        Picked(
            touched.handle, touched.kind, touched.layer, touched.guid, doubleArrayOf(x - radius, y - radius, x + radius, y + radius),
            listOf(arc?.let { PickShape.Arc(x, y, radius, it.from, it.to) } ?: PickShape.Circle(x, y, radius)),
        )

    /** The numbers of the curve as (string id of the label, text) rows, in the order a person reads them. */
    fun rows(units: String?, say: Say): List<Pair<Int, String>> {
        fun length(v: Double) = DrawingUnits.length(v, units, say)
        val center = R.string.ed_f_center to say(R.string.lc_center, arrayOf(DrawingUnits.number(x), DrawingUnits.number(y)))
        val own = if (arc == null) {
            listOf(R.string.lc_diameter to length(2 * radius), center, R.string.ed_m_perimeter to length(2 * Math.PI * radius), R.string.ed_m_area to DrawingUnits.area(Math.PI * radius * radius, units, say))
        } else {
            listOf(R.string.ed_f_radius to length(radius), center, R.string.lc_angle to say(R.string.meas_angle, arrayOf(DrawingUnits.number(arc.degrees, 2))), R.string.ed_m_length to length(Math.toRadians(arc.degrees) * radius))
        }
        return own + (R.string.lc_deviation to length(deviation))
    }

    companion object {
        /** From one entry of the `hits` of `pick_at`; null when the object is no piece of such a curve. */
        fun of(hit: JSONObject?): LineCircle? {
            if (hit == null) return null
            val c = hit.optJSONObject("circle") ?: hit.optJSONObject("arc") ?: return null
            val at = c.optJSONArray("center")?.takeIf { it.length() >= 2 } ?: return null
            val radius = c.optDouble("radius")
            val handle = hit.optString("h")
            if (!(radius > 0.0) || !radius.isFinite() || handle.isBlank()) return null
            val arc = if (c.has("a0") && c.has("a1")) Sweep(c.optDouble("a0"), c.optDouble("a1")) else null
            return LineCircle(handle, at.optDouble(0), at.optDouble(1), radius, arc, c.optInt("pieces"), c.optDouble("deviation", 0.0), hit.optInt("line_circles", 1))
        }
    }
}
