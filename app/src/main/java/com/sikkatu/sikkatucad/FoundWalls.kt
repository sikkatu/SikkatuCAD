// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.hypot
import org.json.JSONArray
import org.json.JSONObject

/** What `find_walls` proposes for a plan that somebody else drew: walls, the openings in them, and rooms. */
class FoundWalls(
    /** The layers that the walls were looked for in. */
    val layers: List<String>,
    /** More layers that could have walls, the likeliest first. */
    val otherLayers: List<String>,
    val mmPerUnit: Double,
    val walls: List<Pair<Point2, Point2>>,
    val openings: List<Opening>,
    val rooms: List<Room>,
) {
    /** A door or a window in a wall from [a] to [b]; [sure]: something is drawn there that says so, else it is only a gap. */
    class Opening(val id: String, val door: Boolean, val a: Point2, val b: Point2, val at: Point2, val widthMm: Double, val sure: Boolean)

    /** [outline] goes along the middle lines of the walls, [area] is that between their faces (m²). */
    class Room(val id: String, val outline: List<Point2>, val area: Double, val labelAt: Point2, val name: String, val kind: String)

    /** The proposal under a finger: an opening if there is one within [reach], else the room. */
    fun at(p: Point2, reach: Double): String? {
        val near = openings.map { it to distance(p, it.a, it.b) }.filter { it.second <= reach }.minByOrNull { it.second }
        return near?.first?.id ?: rooms.filter { inside(p, it.outline) }.minByOrNull { it.area }?.id
    }

    /**
     * The edits (`sketch_add`) that put what is not [left] out into a house sketch in millimetres. Rooms without a name
     * on the plan are called [nameless].
     */
    fun edits(left: Set<String>, nameless: (Int) -> String): JSONArray {
        val out = JSONArray()
        fun mm(p: Point2) = JSONArray().put(p.x * mmPerUnit).put(p.y * mmPerUnit)
        fun add(what: JSONObject) = out.put(JSONObject().put("action", "sketch_add").put("params", what))
        var count = 0
        for (r in rooms.filter { it.id !in left }) {
            val name = r.name.ifBlank { nameless(++count) }
            add(JSONObject().put("item", "room").put("pts", JSONArray().apply { r.outline.forEach { put(mm(it)) } }).put("name", name).put("kind", r.kind))
        }
        for (o in openings.filter { it.id !in left }) add(JSONObject().put("item", if (o.door) "door" else "window").put("at", mm(o.at)).put("width", o.widthMm))
        return out
    }

    companion object {
        fun of(j: JSONObject): FoundWalls {
            fun list(key: String): List<JSONObject> = j.optJSONArray(key).let { a -> List(a?.length() ?: 0) { a!!.getJSONObject(it) } }
            fun openings(key: String, door: Boolean) = list(key).map {
                Opening(it.getString("id"), door, point(it.getJSONArray("a")), point(it.getJSONArray("b")), point(it.getJSONArray("at")), it.getDouble("width_mm"), it.optBoolean("sure"))
            }
            return FoundWalls(
                layers = j.optJSONArray("layers").let { a -> List(a?.length() ?: 0) { a!!.getString(it) } },
                otherLayers = list("other_layers").map { it.getString("name") },
                mmPerUnit = j.optDouble("mm_per_unit", 1.0),
                walls = list("walls").map { point(it.getJSONArray("a")) to point(it.getJSONArray("b")) },
                openings = openings("doors", true) + openings("windows", false),
                rooms = list("rooms").map { r ->
                    val pts = r.getJSONArray("pts")
                    Room(r.getString("id"), List(pts.length()) { point(pts.getJSONArray(it)) }, r.getDouble("area_m2"), point(r.getJSONArray("label_at")), word(r, "name").orEmpty(), word(r, "kind") ?: "other")
                },
            )
        }

        private fun word(r: JSONObject, key: String): String? = if (r.isNull(key)) null else r.optString(key)

        private fun point(a: JSONArray) = Point2(a.getDouble(0), a.getDouble(1))

        private fun distance(p: Point2, a: Point2, b: Point2): Double {
            val (dx, dy) = b.x - a.x to b.y - a.y
            val long = dx * dx + dy * dy
            val t = if (long == 0.0) 0.0 else (((p.x - a.x) * dx + (p.y - a.y) * dy) / long).coerceIn(0.0, 1.0)
            return hypot(p.x - a.x - t * dx, p.y - a.y - t * dy)
        }

        private fun inside(p: Point2, ring: List<Point2>): Boolean {
            var odd = false
            for (i in ring.indices) {
                val (a, b) = ring[i] to ring[(i + 1) % ring.size]
                if ((a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)) odd = !odd
            }
            return odd
        }
    }
}
