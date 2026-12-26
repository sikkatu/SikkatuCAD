// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject

/** What a plate or a bolt that was tried in the concrete comes to: where it stands, how deep it goes, what the bars do. */
class EmbedOutcome(reply: JSONObject, private val say: Say) {
    val lines: List<EditOutcome.Line>
    val hurts: Boolean

    private fun s(id: Int, vararg a: Any): String = say(id, arrayOf(*a))

    init {
        val out = ArrayList<EditOutcome.Line>()
        fun metres(x: Double) = AppLanguage.formatNumber(x, 2)
        fun mm(x: Double) = AppLanguage.formatNumber(x * 1000.0, 0)
        val e = reply.optJSONObject("embed") ?: JSONObject()
        val at = e.optJSONArray("at") ?: JSONArray()
        out += EditOutcome.Line(s(R.string.embed_stands, metres(at.optDouble(0, 0.0)), metres(at.optDouble(1, 0.0)), AppLanguage.formatNumber(at.optDouble(2, 0.0), 3)))
        val edges = listOf("left", "right", "down", "up").map { metres(e.optDouble(it, 0.0)) }.toTypedArray<Any>()
        // on a face that lies there is no up and down
        val lies = Math.abs(e.optJSONArray("looks")?.optDouble(2, 0.0) ?: 0.0) > 0.7
        out += EditOutcome.Line(s(if (lies) R.string.embed_edges_flat else R.string.embed_edges, *edges))
        // a whole centimetre is no news
        e.optDouble("moved", 0.0).takeIf { it > 0.0145 }?.let { out += EditOutcome.Line(s(R.string.embed_moved, mm(it))) }
        val length = mm(e.optDouble("length", 0.0))
        out += EditOutcome.Line(s(ENDS[e.optString("end")] ?: R.string.embed_plain, length, mm(e.optDouble("concrete", 0.0) - e.optDouble("deep", 0.0)), AppLanguage.formatNumber(e.optDouble("mass", 0.0), 2)))
        val aside = reply.optJSONObject("bars_aside")
        aside?.optInt("moved")?.takeIf { it > 0 }?.let { out += EditOutcome.Line(s(R.string.embed_aside, AppLanguage.formatNumber(it.toDouble(), 0))) }
        val met = !e.optBoolean("clear", true) || (aside?.optInt("stuck") ?: 0) > 0
        if (met) out += EditOutcome.Line("\u26A0 " + say.word(R.string.embed_in_way))
        val found = VersionChanges.objects(reply.optJSONObject("checks")?.optJSONObject("rebar_check")?.optJSONArray("new"))
        if (found.isNotEmpty()) out += EditOutcome.Line(s(R.string.cc_findings, AppLanguage.formatNumber(found.size.toDouble(), 0)), heading = true)
        for (f in found.take(MOST)) BarFindings.finding(f, say).let { out += EditOutcome.Line(listOf(it.place, it.text).filter { t -> t.isNotEmpty() }.joinToString(". "), guids = it.guids) }
        out += EditOutcome.Line(say.word(R.string.embed_strength))
        lines = out
        hurts = met || found.isNotEmpty()
    }

    private companion object {
        const val MOST = 12
        val ENDS = mapOf("plain" to R.string.embed_plain, "plate" to R.string.embed_plate, "bent" to R.string.embed_bent)
    }
}

/** A plate with anchors or a bolt that is cast into concrete: a touch says where, it is tried first and then set. */
class EmbedScreen(private val host: ModelQuestions.Host) {
    private val screen get() = host.screen
    private val say: Say = { id, args -> screen.getString(id, *args) }

    /**
     * Tries the ready part [params] in [guid] at [point] (in the coordinates of the model), on the face that looks along
     * [normal]. [goes]: it can be there, the finger is free again (why it cannot is told while the finger still asks);
     * [again]: another place is wanted.
     */
    fun attempt(label: String, params: JSONObject, guid: String, point: DoubleArray, normal: DoubleArray, goes: () -> Unit, again: () -> Unit) {
        val p = JSONObject(params.toString()).put("host", guid).put("at", JSONArray(point.map { Math.rint(it * 10000) / 10000 })).put("face", JSONArray(normal.toList()))
        host.say(screen.getString(R.string.cc_trying))
        host.read("edit", {
            put("action", "add_preset").put("params", p).put("dry_run", true)
            put("validate", false).put("check", JSONArray().put("rebar_check")).put("max_reply_bytes", 0)
        }) { reply ->
            goes()
            show(label, EmbedOutcome(reply, say), again) { host.change(label) { it.edit(null, "add_preset", p) } }
        }
    }

    private fun show(label: String, o: EmbedOutcome, again: () -> Unit, apply: () -> Unit) {
        AlertDialog.Builder(screen)
            .setTitle((if (o.hurts) "\u26A0 " else "") + label)
            .setAdapter(CadUi.dialogItems(screen, o.lines.map { CadUi.headed(it.text, it.heading) })) { _, i -> if (o.lines[i].guids.isEmpty()) show(label, o, again, apply) else host.lightUp(o.lines[i].guids, o.lines[i].text) }
            .setPositiveButton(R.string.ed_apply) { _, _ -> apply() }
            .setNeutralButton(R.string.embed_elsewhere) { _, _ -> again() }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    companion object {
        /** What a part can be cast into. */
        const val CONCRETE = "IfcSlab + IfcFooting + IfcColumn + IfcBeam + IfcMember + IfcWall + IfcPile + IfcStairFlight + IfcRampFlight"
    }
}
