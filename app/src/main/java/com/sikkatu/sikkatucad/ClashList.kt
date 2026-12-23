// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import com.sikkatu.sikkatucad.VersionChanges.Companion.classWord
import com.sikkatu.sikkatucad.VersionChanges.Companion.objects
import com.sikkatu.sikkatucad.VersionChanges.Companion.text
import org.json.JSONArray
import org.json.JSONObject

/**
 * The reply of `clash` as a person reads it: one entry for one straight run with all that it runs into, how deep, where in
 * the beam, and which way it can be led out. Plain Kotlin apart from the string ids, so a JVM test runs it with any [Say].
 */
class ClashList(reply: JSONObject, private val say: Say) {

    /** What the run meets. */
    enum class Kind(val key: String, @StringRes val word: Int) {
        STRUCTURE("structure", R.string.clash_k_structure),
        WALLS("walls", R.string.clash_k_walls),
        RUNS("runs", R.string.clash_k_runs),
        OTHER("other", R.string.clash_k_other),
    }

    /** An element of the open model ([file] 0) or of the second one. */
    class Part(val file: Int, val guid: String, val title: String)

    /** One body that the run meets. [depth]: how far it has to go to be out of it; [gap]: it is only too near. All in metres. */
    class Hit(val kind: Kind, val run: Part, val with: Part, val depth: Double?, val gap: Double?, val place: String?, val at: DoubleArray, val noted: String?, val accepted: Boolean)

    /** A shift that frees the whole run ([stop] null), or what stops it. */
    class Move(@StringRes val word: Int, val sign: String, val way: DoubleArray, val by: Double, val openings: Int, val stop: String?)

    /** One straight run: its pieces, what it meets, the ways out, the shortest first. */
    class Group(val title: String, val runs: List<Part>, val hits: List<Hit>, val moves: List<Move>) {
        /** Looked at, and meant to be so. */
        val accepted: Boolean = hits.all { it.accepted }
        val noted: Boolean = hits.any { it.noted != null }
        val kinds: Set<Kind> = hits.mapTo(LinkedHashSet()) { it.kind }

        /** The shift that is offered. */
        val best: Move? = moves.firstOrNull { it.stop == null }

        /** Around the places of all hits. */
        val box: DoubleArray = DoubleArray(6) { i -> if (i < 3) hits.minOf { it.at[i] } - AROUND else hits.maxOf { it.at[i - 3] } + AROUND }
    }

    val total: Int = reply.optInt("total")
    private val counts = reply.optJSONObject("counts") ?: JSONObject()
    val groups: List<Group>

    /** Why there may be nothing to find: `no_runs`, `nothing_built`, `models_apart`. */
    val warnings: List<String> = objects(reply.optJSONArray("warnings")).map { it.optString("code") }

    init {
        val hits = objects(reply.optJSONArray("findings")).map { hit(it) }
        val all = objects(reply.optJSONArray("groups")).mapNotNull { g ->
            val own = g.optJSONArray("findings")?.let { a -> (0 until a.length()).mapNotNull { hits.getOrNull(a.optInt(it, -1)) } }.orEmpty()
            if (own.isEmpty()) return@mapNotNull null
            val runs = objects(g.optJSONArray("runs"))
            val size = g.optJSONObject("size")?.let { size(it) }
            val first = runs.first()
            val title = listOfNotNull(classWord(first.optString("class"), say) + (text(first, "system") ?: text(first, "name"))?.let { ": $it" }.orEmpty(), size, text(first, "storey")).joinToString(" · ")
            Group(title, runs.map { part(it) }, own, objects(g.optJSONArray("moves")).map { move(it) })
        }
        // where most is to be done first, what was accepted last
        groups = all.sortedWith(compareBy({ it.accepted }, { -it.hits.count { h -> h.gap == null } }))
    }

    fun count(kind: Kind): Int = counts.optInt(kind.key, -1)

    private fun part(o: JSONObject) = Part(o.optInt("file"), o.optString("guid"), classWord(o.optString("class"), say) + (text(o, "name")?.let { ": $it" } ?: ""))

    private fun size(o: JSONObject): String? = when {
        o.has("diameter") -> "⌀" + mm(o.optDouble("diameter"))
        o.has("width") -> "${mm(o.optDouble("width"))}×${mm(o.optDouble("height"))}"
        else -> null
    }

    private fun hit(o: JSONObject): Hit {
        val at = o.optJSONArray("at")
        val note = o.optJSONObject("note")
        return Hit(
            Kind.entries.firstOrNull { it.key == o.optString("kind") } ?: Kind.OTHER,
            part(o.optJSONObject("a") ?: JSONObject()),
            part(o.optJSONObject("b") ?: JSONObject()),
            o.optDouble("depth").takeIf { it.isFinite() },
            o.optDouble("gap").takeIf { it.isFinite() },
            o.optJSONObject("place")?.let { place(it) },
            DoubleArray(3) { at?.optDouble(it, 0.0) ?: 0.0 },
            note?.optString("guid"),
            note?.optString("status") == "resolved",
        )
    }

    /** Where in the beam or in the column: a hole there has to be allowed by whoever reckoned the structure. */
    private fun place(o: JSONObject): String {
        val end = mm(o.optDouble("from_end"))
        return if (o.has("height")) say(R.string.clash_place_beam, arrayOf(mm(o.optDouble("from_bottom")), mm(o.optDouble("height")), end)) else say(R.string.clash_place_column, arrayOf(mm(o.optDouble("from_bottom"))))
    }

    private fun move(o: JSONObject): Move {
        val (word, sign) = when (o.optString("dir")) {
            "down" -> R.string.clash_down to "↓"
            "up" -> R.string.clash_up to "↑"
            else -> R.string.clash_side to "↔"
        }
        val way = o.optJSONArray("way") ?: JSONArray()
        return Move(word, sign, DoubleArray(3) { way.optDouble(it, 0.0) }, o.optDouble("by", 0.0), o.optInt("openings"), o.optJSONObject("stopped_by")?.let { part(it).title })
    }

    // ---- words

    /** What is said of one body that the run meets. */
    fun words(h: Hit): String {
        val how = h.gap?.let { say(R.string.clash_gap, arrayOf(mm(it))) } ?: h.depth?.let { say(R.string.clash_depth, arrayOf(mm(it))) } ?: say.word(R.string.clash_whole)
        return listOfNotNull(h.with.title, how, h.place).joinToString(" · ")
    }

    fun words(m: Move): String {
        val by = "${m.sign} " + say(m.word, arrayOf(mm(m.by)))
        return when {
            m.stop != null -> "${m.sign} " + say(R.string.clash_stopped, arrayOf(say.word(WAYS.getValue(m.word)), m.stop))
            m.openings > 0 -> by + ", " + say(R.string.clash_openings, arrayOf(m.openings))
            else -> by
        }
    }

    /** The one line that tells what to do. */
    fun advice(g: Group): String = g.best?.let { words(it) } ?: say.word(R.string.clash_no_way)

    /** The list as a table: a line for each body that a run meets, the runs in the order of the list. */
    fun sheets(title: String, about: String, shown: List<Group>): List<Table.Sheet> {
        val heads = listOf(R.string.clash_t_run, R.string.clash_t_with, R.string.cmp_t_kind, R.string.clash_t_depth, R.string.clash_t_place, R.string.clash_t_advice, R.string.clash_t_state, R.string.clash_t_xyz, R.string.clash_t_guid_run, R.string.clash_t_guid_with)
        val table = ArrayList<List<Table.Cell?>>()
        table += listOf(Table.Text(title, Table.Look.TITLE))
        table += listOf(Table.Text(about, Table.Look.NOTE))
        table += heads.map { Table.Text(say.word(it), Table.Look.HEAD) }
        for (g in shown) for ((i, h) in g.hits.withIndex()) {
            fun cell(text: String?) = text?.ifEmpty { null }?.let { Table.Text(it) }
            table += listOf(
                Table.Text(g.title, if (i == 0) Table.Look.SECTION else Table.Look.PLAIN),
                cell(h.with.title), cell(say.word(h.kind.word)),
                (h.depth ?: h.gap?.let { -it })?.let { Table.Number(it * 1000.0, 0) },
                cell(h.place), cell(if (i == 0) advice(g) else null), cell(state(h)?.let { say.word(it) }),
                cell(h.at.joinToString("; ") { DrawingUnits.number(it, 2) }), cell(h.run.guid), cell(h.with.guid),
            )
        }
        return listOf(Table.Sheet(title, listOf(40, 44, 20, 14, 44, 44, 14, 24, 26, 26), table, 3, filter = true))
    }

    @StringRes
    private fun state(h: Hit): Int? = if (h.accepted) R.string.clash_accepted else if (h.noted != null) R.string.clash_noted else null

    companion object {
        /** So much of the model is seen round the places of a run, metres. */
        private const val AROUND = 0.5

        private val WAYS = mapOf(R.string.clash_down to R.string.clash_w_down, R.string.clash_up to R.string.clash_w_up, R.string.clash_side to R.string.clash_w_side)

        /** Metres as whole millimetres. */
        fun mm(v: Double): String = DrawingUnits.number(v * 1000.0, 0)
    }
}
