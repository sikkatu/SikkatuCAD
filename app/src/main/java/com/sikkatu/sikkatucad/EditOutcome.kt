// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONObject

/**
 * What an edit of a slab, a column or a beam comes to, line by line: the reply of a `resize`, a `set_concrete` or an opening
 * in a slab that was tried and taken back. Plain Kotlin apart from the string ids, so a JVM test runs it.
 */
class EditOutcome(reply: JSONObject, kind: String, round: Boolean, private val say: Say) {
    class Line(val text: String, val heading: Boolean = false, val guids: List<String> = emptyList())

    /** The neighbours that the new faces run into or leave, or something that no longer adds up. */
    val hurts: Boolean
    val lines: List<Line>

    private fun s(id: Int, vararg a: Any): String = say(id, arrayOf(*a))
    private fun mm(x: Double) = AppLanguage.formatNumber(x * 1000.0, 1, minDecimals = 0)
    private fun whole(o: JSONObject, key: String) = AppLanguage.formatNumber(o.optDouble(key, 0.0), 0)

    init {
        val out = ArrayList<Line>()
        fun line(text: String, vararg guids: String) = out.add(Line(text, guids = guids.toList()))
        for (z in VersionChanges.objects(reply.optJSONArray("sizes"))) {
            line(s(R.string.cc_change, say.word(sizeWord(z.optString("name"), kind, round)), mm(z.optDouble("before")), mm(z.optDouble("after"))))
        }
        reply.optJSONObject("concrete")?.let { c ->
            fun of(key: String) = listOfNotNull(VersionChanges.text(c.optJSONObject("name") ?: JSONObject(), key), VersionChanges.text(c.optJSONObject("class") ?: JSONObject(), key)).distinct().joinToString(", ").ifEmpty { "–" }
            line(s(R.string.cc_material, of("before"), of("after")))
        }
        if (reply.optInt("count") > 1) line(s(R.string.cc_count, whole(reply, "count")))
        reply.optJSONObject("concrete_m3")?.let { line(s(R.string.cc_volume, AppLanguage.formatNumber(it.optDouble("before"), 3), AppLanguage.formatNumber(it.optDouble("after"), 3))) }
        reply.optJSONObject("bars")?.let { b ->
            if (b.optInt("moved") + b.optInt("remade") > 0) {
                val kg = b.optJSONObject("kg") ?: JSONObject()
                line(s(R.string.cc_bars, whole(b, "moved"), whole(b, "remade"), AppLanguage.formatNumber(kg.optDouble("before"), 1), AppLanguage.formatNumber(kg.optDouble("after"), 1)))
            }
            if (b.optInt("left") > 0) line(s(R.string.cc_bars_left, whole(b, "left")))
        }
        // the bars that the program laid lie by their rule again
        reply.optJSONObject("rebar")?.let { b ->
            val kg = b.optJSONObject("kg") ?: JSONObject()
            line(s(R.string.lay_followed, whole(b, "laid"), AppLanguage.formatNumber(kg.optDouble("before", 0.0), 1), AppLanguage.formatNumber(kg.optDouble("after", 0.0), 1)))
            if (b.optInt("stuck") > 0) line(s(R.string.lay_stuck, whole(b, "stuck")))
        }
        reply.optJSONObject("openings")?.let { o ->
            if (o.optInt("fitted") > 0) line(s(R.string.cc_openings, whole(o, "fitted")))
            if (o.optInt("left") > 0) line(s(R.string.cc_openings_left, whole(o, "left")))
        }

        var wrong = false
        val inside = reply.optDouble("inside", 1.0)
        if (inside < 0.999) line(s(R.string.cc_over_edge, AppLanguage.formatNumber((1.0 - inside) * 100.0, 0)))
        if (reply.optInt("over_openings") > 0) line(s(R.string.cc_over_opening, whole(reply, "over_openings")))
        reply.optJSONObject("bars_through")?.takeIf { it.optInt("count") > 0 }?.let {
            line(s(R.string.cc_bars_through, whole(it, "count")))
            wrong = true
        }
        for (x in VersionChanges.objects(reply.optJSONArray("supports"))) {
            val word = when (x.optString("where")) { "above" -> R.string.cc_above; "below" -> R.string.cc_below; else -> R.string.cc_through }
            line(s(word, name(x)), x.optString("guid"))
            wrong = true
        }

        val near = reply.optJSONObject("neighbours")
        val list = VersionChanges.objects(near?.optJSONArray("list"))
        if (list.isNotEmpty()) {
            out.add(Line(s(R.string.cc_neighbours, whole(near!!, "count")), heading = true))
            // fifty walls that a frame runs into alike are one line
            for ((how, of) in list.groupBy { it.optString("now") to mm(it.optDouble("by")) }) {
                val word = when (how.first) { "overlap" -> R.string.cc_overlap; "gap" -> R.string.cc_gap; else -> R.string.cc_follows }
                val names = of.map { name(it) }.sortedWith(compareBy({ it.length }, { it }))
                val who = names.take(NAMED).joinToString()
                line(s(word, if (names.size > NAMED) s(R.string.cc_and_more, who, AppLanguage.formatNumber((names.size - NAMED).toDouble(), 0)) else who, how.second), *of.map { it.optString("guid") }.toTypedArray())
                wrong = wrong || how.first != "follows"
            }
        }

        val checks = reply.optJSONObject("checks")
        val found = VersionChanges.objects(checks?.optJSONObject("model_check")?.optJSONArray("new")).map { CoreMessages.finding(it.optString("msg"), AppLanguage.current) to it } +
            VersionChanges.objects(checks?.optJSONObject("rebar_check")?.optJSONArray("new")).map { f -> BarFindings.finding(f, say).let { listOf(it.place, it.text).filter { t -> t.isNotEmpty() }.joinToString(". ") } to f }
        if (found.isNotEmpty()) {
            out.add(Line(s(R.string.cc_findings, AppLanguage.formatNumber(found.size.toDouble(), 0)), heading = true))
            for ((text, f) in found.take(MOST)) line(text, *VersionChanges.strings(f.optJSONArray("guids")).toTypedArray())
            wrong = true
        } else if (checks != null) {
            line(say.word(R.string.cc_no_findings))
        }
        for ((key, word) in listOf("old_size_in" to R.string.cc_old_size, "old_strength_in" to R.string.cc_old_strength)) {
            VersionChanges.strings(reply.optJSONArray(key)).takeIf { it.isNotEmpty() }?.let { line(s(word, it.joinToString())) }
        }
        line(say.word(R.string.cc_not_reckoned))
        lines = out
        hurts = wrong
    }

    private fun name(o: JSONObject): String = VersionChanges.text(o, "name") ?: VersionChanges.classWord("Ifc" + o.optString("kind").replaceFirstChar(Char::uppercase), say)

    companion object {
        /** Findings named one by one. */
        private const val MOST = 12

        /** Neighbours named in one line. */
        private const val NAMED = 3

        /** What a size is called: of a column its sides look along the axes, a beam has a height. */
        fun sizeWord(field: String, kind: String, round: Boolean): Int = when {
            round -> R.string.cc_diameter
            field == "thickness" -> R.string.cc_thickness
            kind == "column" || kind == "pile" -> if (field == "width") R.string.cc_along_x else R.string.cc_along_y
            field == "width" -> R.string.cc_width
            else -> R.string.cc_height
        }

        private val ACTIONS = mapOf(
            "resize" to R.string.cc_a_size, "set_concrete" to R.string.cc_a_concrete, "add_opening" to R.string.cc_a_opening, "resize_opening" to R.string.cc_a_opening,
            "move" to R.string.cc_a_move, "delete" to R.string.cc_a_delete,
        )

        /** What becomes in SIKKATU of the edits that a save wrote down (`sikkatu` of the reply); null when it is no house of SIKKATU. */
        fun fate(reply: JSONObject, say: Say): String? {
            val f = reply.optJSONObject("sikkatu") ?: return null
            val edits = VersionChanges.objects(f.optJSONArray("edits"))
            fun words(again: Boolean): String = edits.filter { it.optBoolean("repeated") == again }
                .groupingBy { say.word(ACTIONS[it.optString("action")] ?: if (it.optString("action").startsWith("add_")) R.string.cc_a_new else R.string.cc_a_other) }.eachCount()
                .entries.joinToString { (word, n) -> if (n > 1) "$word × $n" else word }
            return listOfNotNull(
                words(true).takeIf { it.isNotEmpty() }?.let { say(R.string.cc_repeats, arrayOf(it)) },
                words(false).takeIf { it.isNotEmpty() }?.let { say(R.string.cc_lists, arrayOf(it)) },
            ).joinToString("\n\n").ifEmpty { null }
        }
    }
}
