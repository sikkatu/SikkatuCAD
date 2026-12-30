// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/**
 * Where the words of the sheets of a set lead, and which sheets show an element of the model: the `map` of `sheets_pdf`, which
 * is kept beside the pages that it is of. Places are millimetres of the paper from its lower left corner.
 */
class SheetLinks(map: JSONObject) {

    class Link(val box: DoubleArray, /** The page that it leads to. */ val to: Int, /** What it means there. */ val there: DoubleArray?)

    /** [file]: the drawing that the page was printed from. */
    class Page(val file: String, val links: List<Link>)

    val pages: List<Page> = VersionChanges.objects(map.optJSONArray("sheets")).map { p ->
        Page(p.optString("file"), VersionChanges.objects(p.optJSONArray("links")).mapNotNull { l -> boxOf(l.optJSONArray("box"))?.let { Link(it, l.optInt("to"), boxOf(l.optJSONArray("there"))) } })
    }

    private val shows = map.optJSONObject("shows") ?: JSONObject()

    /** The pages that show an element. */
    fun on(guid: String): List<Int> = shows.optJSONArray(guid)?.let { a -> List(a.length()) { a.getInt(it) } }.orEmpty()

    /** The link at a place of a page, or the nearest one that a finger of [reach] millimetres touches. */
    fun at(page: Int, x: Double, y: Double, reach: Double): Link? {
        fun far(b: DoubleArray) = maxOf(b[0] - x, x - b[2], b[1] - y, y - b[3], 0.0)
        return pages.getOrNull(page)?.links?.filter { far(it.box) <= reach }?.minByOrNull { far(it.box) }
    }

    companion object {
        const val FILE = "links.json"

        fun boxOf(a: JSONArray?): DoubleArray? = a?.takeIf { it.length() == 4 }?.let { DoubleArray(4) { i -> it.optDouble(i) } }

        /** The links of the set in [folder]; null: none was printed there. */
        fun read(folder: File): SheetLinks? = File(folder, FILE).takeIf { it.isFile }?.let { f -> runCatching { SheetLinks(JSONObject(f.readText())) }.getOrNull() }
    }
}
