// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject

/** A request of an outside program to show an element (`show`, ТЗ 2, С4.4). */
data class ShowRequest(
    /** `FOLDER/NAME` in the API directory. */
    val file: String,
    /** GlobalId (IFC) or handle (drawing) of the element to select. */
    val select: String?,
    val highlight: List<String>,
    val isolate: List<String>,
    /** What the model is to be coloured by (`color_by` with what belongs to it), see [Look.paint]. */
    val look: String? = null,
) {
    companion object {
        fun from(o: JSONObject): ShowRequest? {
            val file = o.optString("file", "").takeIf { it.isNotEmpty() && it != "null" } ?: return null
            val select = if (o.isNull("select")) null else o.optString("select", "").takeIf { it.isNotEmpty() }
            return ShowRequest(file, select, strings(o.optJSONArray("highlight")), strings(o.optJSONArray("isolate")), o.optJSONObject("look")?.toString())
        }

        private fun strings(a: JSONArray?): List<String> =
            if (a == null) emptyList() else List(a.length()) { a.optString(it, "") }.filter { it.isNotEmpty() && it != "null" }

        /** The requests of `data[key]` (`requests` of `show_take`, `pending` of `show_pending`). */
        fun list(data: JSONObject, key: String): List<ShowRequest> {
            val a = data.optJSONArray(key) ?: return emptyList()
            return (0 until a.length()).mapNotNull { i -> a.optJSONObject(i)?.let { from(it) } }
        }

        const val EXTRA_FILE = "com.sikkatu.sikkatucad.exchange.FILE"
        const val EXTRA_SELECT = "com.sikkatu.sikkatucad.exchange.SELECT"
        const val EXTRA_HIGHLIGHT = "com.sikkatu.sikkatucad.exchange.HIGHLIGHT"
        const val EXTRA_ISOLATE = "com.sikkatu.sikkatucad.exchange.ISOLATE"
        const val EXTRA_LOOK = "com.sikkatu.sikkatucad.exchange.LOOK"
    }
}

/**
 * What a `show` asks of the 3D view besides selecting one element (ТЗ 2, С4.4): [highlight] elements are drawn in colour
 * and the others pale, [isolate] elements are the only ones kept. Lists of GlobalIds; both empty is the whole model.
 */
data class ViewFilter(val highlight: List<String> = emptyList(), val isolate: List<String> = emptyList()) {
    val isEmpty: Boolean get() = highlight.isEmpty() && isolate.isEmpty()

    /** The `filter` and `highlight` fields of a `mesh_buffers` request ([request] itself is returned). */
    fun applyTo(request: JSONObject): JSONObject {
        if (isolate.isNotEmpty()) {
            val ids = JSONArray()
            isolate.forEach { ids.put(it) }
            request.put("filter", JSONObject().put("isolate_guids", ids))
        }
        if (highlight.isNotEmpty()) {
            val ids = JSONArray()
            highlight.forEach { ids.put(it) }
            request.put("highlight", JSONObject().put("guids", ids))
        }
        return request
    }

    companion object {
        val NONE = ViewFilter()

        fun of(request: ShowRequest) = ViewFilter(request.highlight, request.isolate)
    }
}
