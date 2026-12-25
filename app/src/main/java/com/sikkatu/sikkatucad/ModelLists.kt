// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import org.json.JSONArray
import org.json.JSONObject

/** What `mep_check` has found, by kind, the errors first; [tees]: the edits that join the ends which only touch a pipe. */
class MepFindings(val groups: List<Group>, val tees: JSONArray) {
    class Group(@StringRes val label: Int, val count: Int, val error: Boolean, val guids: List<String>)

    companion object {
        /** The words for each kind that the core knows. */
        val WORDS = linkedMapOf(
            "gap" to R.string.mep_k_gap, "port_kind_mismatch" to R.string.mep_k_port_kind_mismatch, "system_mismatch" to R.string.mep_k_system_mismatch,
            "runs_uphill" to R.string.mep_k_runs_uphill, "open_port" to R.string.mep_k_open_port, "on_pipe" to R.string.mep_k_on_pipe,
            "size_mismatch" to R.string.mep_k_size_mismatch, "slope_too_small" to R.string.mep_k_slope_too_small, "pair_too_near" to R.string.mep_k_pair_too_near,
            "crossing_too_near" to R.string.mep_k_crossing_too_near, "hot_below_cold" to R.string.mep_k_hot_below_cold, "bend_too_tight" to R.string.mep_k_bend_too_tight,
            "piece_too_short" to R.string.mep_k_piece_too_short, "branches_too_near" to R.string.mep_k_branches_too_near, "branch_tilted" to R.string.mep_k_branch_tilted,
            "fixture_incomplete" to R.string.mep_k_fixture_incomplete, "port_size_unknown" to R.string.mep_k_port_size_unknown, "no_system" to R.string.mep_k_no_system,
        )

        fun of(reply: JSONObject): MepFindings {
            val list = reply.optJSONArray("findings") ?: JSONArray()
            val byKind = LinkedHashMap<String, MutableList<JSONObject>>()
            val tees = JSONArray()
            for (i in 0 until list.length()) {
                val f = list.getJSONObject(i)
                val kind = if (f.has("on_pipe")) "on_pipe" else f.optString("kind")
                byKind.getOrPut(kind) { ArrayList() } += f
                f.optJSONObject("fix")?.let { tees.put(it) }
            }
            val groups = WORDS.mapNotNull { (kind, word) ->
                val found = byKind[kind] ?: return@mapNotNull null
                Group(word, found.size, found.any { it.optString("severity") == "error" }, found.flatMap { guidsOf(it) }.distinct())
            }
            return MepFindings(groups.sortedByDescending { it.error }, tees)
        }

        private fun guidsOf(f: JSONObject): List<String> {
            val many = f.optJSONArray("elements")
            return listOfNotNull(f.optString("element").ifEmpty { null }, f.optString("on_pipe").ifEmpty { null }) + List(many?.length() ?: 0) { many!!.optString(it) }.filter { it.isNotEmpty() }
        }
    }
}

/** The hours of sun of the windows of a model on a day (`sun`), the darkest first. */
class SunHours(val date: String, val sunrise: String, val sunset: String, val windows: List<Window>) {
    /** [spans]: from when to when the sun shines into it, "09:10–12:20". */
    class Window(val guid: String, val name: String, val hours: Double, val spans: List<String>)

    companion object {
        fun of(reply: JSONObject): SunHours {
            val list = reply.optJSONArray("windows") ?: JSONArray()
            val windows = List(list.length()) { i ->
                val w = list.getJSONObject(i)
                val spans = w.optJSONArray("spans") ?: JSONArray()
                Window(
                    w.optString("guid"), if (w.isNull("name")) "" else w.optString("name"), w.optDouble("hours", 0.0),
                    List(spans.length()) { k -> spans.getJSONArray(k).let { it.getString(0) + "–" + it.getString(1) } },
                )
            }
            return SunHours(reply.optString("date"), reply.optString("sunrise"), reply.optString("sunset"), windows.sortedBy { it.hours })
        }
    }
}

/** A way that `find_route` has found from one port to another. [kind] is the word that `add_run` takes for it. */
class RunWay(val kind: String, val path: List<DoubleArray>, val length: Double, val bends: Int, val through: List<String>) {
    @get:StringRes
    val word: Int get() = WORDS[kind] ?: R.string.way_short

    companion object {
        val WORDS = linkedMapOf("short" to R.string.way_short, "few_bends" to R.string.way_few_bends, "along_walls" to R.string.way_along_walls)

        fun listOf(reply: JSONObject): List<RunWay> {
            val list = reply.optJSONArray("routes") ?: return emptyList()
            return List(list.length()) { i ->
                val r = list.getJSONObject(i)
                val path = r.getJSONArray("path")
                val through = r.optJSONArray("through") ?: JSONArray()
                RunWay(
                    r.getString("kind"), List(path.length()) { k -> path.getJSONArray(k).let { p -> DoubleArray(3) { p.getDouble(it) } } }, r.optDouble("length"), r.optInt("bends"),
                    List(through.length()) { k -> through.getJSONObject(k).let { t -> if (t.isNull("name")) t.optString("class") else t.optString("name") } }.distinct(),
                )
            }
        }
    }
}
