// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject

/** The bars of the house that its model has not, when SIKKATU says so beside it (`without` of the core). */
object MissingBars {
    fun said(reply: JSONObject, say: Say): String? {
        val o = reply.optJSONObject("without") ?: return null
        val word = say.word(if (o.optString("what") == "stirrups") R.string.bars_no_ties else R.string.bars_none)
        return listOfNotNull(word, VersionChanges.text(o, "message")).joinToString(" ")
    }
}

/** What `rebar_check` has found, by what is wrong and where. */
class BarFindings(reply: JSONObject, private val say: Say) {
    /** One place: a column and a beam, a slab, a position. */
    class Finding(val code: String, val error: Boolean, val place: String, val text: String, val guids: List<String>, val at: DoubleArray?)

    /** Findings that say the same of like elements. */
    class Group(val title: String, val error: Boolean, val findings: List<Finding>)

    /** The numbers of a code were used, and not the geometry alone. */
    val byNorm: Boolean = !reply.isNull("norm")
    val total: Int = reply.optInt("findings_total")

    /** What the file has not of the bars of the house; null: all of them are there. */
    val missing: String? = MissingBars.said(reply, say)
    val groups: List<Group>

    init {
        val list = VersionChanges.objects(reply.optJSONArray("findings"))
        groups = list.groupBy { kind(it, say) }.map { (title, of) -> Group(title, of.any { it.optString("severity") == "error" }, of.map { finding(it, say) }) }.sortedByDescending { it.error }
    }

    companion object {
        /** From here on a part is not beside its concrete at all, millimetres. */
        private const val AWAY = 1000.0

        /** What is wrong, in short. */
        val TITLES = linkedMapOf(
            "joint" to R.string.barc_joint, "opening" to R.string.barc_opening, "outside" to R.string.barc_outside, "long" to R.string.barc_long,
            "bend" to R.string.barc_bend, "lap" to R.string.barc_lap, "reach" to R.string.barc_reach, "cover" to R.string.barc_cover, "gap" to R.string.barc_gap,
            "far" to R.string.barc_far, "step" to R.string.barc_step, "least" to R.string.barc_least, "thin" to R.string.barc_thin, "short" to R.string.barc_short,
            "position" to R.string.barc_position, "loose" to R.string.barc_loose, "embed_bar" to R.string.barc_embed_bar, "embed_off" to R.string.barc_embed_off,
            "embed_deep" to R.string.barc_embed_deep, "embed_edge" to R.string.barc_embed_edge,
        )
        private val BARS = mapOf(
            "lower" to R.string.barw_lower, "upper" to R.string.barw_upper, "level" to R.string.barw_level, "upright" to R.string.barw_upright, "ties" to R.string.barw_ties,
            "embed" to R.string.barw_embed,
        )
        private val THROUGH = mapOf(
            "opening" to R.string.barw_opening, "pipe" to R.string.barw_pipe, "duct" to R.string.barw_duct, "cable" to R.string.barw_cable, "sleeve" to R.string.barw_sleeve,
        )
        private val WAYS = mapOf("up" to R.string.barw_up, "down" to R.string.barw_down, "along" to R.string.barw_along, "aside" to R.string.barw_aside)

        private fun words(f: JSONObject, say: Say): List<String> {
            val of = f.optJSONArray("of") ?: JSONArray()
            return List(of.length()) { say((BARS[of.optString(it)] ?: THROUGH[of.optString(it)] ?: R.string.barw_level), emptyArray()) }
        }

        private fun kind(f: JSONObject, say: Say): String {
            val classes = VersionChanges.objects(f.optJSONArray("hosts")).map { VersionChanges.classWord(it.optString("class"), say).lowercase() }.distinct().take(2)
            // that it is about an embedded part is in the title
            val bars = words(f, say).distinct().filter { it != say(R.string.barw_embed, emptyArray()) }.joinToString(" + ")
            val of = listOf(bars, classes.joinToString().let { if (it.isEmpty() || bars.isEmpty()) it else "($it)" }).filter { it.isNotEmpty() }.joinToString(" ")
            return say(TITLES[f.optString("code")] ?: R.string.barc_joint, emptyArray()) + if (of.isEmpty()) "" else ": $of"
        }

        /** The finding of a reply as a sentence, with the way out and the clause. */
        fun finding(f: JSONObject, say: Say): Finding {
            val code = f.optString("code")
            val hosts = VersionChanges.objects(f.optJSONArray("hosts"))
            val names = hosts.map { VersionChanges.text(it, "name") ?: VersionChanges.classWord(it.optString("class"), say) }
            val storey = hosts.firstNotNullOfOrNull { VersionChanges.text(it, "storey") }
            val place = if (f.optInt("hosts_total", hosts.size) > 2) "" else listOfNotNull(names.joinToString(" + ").ifEmpty { null }, storey).joinToString()
            fun number(key: String) = AppLanguage.formatNumber(f.optDouble(key), if (f.optString("unit") == "%") 3 else 0, minDecimals = 0)
            val bars = words(f, say).map { it.replaceFirstChar(Char::uppercase) }
            val first = bars.firstOrNull().orEmpty()
            val other = words(f, say).getOrNull(1).orEmpty()
            val (has, needs, n, mark) = listOf(number("has"), number("needs"), AppLanguage.formatNumber(f.optInt("count").toDouble(), 0), f.optString("mark"))
            fun s(@StringRes id: Int, vararg a: Any) = say(id, arrayOf(*a))
            val text = when (code) {
                "joint" -> if (f.optBoolean("twice")) s(R.string.bart_twice, first, n)
                else s(R.string.bart_joint, first, other, n, AppLanguage.formatNumber(Math.ceil(f.optDouble("needs") - f.optDouble("has")), 0))
                "opening" -> s(R.string.bart_opening, words(f, say).firstOrNull().orEmpty(), n)
                "outside" -> s(R.string.bart_outside, first, n, needs)
                "long" -> s(R.string.bart_long, mark, n, has, needs)
                "bend" -> s(R.string.bart_bend, mark, n, has, needs)
                "lap" -> s(R.string.bart_lap, first, has, needs, AppLanguage.formatNumber(f.optDouble("share"), 0))
                "reach" -> s(R.string.bart_reach, first, has, needs)
                "cover" -> s(R.string.bart_cover, first, has, needs, n)
                "gap" -> s(R.string.bart_gap, first, has, needs, n)
                "far" -> s(R.string.bart_far, first, has, needs, n)
                "step" -> s(R.string.bart_step, has, needs, n)
                "least" -> s(R.string.bart_least, first, has, needs)
                "thin" -> s(R.string.bart_thin, first, has, needs, n)
                "short" -> s(R.string.bart_short, mark, n, has, needs)
                "position" -> s(R.string.bart_position, mark)
                "loose" -> s(R.string.bart_loose, first, n)
                "embed_bar" -> s(R.string.bart_embed_bar, words(f, say).firstOrNull().orEmpty(), n, AppLanguage.formatNumber(Math.ceil(f.optDouble("needs") - f.optDouble("has")), 0))
                "embed_off" -> if (f.optDouble("has") >= AWAY) s(R.string.bart_embed_lost) else s(R.string.bart_embed_off, has)
                "embed_deep" -> s(R.string.bart_embed_deep, has, needs)
                "embed_edge" -> s(R.string.bart_embed_edge, has, needs)
                else -> f.optString("msg")
            }
            val out = f.optJSONObject("move")?.let { m ->
                val who = if (m.optInt("side") == 1) other else words(f, say).firstOrNull().orEmpty()
                s(R.string.bart_move, who, AppLanguage.formatNumber(m.optDouble("by"), 0), say(WAYS[m.optString("way")] ?: R.string.barw_aside, emptyArray()))
            }
            val clause = f.optJSONObject("clause")?.let { "${it.optString("doc")}, ${it.optString("clause")}" }
            val at = f.optJSONArray("at")?.takeIf { it.length() == 3 }?.let { a -> DoubleArray(3) { a.optDouble(it) } }
            val guids = f.optJSONArray("guids") ?: JSONArray()
            return Finding(code, f.optString("severity") == "error", place, listOfNotNull(text, out, clause).joinToString(". "), List(guids.length()) { guids.optString(it) }, at)
        }
    }
}

/** The check of the reinforcement: what is wrong by kind, then place by place; a place lights up its bars. */
class BarChecks(private val host: ModelQuestions.Host) {
    private val screen get() = host.screen

    private val say: Say = { id, args -> screen.getString(id, *args) }

    /** The person has said once by which code this device judges; until then the geometry alone is. */
    private var byNorm: Boolean
        get() = prefs().getBoolean(KEY, false)
        set(value) = prefs().edit().putBoolean(KEY, value).apply()

    private fun prefs() = screen.applicationContext.getSharedPreferences("view_options", Context.MODE_PRIVATE)

    fun ask() {
        host.read("rebar_check", { put("norm", if (byNorm) "sp63" else "none").put("limit", MOST).put("max_reply_bytes", 0) }, busy = screen.getString(R.string.barc_busy)) { show(BarFindings(it, say)) }
    }

    private fun show(found: BarFindings) {
        val rows = found.groups.map { g -> (if (g.error) "\u2716 " else "\u26A0 ") + g.title + " \u00B7 " + AppLanguage.formatNumber(g.findings.size.toDouble(), 0) }
        val dialog = AlertDialog.Builder(screen)
            .setTitle(screen.getString(if (found.byNorm) R.string.barc_title_norm else R.string.barc_title_shape))
            .setNegativeButton(R.string.s0134, null)
            .setNeutralButton(if (found.byNorm) R.string.barc_only_shape else R.string.barc_with_norm) { _, _ -> byNorm = !found.byNorm; ask() }
        val note = listOfNotNull(found.missing?.let { "\u26A0 $it" })
        if (rows.isEmpty()) dialog.setMessage((note + screen.getString(R.string.barc_clean)).joinToString("\n\n"))
        else dialog.setAdapter(CadUi.dialogItems(screen, note + rows)) { _, i -> found.groups.getOrNull(i - note.size)?.let { show(found, it) } ?: show(found) }
        dialog.show()
    }

    private fun show(found: BarFindings, group: BarFindings.Group) {
        val rows = group.findings.map { f -> listOf(f.place, f.text).filter { it.isNotEmpty() }.joinToString(". ") }
        AlertDialog.Builder(screen)
            .setTitle(group.title)
            .setAdapter(CadUi.dialogItems(screen, rows)) { _, i -> group.findings[i].let { host.showBars(it.guids, it.at, rows[i]) } }
            .setPositiveButton(R.string.barc_notes) { _, _ -> note(group) }
            .setNeutralButton(R.string.barc_back) { _, _ -> show(found) }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** The findings of a kind as notes beside the model, for the one who drew it. */
    private fun note(group: BarFindings.Group) = host.notes(
        group.findings.take(NOTES).map { f ->
            JSONObject().put("title", group.title).put("text", listOf(f.place, f.text).filter { it.isNotEmpty() }.joinToString("\n")).put("guids", JSONArray(f.guids.take(IN_NOTE))).apply {
                f.at?.let { p ->
                    put("camera", JSONObject().put("position", JSONArray(listOf(p[0] + 1.5, p[1] - 1.5, p[2] + 1.5))).put("direction", JSONArray(listOf(-0.5774, 0.5774, -0.5774)))
                        .put("up", JSONArray(listOf(-0.4082, 0.4082, 0.8165))).put("fov", 60.0))
                }
            }
        },
    )

    private companion object {
        const val KEY = "rebar_by_norm"
        const val MOST = 1000
        const val NOTES = 50
        const val IN_NOTE = 100
    }
}
