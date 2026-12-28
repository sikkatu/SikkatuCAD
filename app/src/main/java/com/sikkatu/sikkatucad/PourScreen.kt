// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject

/** What is poured at one go (`pours`) as lines for a person; plain Kotlin apart from the string ids, so a JVM test runs it. */
class Pours(private val reply: JSONObject, private val say: Say) {
    /** A line of the list: what a touch of it shows, or the joint that it is about. */
    class Line(val text: String, val heading: Boolean = false, val guids: List<String> = emptyList(), val joint: JSONObject? = null)

    /** Groups were written for other programs, and the model has changed since. */
    val stale: Boolean = reply.optJSONObject("written")?.optBoolean("same") == false
    val empty: Boolean = reply.optInt("count") == 0

    private fun s(id: Int, vararg a: Any): String = say(id, arrayOf(*a))

    fun lines(): List<Line> {
        val out = ArrayList<Line>()
        out += Line(s(R.string.pour_total, number(reply, "concrete", 2), number(reply, "order", 1), AppLanguage.formatNumber(reply.optDouble("waste", 0.0), 1, minDecimals = 0)), heading = true)
        for (p in VersionChanges.objects(reply.optJSONArray("pours"))) {
            val guids = VersionChanges.objects(p.optJSONArray("elements")).map { it.optString("guid") }
            out += Line(listOf("${p.optInt("no")}. ${name(p)}", amount(p), work(p)).filter { it.isNotEmpty() }.joinToString("\n"), guids = guids)
        }
        // what looks like concrete and has no material: it is not in the numbers above
        for (o in VersionChanges.objects(reply.optJSONArray("no_material"))) {
            out += Line("\u26A0 " + s(R.string.pour_no_material, Takeoff.kind(o.optString("kind"), say), o.optInt("count")), guids = VersionChanges.strings(o.optJSONArray("guids")))
        }
        out += Line(say.word(R.string.pour_joints), heading = true)
        val joints = VersionChanges.objects(reply.optJSONArray("joints"))
        if (joints.isEmpty()) out += Line(say.word(R.string.pour_no_joints))
        for (j in joints) {
            val text = listOfNotNull(
                s(R.string.joint_row, jointName(j.optString("name"), say), number(j, "area", 2)),
                if (j.optInt("bars") > 0) s(R.string.joint_bars, AppLanguage.formatNumber(j.optInt("bars").toDouble(), 0), number(j, "stand_out", 2)) else null,
                TROUBLE[j.optString("problem")]?.let { "\u26A0 " + say.word(it) },
            )
            out += Line(text.joinToString("\n"), guids = listOf(j.optString("guid")) + VersionChanges.strings(j.optJSONArray("cuts")), joint = j)
        }
        return out
    }

    private fun name(p: JSONObject): String {
        val at = VersionChanges.text(p, "storey") ?: if (p.isNull("level")) "" else AppLanguage.formatNumber(p.optDouble("level"), 3)
        val what = when (p.optString("what")) {
            "piles" -> say.word(R.string.pour_piles)
            "base" -> say.word(R.string.pour_base)
            "posts" -> s(R.string.pour_posts, at)
            else -> s(if ("stair" in VersionChanges.strings(p.optJSONArray("kinds"))) R.string.pour_floor_stair else R.string.pour_floor, at)
        }
        return what + p.optJSONObject("part")?.let { s(R.string.pour_part, it.optInt("n"), it.optInt("of")) }.orEmpty()
    }

    private fun amount(p: JSONObject): String {
        val classes = VersionChanges.objects(p.optJSONArray("classes")).mapNotNull { VersionChanges.text(it, "class") }.distinct()
        return (listOf(s(R.string.pour_amount, number(p, "concrete", 2), number(p, "order", 1))) + classes).joinToString(", ")
    }

    private fun work(p: JSONObject): String {
        val f = p.optJSONObject("formwork") ?: JSONObject()
        val boards = listOf("soffit", "side", "stop_ends").sumOf { f.optDouble(it, 0.0) }
        val after = p.optJSONArray("after")?.let { a -> List(a.length()) { a.optInt(it).toString() } }.orEmpty()
        return listOfNotNull(
            if (boards > 0.005) s(R.string.pour_boards, AppLanguage.formatNumber(boards, 1)) else null,
            if (p.optDouble("steel", 0.0) > 0.05) s(R.string.pour_steel, number(p, "steel", 0)) else null,
            if (after.isNotEmpty()) s(R.string.pour_after, after.joinToString(", ")) else null,
        ).joinToString(", ")
    }

    companion object {
        private val TROUBLE = mapOf("parts_nothing" to R.string.joint_idle, "no_element" to R.string.joint_lost, "cuts_nothing" to R.string.joint_lost)
        private const val OURS = "Construction joint "

        private fun number(o: JSONObject, key: String, decimals: Int) = AppLanguage.formatNumber(o.optDouble(key, 0.0), decimals)

        /** The name that a joint has got from the program in the language of the app, any other as it is. */
        fun jointName(name: String, say: Say): String = name.removePrefix(OURS).takeIf { it != name && it.toIntOrNull() != null }?.let { say(R.string.joint_one, arrayOf(it)) } ?: name
    }
}

/** What a joint that was tried comes to: where it stands, why not where it was asked for, what becomes of the bars. */
class JointOutcome(reply: JSONObject, private val say: Say) {
    val lines: List<EditOutcome.Line>
    val hurts: Boolean

    private fun s(id: Int, vararg a: Any): String = say(id, arrayOf(*a))

    init {
        val out = ArrayList<EditOutcome.Line>()
        fun metres(x: Double) = AppLanguage.formatNumber(x, 2)
        val j = reply.optJSONObject("joint") ?: JSONObject()
        val at = j.optJSONArray("at") ?: JSONArray()
        out += EditOutcome.Line(s(R.string.joint_stands, metres(at.optDouble(0, 0.0)), metres(at.optDouble(1, 0.0)), metres(j.optDouble("long", 0.0)), AppLanguage.formatNumber(j.optInt("cuts").toDouble(), 0)))
        j.optJSONObject("why")?.let { why -> out += EditOutcome.Line(s(R.string.joint_moved, metres(j.optDouble("moved", 0.0)), reason(why))) }
        val b = reply.optJSONObject("rebar")
        if (b != null && b.optInt("laid") > 0) {
            val kg = b.optJSONObject("kg") ?: JSONObject()
            val more = b.optInt("created") - b.optInt("deleted")
            out += EditOutcome.Line(s(R.string.joint_laps, AppLanguage.formatNumber(more.toDouble(), 0), AppLanguage.formatNumber(kg.optDouble("after", 0.0), 1), AppLanguage.formatNumber(kg.optDouble("before", 0.0), 1)))
        } else {
            out += EditOutcome.Line(say.word(R.string.joint_whole))
        }
        val found = VersionChanges.objects(reply.optJSONObject("checks")?.optJSONObject("rebar_check")?.optJSONArray("new"))
        if (found.isNotEmpty()) out += EditOutcome.Line(s(R.string.cc_findings, AppLanguage.formatNumber(found.size.toDouble(), 0)), heading = true)
        for (f in found.take(MOST)) BarFindings.finding(f, say).let { out += EditOutcome.Line(listOf(it.place, it.text).filter { t -> t.isNotEmpty() }.joinToString(". "), guids = VersionChanges.strings(f.optJSONArray("guids"))) }
        out += EditOutcome.Line(say.word(R.string.joint_agree))
        lines = out
        hurts = found.isNotEmpty()
    }

    private fun reason(why: JSONObject): String {
        val o = why.optJSONObject("details") ?: JSONObject()
        val name = listOf("beam", "footing", "joint").firstNotNullOfOrNull { VersionChanges.text(o, it) }.orEmpty()
        val id = WHY[why.optString("reason")] ?: return why.optString("reason")
        return if (id in NAMED) s(id, Pours.jointName(name, say)) else say.word(id)
    }

    companion object {
        private const val MOST = 12
        private val WHY = mapOf(
            "joint_in_beam" to R.string.joint_w_beam, "joint_along_beam" to R.string.joint_w_along, "joint_near_support" to R.string.joint_w_support, "joint_in_footing" to R.string.joint_w_footing,
            "joint_near_joint" to R.string.joint_w_near, "joint_long_side" to R.string.joint_w_side, "joint_beside" to R.string.joint_w_beside,
        )
        private val NAMED = setOf(R.string.joint_w_beam, R.string.joint_w_along, R.string.joint_w_footing, R.string.joint_w_near)
    }
}

/** The pours of a model on the 3D screen, and the joints between them: tried first, then set, turned round and taken out. */
class PourScreen(private val host: ModelQuestions.Host) {
    private val screen get() = host.screen
    private val say: Say = { id, args -> screen.getString(id, *args) }
    private fun prefs() = screen.applicationContext.getSharedPreferences("view_options", Context.MODE_PRIVATE)
    private val waste get() = prefs().getFloat(WASTE, 5f).toDouble()

    fun ask() = host.read("pours", { put("waste", waste).put("max_reply_bytes", 0) }) { r ->
        val p = Pours(r, say)
        if (p.empty) host.say(screen.getString(R.string.pour_none)) else show(p)
    }

    private fun show(p: Pours) {
        val lines = p.lines()
        AlertDialog.Builder(screen)
            .setTitle(R.string.pour_title)
            .setAdapter(CadUi.dialogItems(screen, lines.map { CadUi.headed(it.text, it.heading) })) { _, i ->
                val line = lines[i]
                when {
                    line.joint != null -> joint(line, line.joint)
                    line.guids.isEmpty() -> show(p)
                    else -> host.lightUp(line.guids, line.text)
                }
            }
            .setPositiveButton(R.string.pour_paint) { _, _ -> host.paint("pour") }
            .setNeutralButton(if (p.stale) "\u26A0 " + screen.getString(R.string.st_more) else screen.getString(R.string.st_more)) { _, _ -> more(p) }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun more(p: Pours) {
        val rows = listOf(
            screen.getString(R.string.pour_waste) + ": " + AppLanguage.formatNumber(waste, 1, minDecimals = 0) to { askWaste() },
            screen.getString(if (p.stale) R.string.pour_stale else R.string.pour_write) to { host.change(screen.getString(R.string.pour_written)) { it.edit(null, "write_pours") } },
        )
        AlertDialog.Builder(screen)
            .setTitle(R.string.pour_title)
            .setAdapter(CadUi.dialogItems(screen, rows.map { it.first })) { _, i -> rows[i].second() }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun askWaste() = host.ask(screen.getString(R.string.pour_title), listOf(FormField(WASTE, screen.getString(R.string.pour_waste), FormField.Kind.NUMBER, EditForm.fmt(waste))), screen.getString(R.string.ed_apply)) { p ->
        val x = p.optDouble(WASTE, 5.0)
        if (x !in 0.0..100.0) return@ask host.say(screen.getString(R.string.ed_bad_number, screen.getString(R.string.pour_waste)))
        prefs().edit().putFloat(WASTE, x.toFloat()).apply()
        ask()
    }

    /** What there is to do with a joint. */
    private fun joint(line: Pours.Line, j: JSONObject) {
        val guid = j.optString("guid")
        val title = Pours.jointName(j.optString("name"), say)
        val rows = listOf(
            screen.getString(R.string.joint_show) to { host.lightUp(line.guids, line.text) },
            screen.getString(R.string.joint_swap) to { host.change(screen.getString(R.string.joint_swap)) { it.edit(guid, "swap_joint") } },
            screen.getString(R.string.ed_delete) to { host.change(screen.getString(R.string.ed_delete)) { it.edit(guid, "delete") } },
        )
        AlertDialog.Builder(screen)
            .setTitle(title)
            .setAdapter(CadUi.dialogItems(screen, rows.map { it.first })) { _, i -> rows[i].second() }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** A joint through [guid] at [x], [y] in the coordinates of the model; [flat]: a slab, which it can go through two ways. */
    fun askJoint(guid: String, x: Double, y: Double, flat: Boolean, had: JSONObject = JSONObject()) {
        val fields = listOfNotNull(
            FormField("at", screen.getString(R.string.joint_place), FormField.Kind.POINT, "${EditForm.fmt(Math.rint(x * 1000) / 1000)}, ${EditForm.fmt(Math.rint(y * 1000) / 1000)}"),
            if (flat) FormField(WAY, screen.getString(R.string.joint_way), FormField.Kind.CHOICE, if (had.optBoolean("turn")) ALONG else ACROSS, listOf(ACROSS, ALONG), listOf(screen.getString(R.string.joint_across), screen.getString(R.string.joint_along))) else null,
            FormField("other_first", screen.getString(R.string.joint_swap), FormField.Kind.FLAG, had.optBoolean("other_first").toString()),
        )
        host.ask(screen.getString(R.string.joint_add), fields, screen.getString(R.string.cc_try)) { p ->
            val at = p.optJSONArray("at") ?: JSONArray().put(x).put(y)
            val q = JSONObject().put("at", JSONArray().put(at.optDouble(0)).put(at.optDouble(1)))
            if (p.optString(WAY) == ALONG) q.put("turn", true)
            if (p.optBoolean("other_first")) q.put("other_first", true)
            attempt(guid, q) { askJoint(guid, at.optDouble(0), at.optDouble(1), flat, q) }
        }
    }

    private fun attempt(guid: String, params: JSONObject, again: () -> Unit) {
        host.read("edit", {
            put("target", guid).put("action", "add_joint").put("params", params).put("dry_run", true)
            put("validate", false).put("check", JSONArray().put("rebar_check")).put("max_reply_bytes", 0)
        }, busy = screen.getString(R.string.cc_trying)) { reply -> show(JointOutcome(reply, say), again) { host.change(screen.getString(R.string.joint_add)) { it.edit(guid, "add_joint", params) } } }
    }

    private fun show(o: JointOutcome, again: () -> Unit, apply: () -> Unit) {
        AlertDialog.Builder(screen)
            .setTitle((if (o.hurts) "\u26A0 " else "") + screen.getString(R.string.joint_add))
            .setAdapter(CadUi.dialogItems(screen, o.lines.map { CadUi.headed(it.text, it.heading) })) { _, i -> if (o.lines[i].guids.isEmpty()) show(o, again, apply) else host.lightUp(o.lines[i].guids, o.lines[i].text) }
            .setPositiveButton(R.string.ed_apply) { _, _ -> apply() }
            .setNeutralButton(R.string.cc_again) { _, _ -> again() }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    companion object {
        private const val WASTE = "pour_waste"
        private const val WAY = "way"
        private const val ACROSS = "across"
        private const val ALONG = "along"

        /** What a joint can go through, and which of them lie flat. */
        val FLAT = setOf("IfcSlab", "IfcRoof", "IfcFooting")
        val JOINTED = FLAT + setOf("IfcBeam", "IfcMember", "IfcWall", "IfcWallStandardCase")
    }
}
