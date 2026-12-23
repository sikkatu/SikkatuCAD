// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.hypot
import kotlin.math.round

/**
 * С25: the house sketch for Sikkatu, the part of it that is plain arithmetic and JSON (tested on the JVM). A sketch is a
 * DXF drawing on the layers `SKT_*` (the core writes them: `new_dxf {template: house_sketch}`, `edit` `sketch_add`,
 * `sketch`); here are the tools as the screen offers them, the request each one sends, and what the screen shows of the
 * answer of `sketch` (the numbers of the rooms and of the plot, the findings).
 */
object HouseSketch {
    /** The layers of rooms and of the plot: a drawing that has one of them is a sketch. */
    private val SKETCH_LAYERS = setOf("SKT_PLOT", "SKT_ROOM")

    /** The layers that carry the storey as a suffix (`SKT_ROOM-2`). */
    private val STOREY_LAYERS = listOf("SKT_ROOM", "SKT_LABEL", "SKT_DOOR", "SKT_WINDOW", "SKT_STAIR")

    /** The name of the sketch in a project folder of the API directory, where Sikkatu takes it from. */
    const val FILE_NAME = "sketch.dxf"

    /** The storeys the screen offers. */
    const val STOREYS = 3

    /** The grid the points of the sketch tools go on, mm. */
    const val GRID_MM = 100.0

    /** The width of a new door and of a new window, mm (the person types another one). */
    const val DOOR_MM = 900.0
    const val WINDOW_MM = 1200.0

    /**
     * 1.3.5: the sheet an empty sketch opens on, mm: 40 × 28 m, so a plot drawn across the screen has the size of a plot.
     * The sheet of an empty drawing (1000 × 700 of its units) is 1 × 0.7 m in a sketch, and a plot drawn on it is too small
     * for the check (`sketch-units-suspect`: a plot is 3 m at least).
     */
    val SHEET = RectBounds(0.0, 0.0, 40_000.0, 28_000.0)

    /**
     * The sheet an empty drawing opens on: [SHEET] for a sketch; for another one 1000 × 700 of its units, or 40 × 28 when
     * these are large (metres, feet), so that a house has the size of a house on it.
     */
    fun emptySheet(layers: Collection<String>, units: String? = null): RectBounds = when {
        isSketch(layers) -> SHEET
        (ScaleBar.mmPerUnit(units) ?: 1.0) >= 100.0 -> RectBounds(0.0, 0.0, 40.0, 28.0)
        else -> RectBounds(0.0, 0.0, 1000.0, 700.0)
    }

    /** The kinds of rooms, in the order of the list the person picks from (`kind:` of the label, as the core knows them). */
    val KINDS = listOf(
        "living", "kitchen", "dining", "bedroom", "bathroom", "toilet", "hall", "corridor", "stair", "office",
        "storage", "utility", "terrace", "carport",
    )

    /** The kind of a name the person typed instead of picking one. */
    const val OTHER = "other"

    /** A tool of the sketch: the shape the finger draws ([drawKind] of [DrawTool]) and the item the core makes of it. */
    enum class Tool(val item: String, val drawKind: String) {
        PLOT("plot", "RECT"),
        PLOT_POLY("plot", "LWPOLYLINE"),
        ROOM("room", "RECT"),
        ROOM_POLY("room", "LWPOLYLINE"),
        DOOR("door", "POINT"),
        WINDOW("window", "POINT"),
        STAIR("stair", "RECT"),
        ENTRY("entry", "POINT"),
        NORTH("north", "LINE"),
    }

    fun isSketch(layers: Collection<String>): Boolean = layers.any { it.uppercase() in SKETCH_LAYERS }

    /** The lines of [layer] have a size that says something: the arrow to the north and the mark of the entrance have none. */
    fun isMeasured(layer: String?): Boolean = layer?.trim()?.uppercase().let { it == null || !it.startsWith("SKT_") || it == "SKT_PLOT" || storeyOf(it) != null }

    /** The storey a layer of the sketch belongs to (1 without a suffix); null for a layer of the site or another one. */
    fun storeyOf(layer: String?): Int? {
        val up = layer?.trim()?.uppercase() ?: return null
        for (base in STOREY_LAYERS) {
            if (up == base) return 1
            if (up.startsWith("$base-")) return up.substring(base.length + 1).toIntOrNull()?.takeIf { it in 1..9 }
        }
        return null
    }

    /** A point on the grid of the sketch. */
    fun onGrid(p: Point2, grid: Double = GRID_MM): Point2 =
        if (grid > 0.0) Point2(round(p.x / grid) * grid, round(p.y / grid) * grid) else p

    /** The outline a shape of [drawKind] makes of its points: a rectangle by two corners, a polygon by its points. */
    fun outline(drawKind: String, pts: List<Point2>): List<Point2>? = when (drawKind) {
        "RECT" -> if (pts.size >= 2) {
            val (a, b) = pts[0] to pts[1]
            listOf(a, Point2(b.x, a.y), b, Point2(a.x, b.y)).takeIf { a.x != b.x && a.y != b.y }
        } else null
        "LWPOLYLINE" -> pts.takeIf { it.size >= 3 }
        else -> null
    }

    private fun JSONArray.points(pts: List<Point2>): JSONArray = apply { pts.forEach { put(JSONArray().put(it.x).put(it.y)) } }

    private fun xy(p: Point2) = JSONArray().put(p.x).put(p.y)

    /**
     * The params of `sketch_add` for a shape the person drew with [tool] on [storey]; null while the shape is not one.
     * A room gets [kind] and [name]; a door or a window [width]; [reach] is how far from a side the finger may be.
     */
    fun params(tool: Tool, storey: Int, pts: List<Point2>, kind: String? = null, name: String? = null, width: Double? = null, reach: Double? = null): JSONObject? {
        val p = JSONObject().put("item", tool.item)
        if (tool.item in listOf("room", "door", "window", "stair")) p.put("storey", storey.coerceIn(1, STOREYS))
        when (tool.item) {
            "plot", "room", "stair" -> {
                val o = outline(tool.drawKind, pts) ?: return null
                p.put("pts", JSONArray().points(o))
                if (tool.item == "room") {
                    p.put("kind", kind ?: OTHER)
                    name?.trim()?.takeIf { it.isNotEmpty() }?.let { p.put("name", it) }
                }
            }
            "door", "window" -> {
                val at = pts.firstOrNull() ?: return null
                p.put("at", xy(at))
                p.put("width", width?.takeIf { it > 0.0 } ?: if (tool.item == "door") DOOR_MM else WINDOW_MM)
                reach?.takeIf { it > 0.0 }?.let { p.put("reach", it) }
            }
            "entry" -> p.put("at", xy(pts.firstOrNull() ?: return null))
            "north" -> {
                if (pts.size < 2 || pts[0] == pts[1]) return null
                p.put("from", xy(pts[0])).put("to", xy(pts[1]))
            }
        }
        return p
    }

    /** A finding of `sketch`: its code, its objects and its storey. */
    data class Issue(val code: String, val error: Boolean, val handles: List<String>, val storey: Int?, val data: JSONObject?)

    /** PR 3.13 of Sikkatu: how many of the objects not read the words of `sketch-entity-unused` name (the rest: a number). */
    const val UNUSED_SHOWN = 5

    /** An object of the layers SKT the reading does not take: its DXF type, its layer, its handle. */
    data class Unused(val type: String, val layer: String, val handle: String)

    /** The objects the words of `sketch-entity-unused` name (`data.items`, in the order of the file), and how many more. */
    fun unused(data: JSONObject?): Pair<List<Unused>, Int> {
        val items = data?.optJSONArray("items") ?: return Pair(emptyList(), 0)
        val all = (0 until items.length()).mapNotNull { items.optJSONObject(it) }
            .map { Unused(it.optString("type"), it.optString("layer"), it.optString("h")) }
        return Pair(all.take(UNUSED_SHOWN), maxOf(0, all.size - UNUSED_SHOWN))
    }

    /** `sketch-origin-moved`: the corner Sikkatu reads the sketch from (`data.origin_mm`), whole metres; null without it. */
    fun originMetres(data: JSONObject?): Pair<Long, Long>? {
        val o = data?.optJSONArray("origin_mm") ?: return null
        if (o.length() < 2) return null
        return Pair(o.optLong(0) / 1000L, o.optLong(1) / 1000L)
    }

    /** `sketch-units-suspect`: the `$INSUNITS` code the sizes fit (`data.suggest_insunits`), or null. */
    fun suggestedUnits(data: JSONObject?): Int? =
        data?.optInt("suggest_insunits", -1)?.takeIf { it in setOf(1, 2, 4, 5, 6) }

    /** 1.3.5 (Б4): where "Send to Sikkatu" can put the sketch. */
    sealed class SendTarget {
        /** A project folder of the API: its name in the API directory and how the list shows it. */
        data class Folder(val dir: String, val label: String) : SendTarget()

        /** Any app (the terminal of Operit, a message to a person): the share sheet of Android. */
        object Share : SendTarget()
    }

    /** The places offered: the project folders, then "Share…" always last. */
    fun sendTargets(folders: List<Pair<String, String>>): List<SendTarget> =
        folders.map { SendTarget.Folder(it.first, it.second) } + SendTarget.Share

    /** The findings that stop a send unless the person says to send anyway: those Sikkatu refuses (`error`). */
    fun blocking(issues: List<Issue>): List<Issue> = issues.filter { it.error }

    /**
     * A room as the core reads it: [name] is its label ([kind] what Sikkatu takes it for), [parts] the objects that go
     * with it (the label, its doors and windows, its stair).
     */
    data class Room(val handle: String, val storey: Int, val name: String, val kind: String, val areaM2: Double, val at: Point2, val pts: List<Point2>, val label: String?, val parts: Set<String>) {
        val box: RectBounds get() = RectBounds(pts.minOf { it.x }, pts.minOf { it.y }, pts.maxOf { it.x }, pts.maxOf { it.y })

        fun holds(p: Point2): Boolean = SketchNumbers.contains(pts, p)
    }

    data class Plot(val areaM2: Double, val share: Double, val pts: List<Point2>)

    /** What `sketch` answered. */
    data class Info(val ok: Boolean, val issues: List<Issue>, val rooms: List<Room>, val plot: Plot?)

    /** The smallest room of [storey] that [p] is in: one drawn inside another is the one that was meant. */
    fun roomAt(rooms: List<Room>, storey: Int, p: Point2): Room? = rooms.filter { it.storey == storey && it.holds(p) }.minByOrNull { it.areaM2 }

    /** The layers of the sketch that belong to other storeys than [storey]: they are seen under it, and not touched. */
    fun otherStoreys(layers: Collection<String>, storey: Int): List<String> = layers.filter { l -> storeyOf(l)?.let { it != storey } ?: false }

    /** [GRID_MM] in the units of a drawing: a sketch of another program may be in metres. */
    fun gridOf(units: String?): Double = GRID_MM / (ScaleBar.mmPerUnit(units) ?: 1.0)

    /** The point to turn a room about by a quarter: its middle, moved so little that corners on the [grid] come on it again. */
    fun turnCentre(box: RectBounds, grid: Double = GRID_MM): Point2 {
        val sum = round(((box.minX + box.maxX) / 2 + (box.minY + box.maxY) / 2) / grid) * grid
        val difference = round(((box.minY + box.maxY) / 2 - (box.minX + box.maxX) / 2) / grid) * grid
        return Point2((sum - difference) / 2, (sum + difference) / 2)
    }

    /** How the numbers are written: the area of a room, the length of a side, the plot with the share the house takes. */
    interface Lang {
        fun area(m2: Double): String
        fun side(m: Double): String
        fun plot(m2: Double, share: Double): String
    }

    private fun pointOf(a: JSONArray?): Point2? =
        if (a != null && a.length() >= 2) Point2(a.optDouble(0), a.optDouble(1)).takeIf { it.x.isFinite() && it.y.isFinite() } else null

    private fun pointsOf(a: JSONArray?): List<Point2> = if (a == null) emptyList() else (0 until a.length()).mapNotNull { pointOf(a.optJSONArray(it)) }

    /** The answer of `sketch`: the findings, the rooms and the plot. */
    fun read(reply: JSONObject): Info {
        val issues = ArrayList<Issue>()
        val list = reply.optJSONArray("issues") ?: JSONArray()
        for (i in 0 until list.length()) {
            val o = list.optJSONObject(i) ?: continue
            val hs = o.optJSONArray("handles") ?: JSONArray()
            issues += Issue(
                code = o.optString("code"),
                error = o.optString("level") == "error",
                handles = List(hs.length()) { hs.optString(it) }.filter { it.isNotBlank() },
                storey = if (o.has("storey")) o.optInt("storey") else null,
                data = o.optJSONObject("data"),
            )
        }
        val all = reply.optJSONArray("rooms") ?: JSONArray()
        val rooms = (0 until all.length()).mapNotNull { all.optJSONObject(it) }.mapNotNull { r ->
            val pts = pointsOf(r.optJSONArray("pts"))
            val at = pointOf(r.optJSONArray("at"))
            if (at == null || pts.size < 3) return@mapNotNull null
            val label = r.optJSONObject("label")
            val parts = r.optJSONArray("parts") ?: JSONArray()
            Room(
                r.optString("h"), r.optInt("storey", 1), label?.optString("text").orEmpty(), label?.optString("kind").orEmpty(), r.optDouble("area_m2"),
                at, pts, label?.optString("h"), (0 until parts.length()).map { parts.optString(it) }.toSet(),
            )
        }
        val plot = reply.optJSONObject("plot")?.let { Plot(it.optDouble("area_m2"), it.optDouble("built_share"), pointsOf(it.optJSONArray("pts"))) }
        return Info(reply.optBoolean("ok", issues.none { it.error }), issues, rooms, plot)
    }

    /**
     * The numbers to write over [storey] of the sketch [doc] ([SketchNumbers]). [picked]: the handle of the room that is
     * picked, whose every side is written.
     */
    fun numbers(info: Info, storey: Int, doc: DxfDocument, lang: Lang, picked: String? = null): SketchNumbers {
        val metre = (ScaleBar.mmPerUnit(doc.units) ?: 1.0) / 1000.0
        val labels = info.rooms.mapNotNull { it.label }.toSet()
        val texts = doc.entities.filterIsInstance<DxfText>().filter { it.handle?.substringBefore('/') in labels }.groupBy { it.handle!!.substringBefore('/') }
        val rooms = info.rooms.filter { it.storey == storey }.map { r ->
            val sides = r.pts.indices.map { i -> r.pts[(i + 1) % r.pts.size].let { b -> lang.side(hypot(b.x - r.pts[i].x, b.y - r.pts[i].y) * metre) } }
            SketchNumbers.Room(r.handle, r.name, lang.area(r.areaM2), r.pts, r.at, texts[r.label]?.let { labelOf(it) }, sides)
        }
        val plot = info.plot?.takeIf { it.pts.size >= 3 }?.let { SketchNumbers.Plot(lang.plot(it.areaM2, it.share), it.pts) }
        return SketchNumbers(rooms, plot, picked)
    }

    /** What the rows of a label take on the sheet. */
    private fun labelOf(rows: List<DxfText>): SketchNumbers.Label = SketchNumbers.Label(
        rows.first().handle!!.substringBefore('/'),
        rows.map { t -> RectBounds(t.position.x, t.position.y, t.position.x + DrawingText.frameWidth(t.text, t.height, t.width), t.position.y + t.height) }.reduce { a, b -> a.with(b) },
        loose = rows.singleOrNull()?.let { it.width == null } ?: false,
    )
}
