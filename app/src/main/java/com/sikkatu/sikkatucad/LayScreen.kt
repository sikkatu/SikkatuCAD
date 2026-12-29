// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject

/**
 * The rule that the bars of an element are laid by (`rebar_rule`), as the person reads and changes it. The numbers are those of
 * the core, in millimetres; plain Kotlin apart from the string ids, so a JVM test runs it. [heads]: the columns that a slab hangs
 * on without beams, and how far past them bars go by the span (`columns` of the reply).
 */
class LayRule(private val rule: JSONObject, private val say: Say, private val heads: JSONObject? = null) {
    private enum class How { DIAMETER, COUNT, MM, METRES, FLAG, NETS, STEEL }

    /** Where a number stands in the rule, and what it is called: a word of its own, or that of its part. */
    private class Number(val path: String, val how: How, val word: Int, val part: Int? = null)

    val kind: String = rule.optString("kind")

    private fun s(id: Int, vararg a: Any): String = say(id, arrayOf(*a))
    private fun at(path: String): Any? = path.split('.').fold(rule as Any?) { o, k -> (o as? JSONObject)?.opt(k) }.takeIf { it != null && it != JSONObject.NULL }
    private fun number(path: String): Double? = (at(path) as? kotlin.Number)?.toDouble()

    private fun net(path: String, part: Int) = listOf(Number("$path.d_mm", How.DIAMETER, R.string.lay_d, part), Number("$path.step_mm", How.MM, R.string.lay_step, part))
    private fun few(path: String, part: Int) = listOf(Number("$path.n", How.COUNT, R.string.lay_n, part), Number("$path.d_mm", How.DIAMETER, R.string.lay_d, part))
    private fun mm(path: String, word: Int) = Number(path, How.MM, word)

    private val onColumns = (heads?.optInt("count") ?: 0) > 0 || at("columns") != null

    /** First what is changed most, the covers and the steel last. */
    private val numbers: List<Number> = when (kind) {
        "slab" -> net("bottom", R.string.lay_bottom) + net("top", R.string.lay_top) +
            (if (onColumns) net("columns", R.string.lay_columns) + mm("columns.reach_mm", R.string.lay_reach) else emptyList()) +
            listOf(Number("edges", How.FLAG, R.string.lay_edges), mm("under_mm", R.string.lay_under), mm("over_mm", R.string.lay_over), mm("side_mm", R.string.lay_side))
        "wall" -> net("upright", R.string.lay_upright) + net("level", R.string.lay_level) +
            listOf(Number("nets", How.NETS, R.string.lay_nets), Number("edges", How.FLAG, R.string.lay_edges), mm("cover_mm", R.string.lay_cover))
        "column" -> few("bars", R.string.lay_bars) + Number("ties.d_mm", How.DIAMETER, R.string.lay_d, R.string.lay_ties) +
            listOf(mm("ties.step_mm", R.string.lay_ties_step), mm("ties.dense_mm", R.string.lay_ties_dense), mm("cover_mm", R.string.lay_cover))
        "beam" -> few("top", R.string.lay_top) + few("bottom", R.string.lay_bottom) + few("supports", R.string.lay_supports) + few("spans", R.string.lay_spans) +
            Number("ties.d_mm", How.DIAMETER, R.string.lay_d, R.string.lay_ties) +
            listOf(mm("ties.near_mm", R.string.lay_ties_near), mm("ties.between_mm", R.string.lay_ties_between), mm("over_mm", R.string.lay_over), mm("under_mm", R.string.lay_under), mm("beside_mm", R.string.lay_beside))
        "footing" -> net("bars", R.string.lay_net) + listOf(mm("up_mm", R.string.lay_up), Number("rings", How.COUNT, R.string.lay_rings), mm("cover_mm", R.string.lay_cover))
        "stair" -> net("bottom", R.string.lay_bottom) + net("top", R.string.lay_top) + mm("ends_pct", R.string.lay_ends) + net("cross", R.string.lay_cross) +
            listOf(mm("under_mm", R.string.lay_under), mm("over_mm", R.string.lay_over_stair), mm("side_mm", R.string.lay_side))
        else -> emptyList()
    } + Number("steel", How.STEEL, R.string.lay_steel) + Number("stock_m", How.METRES, R.string.lay_stock)

    /** The parts of a rule that there may be none of. */
    private val optional: Set<String> = when (kind) { "slab" -> setOf("top", "columns"); "stair" -> setOf("top"); "beam" -> setOf("supports", "spans"); else -> emptySet() }
    private fun Number.partOf(): String? = path.substringBefore('.', "").takeIf { it in optional }

    private fun shown(x: Double) = EditForm.fmt(Math.rint(x * 1000) / 1000)

    fun fields(): List<FormField> = numbers.map { n ->
        val label = n.part?.let { s(n.word, say.word(it)) } ?: if (n.path == REACH) s(n.word, heads?.takeIf { it.has("reach") }?.let { shown(it.optDouble("reach") * 1000) } ?: "\u2013") else say.word(n.word)
        val now = number(n.path)
        when (n.how) {
            How.FLAG -> FormField(n.path, label, FormField.Kind.FLAG, (at(n.path) == true).toString())
            How.STEEL -> FormField(n.path, label, FormField.Kind.TEXT, rule.optString(n.path))
            How.NETS -> FormField(n.path, label, FormField.Kind.CHOICE, if ((now ?: 2.0) < 1.5) "1" else "2", listOf("1", "2"), listOf(say.word(R.string.lay_nets_one), say.word(R.string.lay_nets_two)))
            How.DIAMETER -> {
                val sizes = (SIZES + listOfNotNull(now?.let { shown(it) })).distinct().sortedBy { it.toDouble() }
                val none = if (n.partOf() != null) listOf("") else emptyList()
                FormField(n.path, label, FormField.Kind.CHOICE, now?.let { shown(it) }.orEmpty(), none + sizes, none.map { say.word(R.string.lay_none) } + sizes.map { "Ø" + AppLanguage.formatNumber(it.toDouble(), 1, minDecimals = 0) })
            }
            How.COUNT -> FormField(n.path, label, FormField.Kind.INT, now?.let { shown(it) } ?: if (n.partOf() != null) "1" else "")
            // the step of a net that is not there is that of the other one
            How.MM, How.METRES -> FormField(n.path, label, FormField.Kind.NUMBER, (now ?: when (n.path) { "top.step_mm" -> number("bottom.step_mm"); "columns.step_mm" -> number("top.step_mm") ?: number("bottom.step_mm"); else -> null })?.let { shown(it) }.orEmpty())
        }
    }

    /** The rule with the numbers of a form in it; a part without a diameter goes. */
    fun with(form: JSONObject): JSONObject {
        val out = JSONObject()
        fun put(path: String, value: Any) {
            val keys = path.split('.')
            val o = keys.dropLast(1).fold(out) { o, k -> o.optJSONObject(k) ?: JSONObject().also { o.put(k, it) } }
            o.put(keys.last(), value)
        }
        val gone = optional.filter { !form.has("$it.d_mm") || form.optString("$it.d_mm").isEmpty() }
        for (n in numbers) {
            val part = n.partOf()
            if (part in gone || !form.has(n.path)) continue
            when (n.how) {
                How.FLAG -> put(n.path, form.optBoolean(n.path))
                How.STEEL -> form.optString(n.path).trim().takeIf { it.isNotEmpty() }?.let { put(n.path, it) }
                else -> form.optString(n.path).toDoubleOrNull()?.let { put(n.path, it) } ?: if (n.path == REACH && number(REACH) != null) put(REACH, JSONObject.NULL) else Unit
            }
        }
        for (part in gone) if (at(part) != null) out.put(part, JSONObject.NULL)
        return out
    }

    /** "Bottom: Ø12 at 200", one line for each part. */
    fun words(): List<String> {
        fun size(path: String) = number(path)?.let { "Ø" + AppLanguage.formatNumber(it, 1, minDecimals = 0) }
        fun mm(path: String) = AppLanguage.formatNumber(number(path) ?: 0.0, 0)
        fun net(path: String, part: Int) = size("$path.d_mm")?.let { s(R.string.lay_row, say.word(part), s(R.string.lay_at, it, mm("$path.step_mm"))) }
        fun few(path: String, part: Int) = size("$path.d_mm")?.let { s(R.string.lay_row, say.word(part), mm("$path.n") + " " + it) }
        val ties = size("ties.d_mm")
        return when (kind) {
            "slab" -> listOfNotNull(net("bottom", R.string.lay_bottom), net("top", R.string.lay_top), net("columns", R.string.lay_columns))
            "stair" -> listOfNotNull(net("bottom", R.string.lay_bottom), net("top", R.string.lay_top), net("cross", R.string.lay_cross))
            "wall" -> listOfNotNull(net("upright", R.string.lay_upright), net("level", R.string.lay_level))
            "column" -> listOfNotNull(few("bars", R.string.lay_bars), ties?.let { s(R.string.lay_row, say.word(R.string.lay_ties), s(R.string.lay_at, it, mm("ties.step_mm"))) })
            "beam" -> listOfNotNull(few("top", R.string.lay_top), few("bottom", R.string.lay_bottom), few("supports", R.string.lay_supports), few("spans", R.string.lay_spans), ties?.let { s(R.string.lay_row, say.word(R.string.lay_ties), s(R.string.lay_at, it, mm("ties.near_mm") + " / " + mm("ties.between_mm"))) })
            "footing" -> listOfNotNull(net("bars", R.string.lay_net))
            else -> emptyList()
        }
    }

    companion object {
        private const val REACH = "columns.reach_mm"

        /** The diameters that are sold, in millimetres. */
        private val SIZES = listOf("6", "8", "10", "12", "14", "16", "18", "20", "22", "25", "28", "32", "36", "40")
    }
}

/** What a laying that was tried comes to: how many bars and how much steel, what became weaker, what no longer fits. */
class LayOutcome(reply: JSONObject, kind: String, private val say: Say, left: Int = 0) {
    val hurts: Boolean
    val lines: List<EditOutcome.Line>

    private fun s(id: Int, vararg a: Any): String = say(id, arrayOf(*a))
    private fun whole(o: JSONObject, key: String) = AppLanguage.formatNumber(o.optDouble(key, 0.0), 0)

    init {
        val out = ArrayList<EditOutcome.Line>()
        fun line(text: String, vararg guids: String) = out.add(EditOutcome.Line(text, guids = guids.toList()))
        var wrong = false
        val b = of(reply) ?: JSONObject()
        val kg = b.optJSONObject("kg") ?: JSONObject()
        fun mass(key: String) = AppLanguage.formatNumber(kg.optDouble(key, 0.0), 1)
        line(if (kg.optDouble("before", 0.0) > 0.0) s(R.string.lay_count_was, whole(b, "laid"), mass("before"), mass("after")) else s(R.string.lay_count, whole(b, "laid"), mass("after")))
        if (b.optInt("elements") > 1) line(s(R.string.lay_elements, whole(b, "elements")))
        for (a in VersionChanges.objects(b.optJSONArray("amounts"))) {
            val what = say.word(PARTS[a.optString("what")] ?: continue)
            val unit = say.word(if (a.optString("unit") == "cm2") R.string.lay_cm2 else R.string.lay_cm2_m)
            fun n(key: String) = AppLanguage.formatNumber(a.optDouble(key), 2)
            val weak = a.optBoolean("weaker")
            wrong = wrong || weak
            line(when {
                weak -> s(R.string.lay_weaker, what, n("was"), n("now"), unit)
                a.has("was") && a.optDouble("was") != a.optDouble("now") -> s(R.string.lay_amount_was, what, n("was"), n("now"), unit)
                else -> s(R.string.lay_amount, what, n("now"), unit)
            })
        }
        // they stand out of the element on purpose, and look like a mistake to one who is not told
        for (n in VersionChanges.objects(b.optJSONArray("into")).filter { it.optDouble("reach") >= SEEN }.take(3)) {
            line(s(R.string.lay_into, n.optString("name").ifEmpty { "?" }, whole(n, "bars"), AppLanguage.formatNumber(n.optDouble("reach"), 2)), n.optString("guid"))
        }
        if (left > 0) line(s(R.string.lay_left, AppLanguage.formatNumber(left.toDouble(), 0)))
        if (b.optInt("frozen") > 0) line(s(R.string.lay_frozen, whole(b, "frozen")))
        if (b.optInt("stuck") > 0) {
            line(s(R.string.lay_stuck, whole(b, "stuck")))
            wrong = true
        }
        val checks = reply.optJSONObject("checks")
        val found = VersionChanges.objects(checks?.optJSONObject("rebar_check")?.optJSONArray("new"))
        if (found.isNotEmpty()) {
            out.add(EditOutcome.Line(s(R.string.cc_findings, AppLanguage.formatNumber(found.size.toDouble(), 0)), heading = true))
            for (f in found.take(MOST)) BarFindings.finding(f, say).let { line(listOf(it.place, it.text).filter { t -> t.isNotEmpty() }.joinToString(". "), *VersionChanges.strings(f.optJSONArray("guids")).toTypedArray()) }
            wrong = true
        } else if (checks != null) {
            line(say.word(R.string.lay_no_findings))
        }
        line(say.word(R.string.lay_not_reckoned))
        lines = out
        hurts = wrong
    }

    companion object {
        private const val MOST = 12

        /** Bars that stand out less than this, in metres, end in the edge of the beam under them: nobody takes that for a mistake. */
        private const val SEEN = 0.15

        /** What the layout tells: of the whole reply, or of its one edit when that changed nothing. */
        fun of(reply: JSONObject): JSONObject? = reply.optJSONObject("rebar") ?: reply.optJSONArray("results")?.optJSONObject(0)?.optJSONObject("rebar")

        private val PARTS = mapOf(
            "bottom" to R.string.lay_bottom, "top" to R.string.lay_top, "upright" to R.string.lay_upright, "level" to R.string.lay_level, "bars" to R.string.lay_bars,
            "ties" to R.string.lay_ties, "supports" to R.string.lay_supports, "spans" to R.string.lay_spans, "near" to R.string.lay_ties_at, "between" to R.string.lay_ties_mid,
            "columns" to R.string.lay_columns, "cross" to R.string.lay_cross,
        )
    }
}

/** Bars laid by a rule: its numbers asked, the outcome read before anything is made; laid already, the rule changed or taken back. */
class LayScreen(private val host: ModelQuestions.Host) {
    private val screen get() = host.screen
    private val say: Say = { id, args -> screen.getString(id, *args) }

    fun ask(guid: String) = host.read("rebar_rule", { put("guid", guid) }) { q ->
        q.optJSONObject("no_rule")?.let { return@read host.say(DrawingEditor.message(ApiReply.refusal(it))) }
        if (q.optBoolean("laid")) laid(guid, q) else form(guid, q, q.optJSONObject("like")?.optJSONObject("rule") ?: q.optJSONObject("rule") ?: JSONObject(), JSONObject())
    }

    private fun title(q: JSONObject) = screen.getString(R.string.lay_title) + ": " + (VersionChanges.text(q, "name") ?: VersionChanges.classWord(q.optString("class"), say))

    /** What there is to do with bars that lie by a rule. */
    private fun laid(guid: String, q: JSONObject) {
        val rule = q.optJSONObject("rule") ?: JSONObject()
        val bars = q.optJSONObject("bars") ?: JSONObject()
        val rows = ArrayList<Pair<String, () -> Unit>>()
        rows += (listOf(screen.getString(R.string.lay_change)) + LayRule(rule, say).words()).joinToString("\n") to { form(guid, q, rule, JSONObject()) }
        if (bars.optInt("frozen") > 0) rows += screen.getString(R.string.lay_release_all, bars.optInt("frozen")) to { host.change(screen.getString(R.string.lay_release)) { it.edit(guid, "freeze_rebar", JSONObject().put("on", false)) }; Unit }
        rows += screen.getString(R.string.lay_remove, bars.optInt("laid")) to { host.change(screen.getString(R.string.lay_removed)) { it.edit(guid, "lay_rebar", JSONObject().put("remove", true)) }; Unit }
        AlertDialog.Builder(screen)
            .setTitle(title(q))
            .setAdapter(CadUi.dialogItems(screen, rows.map { it.first })) { _, i -> rows[i].second() }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun form(guid: String, q: JSONObject, rule: JSONObject, had: JSONObject) {
        val words = LayRule(rule, say, q.optJSONObject("columns"))
        val fields = ArrayList(words.fields())
        val alike = q.optInt("alike")
        val others = q.optJSONObject("bars")?.optInt("others") ?: 0
        // both of these go before the covers and the steel, which few people change
        val first = ArrayList<FormField>()
        if (alike > 0) first += FormField(WHO, screen.getString(R.string.cc_who), FormField.Kind.CHOICE, if (had.optBoolean("all")) ALIKE else ONE, listOf(ONE, ALIKE), listOf(screen.getString(R.string.cc_who_one), screen.getString(R.string.cc_who_alike, alike)))
        if (others > 0) first += FormField(REPLACE, screen.getString(R.string.lay_replace, others), FormField.Kind.FLAG, had.optBoolean(REPLACE).toString())
        fields.addAll(0, first)
        host.ask(title(q), fields, screen.getString(R.string.cc_try)) { p ->
            val changed = words.with(p)
            val params = JSONObject().put("rule", changed)
            if (p.optString(WHO) == ALIKE) params.put("all", true)
            if (p.optBoolean(REPLACE)) params.put(REPLACE, true)
            attempt(guid, q, params) { form(guid, q, merged(rule, changed), params) }
        }
    }

    private fun attempt(guid: String, q: JSONObject, params: JSONObject, again: () -> Unit) {
        host.read("edit", {
            put("target", guid).put("action", "lay_rebar").put("params", params).put("dry_run", true).put("allow_empty", true)
            put("validate", false).put("check", JSONArray().put("rebar_check")).put("max_reply_bytes", 0)
        }, busy = screen.getString(R.string.cc_trying)) { reply ->
            val b = LayOutcome.of(reply) ?: JSONObject()
            if (b.optInt("created") + b.optInt("changed") + b.optInt("deleted") == 0) return@read host.say(screen.getString(R.string.lay_same))
            show(title(q), LayOutcome(reply, q.optString("kind"), say, q.optInt("left_out")), again) { host.change(screen.getString(R.string.lay_title)) { it.edit(guid, "lay_rebar", params) } }
        }
    }

    private fun show(title: String, o: LayOutcome, again: () -> Unit, apply: () -> Unit) {
        AlertDialog.Builder(screen)
            .setTitle((if (o.hurts) "\u26A0 " else "") + title)
            .setAdapter(CadUi.dialogItems(screen, o.lines.map { CadUi.headed(it.text, it.heading) })) { _, i -> if (o.lines[i].guids.isEmpty()) show(title, o, again, apply) else host.lightUp(o.lines[i].guids, o.lines[i].text) }
            .setPositiveButton(R.string.ed_apply) { _, _ -> apply() }
            .setNeutralButton(R.string.cc_again) { _, _ -> again() }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    companion object {
        private const val WHO = "who"
        private const val ONE = "one"
        private const val ALIKE = "alike"
        private const val REPLACE = "replace"

        /** What bars are laid in. */
        val LAID = setOf("IfcSlab", "IfcRoof", "IfcWall", "IfcWallStandardCase", "IfcColumn", "IfcBeam", "IfcMember", "IfcFooting", "IfcStair", "IfcStairFlight")

        /** [rule] with the numbers of [over] in it. */
        fun merged(rule: JSONObject, over: JSONObject): JSONObject {
            val out = JSONObject(rule.toString())
            for (k in over.keys()) {
                val (a, b) = out.optJSONObject(k) to over.optJSONObject(k)
                if (a != null && b != null) out.put(k, merged(a, b)) else out.put(k, over.get(k))
            }
            return out
        }
    }
}
