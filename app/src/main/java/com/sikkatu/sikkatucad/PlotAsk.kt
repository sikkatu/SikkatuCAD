// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject

/**
 * What goes on paper and how: the request of `plot` (which pages there would be) and of `save_as_pdf` (the file). Null in
 * [sheets] is the model, which lies on the paper at a [scale]; the sheets of the drawing have a size of their own.
 */
data class PlotAsk(
    val sheets: List<String>? = null,
    /** A name of the core ("A4", "Letter"); null: A4 for the model, their own size for the sheets. */
    val paper: String? = null,
    /** The paper lies on its long side; null: as it suits. */
    val wide: Boolean? = null,
    /** 50 is 1:50; null: the first of a ruler that shows everything. */
    val scale: Double? = null,
    /** What does not fit goes over more pages. */
    val tiles: Boolean = false,
    /** What of the drawing is in the middle of the paper; null: the middle of everything. */
    val center: Point2? = null,
    val colors: Colors = Colors.OWN,
    val notes: Notes = Notes.NONE,
    /** Millimetres to a unit, for a drawing that does not say it. */
    val unit: Double? = null,
    val hidden: List<String> = emptyList(),
) {
    enum class Colors(val key: String) { OWN("own"), BLACK("black"), GREY("grey") }

    /** The notes that come along: their numbers on the drawing, and the pages that tell of them. */
    enum class Notes(val key: String?) { NONE(null), OPEN("open"), ALL("all") }

    /** The pages that tell of the notes, without a drawing on paper before them. */
    val onlyNotes: Boolean get() = sheets?.isEmpty() == true && notes != Notes.NONE

    fun json(): JSONObject = JSONObject().apply {
        sheets?.let { put("sheets", JSONArray(it)) }
        paper?.let { put("paper", it) }
        wide?.let { put("landscape", it) }
        scale?.let { put("scale", it) }
        if (tiles) put("tiles", true)
        center?.let { put("center", JSONArray().put(it.x).put(it.y)) }
        put("colors", colors.key)
        notes.key?.let { put("notes", it) }
        unit?.let { put("unit", it) }
        if (hidden.isNotEmpty()) put("hidden_layers", JSONArray(hidden))
    }

    /** The paper and the colours are the same the next time. */
    fun keep(context: Context) = prefs(context).edit().putString(PAPER, paper).putString(COLORS, colors.key).apply()

    companion object {
        private const val PAPER = "paper"
        private const val COLORS = "colors"

        private fun prefs(context: Context) = context.applicationContext.getSharedPreferences("plot", Context.MODE_PRIVATE)

        /** A request with the paper and the colours of the last time. */
        fun kept(context: Context): PlotAsk = prefs(context).let { p ->
            PlotAsk(paper = p.getString(PAPER, null), colors = Colors.entries.firstOrNull { it.key == p.getString(COLORS, null) } ?: Colors.OWN)
        }

        fun of(json: JSONObject): PlotAsk {
            fun list(key: String) = json.optJSONArray(key)?.let { a -> List(a.length()) { a.optString(it) } }
            return PlotAsk(
                sheets = list("sheets"),
                paper = json.optString("paper").ifBlank { null },
                wide = if (json.has("landscape")) json.optBoolean("landscape") else null,
                scale = json.optDouble("scale").takeIf { it.isFinite() },
                tiles = json.optBoolean("tiles"),
                center = json.optJSONArray("center")?.let { Point2(it.optDouble(0), it.optDouble(1)) },
                colors = Colors.entries.firstOrNull { it.key == json.optString("colors") } ?: Colors.OWN,
                notes = Notes.entries.firstOrNull { it.key != null && it.key == json.optString("notes") } ?: Notes.NONE,
                unit = json.optDouble("unit").takeIf { it.isFinite() },
                hidden = list("hidden_layers").orEmpty(),
            )
        }
    }
}

/** What the core answers to `plot`: the pages over the drawing. [center]: what is in the middle of them all together. */
data class PlotPlan(val pages: List<Page>, val scale: Double, val center: Point2?, val wide: Boolean) {
    /** [area]: what of the drawing the page shows. [tile]: its name among those that are put together. */
    data class Page(val area: RectBounds, val tile: String?)

    /** The paper lies this much further. */
    fun moved(dx: Double, dy: Double): PlotPlan = copy(
        pages = pages.map { p -> p.copy(area = p.area.run { RectBounds(minX + dx, minY + dy, maxX + dx, maxY + dy) }) },
        center = center?.let { Point2(it.x + dx, it.y + dy) },
    )

    companion object {
        fun of(json: JSONObject): PlotPlan {
            val list = json.optJSONArray("pages") ?: JSONArray()
            val pages = List(list.length()) { list.getJSONObject(it) }
            val paper = pages.firstOrNull()?.optJSONArray("paper")
            return PlotPlan(
                pages.map { p -> p.getJSONArray("shows").let { s -> Page(RectBounds(s.getDouble(0), s.getDouble(1), s.getDouble(2), s.getDouble(3)), p.optString("tile").ifBlank { null }) } },
                json.optDouble("scale", 1.0),
                json.optJSONArray("center")?.let { Point2(it.optDouble(0), it.optDouble(1)) },
                paper != null && paper.optDouble(0) > paper.optDouble(1),
            )
        }
    }
}

/** What can be chosen (`plot` with `about`). */
class PlotAbout(json: JSONObject) {
    val papers: List<String> = names(json, "papers")

    /** The sheets that the drawing has itself. */
    val sheets: List<String> = names(json, "sheets")
    val unitUnknown: Boolean = json.optBoolean("unit_unknown")

    /** The drawing is a sheet with a frame: it goes on its own paper at its own scale, and there is nothing to choose. */
    val framed: Boolean = json.optJSONObject("framed") != null

    private fun names(json: JSONObject, key: String): List<String> =
        json.optJSONArray(key)?.let { a -> List(a.length()) { a.getJSONObject(it).optString("name") } }.orEmpty()
}
