// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject

/**
 * The sizes of a slab, a footing, a column or a beam, their concrete, and openings in what lies. Every edit is tried first and
 * its outcome is read before it is made: what moves, how much concrete and steel there will be, which neighbours it runs into.
 */
class ConcreteScreen(private val host: ModelQuestions.Host) {
    private val screen get() = host.screen
    private val say: Say = { id, args -> screen.getString(id, *args) }

    private fun field(key: String, label: String, value: Double?) = FormField(key, label, FormField.Kind.NUMBER, value?.let { EditForm.fmt(Math.rint(it * 1e4) / 10) }.orEmpty())

    // ---- the sizes

    fun askSizes(guid: String) = host.read("element_sizes", { put("guid", guid) }) { s ->
        val sizes = VersionChanges.objects(s.optJSONArray("sizes"))
        if (sizes.isEmpty()) return@read host.say(DrawingEditor.message(ApiReply.refusal(s.optJSONObject("no_size"))))
        form(guid, s, sizes, JSONObject())
    }

    private fun form(guid: String, s: JSONObject, sizes: List<JSONObject>, had: JSONObject) {
        val kind = s.optString("kind")
        val round = s.optBoolean("round")
        val keeps = VersionChanges.strings(s.optJSONArray("keep"))
        val fields = ArrayList<FormField>()
        for (z in sizes) {
            val name = z.optString("name")
            fields += field(name, screen.getString(R.string.cc_mm, screen.getString(EditOutcome.sizeWord(name, kind, round))), if (had.has(name)) had.optDouble(name) else z.optDouble("value"))
        }
        if (keeps.isNotEmpty()) fields += FormField("keep", screen.getString(R.string.cc_keep), FormField.Kind.CHOICE, had.optString("keep", keeps[0]), keeps, keeps.map { screen.getString(KEEP[it] ?: R.string.cc_keep_axis) })
        who(s.optJSONObject("such"), had, s.optInt("alike"))?.let { fields += it }
        // what stands beside a column does not end at it
        if (kind != "column" && kind != "pile") fields += FormField("follow", screen.getString(R.string.cc_follow), FormField.Kind.FLAG, (had.optString("neighbours") == "follow").toString())
        val title = screen.getString(R.string.cc_sizes) + ": " + (VersionChanges.text(s, "name") ?: s.optString("class"))
        host.ask(title, fields, screen.getString(R.string.cc_try)) { p ->
            val q = JSONObject()
            for (z in sizes) {
                val name = z.optString("name")
                if (p.has(name)) q.put(name, p.optDouble(name) / 1000.0)
            }
            if (p.has("keep")) q.put("keep", p.optString("keep"))
            if (p.has("who")) q.put("all", if (p.optString("who") == ALIKE) ALIKE else p.optString("who") == ALL)
            if (p.optBoolean("follow")) q.put("neighbours", "follow")
            attempt(guid, "resize", q, kind, round) { form(guid, s, sizes, q) }
        }
    }

    /** Whether the others that have it from the same place change too; nothing to ask when there are none. */
    private fun who(such: JSONObject?, had: JSONObject, alike: Int = 0): FormField? {
        val n = such?.optInt("count") ?: 0
        val ways = listOfNotNull(
            if (n > 0) ALL to screen.getString(R.string.cc_who_all, n) else null,
            ONE to screen.getString(R.string.cc_who_one),
            // of one size, though each has it from a place of its own
            if (alike > n) ALIKE to screen.getString(R.string.cc_who_alike, alike) else null,
        )
        if (ways.size < 2) return null
        val now = when (had.opt("all")) { ALIKE -> ALIKE; false -> ONE; else -> ways[0].first }
        return FormField("who", screen.getString(R.string.cc_who), FormField.Kind.CHOICE, now, ways.map { it.first }, ways.map { it.second })
    }

    // ---- the concrete

    fun askConcrete(guid: String) = host.read("element_sizes", { put("guid", guid) }) { s ->
        val c = s.optJSONObject("concrete") ?: JSONObject()
        c.optJSONObject("no_concrete")?.let { return@read host.say(DrawingEditor.message(ApiReply.refusal(it))) }
        val (name, now) = VersionChanges.text(c, "name").orEmpty() to VersionChanges.text(c, "class").orEmpty()
        concreteForm(guid, s, c, name, now, JSONObject())
    }

    private fun concreteForm(guid: String, s: JSONObject, c: JSONObject, name: String, now: String, had: JSONObject) {
        val classes = if (now.isEmpty() || now in CLASSES) CLASSES else listOf(now) + CLASSES
        val fields = listOfNotNull(
            FormField("class", screen.getString(R.string.cc_class), FormField.Kind.CHOICE, had.optString("class", now.ifEmpty { "B25" }), classes),
            FormField("name", screen.getString(R.string.cc_name), FormField.Kind.TEXT, had.optString("name", name)),
            who(c.optJSONObject("such"), had),
        )
        host.ask(screen.getString(R.string.cc_concrete), fields, screen.getString(R.string.cc_try)) { p ->
            val q = JSONObject().put("class", p.optString("class"))
            // a name that is left as it is goes with the class, where the class stands in it
            p.optString("name").trim().takeIf { it.isNotEmpty() && it != name }?.let { q.put("name", it) }
            if (p.has("who")) q.put("all", p.optString("who") == ALL)
            attempt(guid, "set_concrete", q, s.optString("kind"), false) { concreteForm(guid, s, c, name, now, q) }
        }
    }

    // ---- openings in what lies

    /** The openings of a slab, when it has some, or at once the place of a new one, which [place] asks for on the screen. */
    fun askOpenings(guid: String, place: () -> Unit) = host.read("element_sizes", { put("guid", guid) }) { s ->
        val all = VersionChanges.objects(s.optJSONArray("openings"))
        if (all.isEmpty()) return@read place()
        val rows = listOf(screen.getString(R.string.cc_new_opening)) + all.map { row(it) }
        AlertDialog.Builder(screen)
            .setTitle(R.string.cc_openings_title)
            .setAdapter(CadUi.dialogItems(screen, rows)) { _, i -> if (i == 0) place() else one(all[i - 1], rows[i]) }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun mm(x: Double) = AppLanguage.formatNumber(x * 1000.0, 0)

    private fun row(o: JSONObject): String {
        val size = if (o.has("diameter")) "Ø${mm(o.optDouble("diameter"))}" else if (o.has("width")) "${mm(o.optDouble("width"))} × ${mm(o.optDouble("length"))}" else VersionChanges.text(o, "name").orEmpty()
        val at = o.optJSONArray("center")?.let { " (${AppLanguage.formatNumber(it.optDouble(0), 2)}; ${AppLanguage.formatNumber(it.optDouble(1), 2)})" }.orEmpty()
        return size + at + if (o.optBoolean("auto")) ", " + screen.getString(R.string.cc_opening_auto) else ""
    }

    private fun one(o: JSONObject, title: String) {
        val guid = o.optString("guid")
        // what a stair or a pipe has cut goes with it
        if (o.optBoolean("auto")) return host.say(screen.getString(R.string.cc_opening_auto_why))
        val round = o.has("diameter")
        val c = o.optJSONArray("center") ?: JSONArray().put(0.0).put(0.0)
        val dialog = AlertDialog.Builder(screen)
            .setTitle(title)
            .setNegativeButton(R.string.s0134, null)
            .setNeutralButton(R.string.ed_delete) { _, _ -> host.change(screen.getString(R.string.ed_delete)) { it.edit(guid, "delete") } }
        if (!round && !o.has("width")) return dialog.show().let {}
        dialog.setPositiveButton(R.string.cc_edit) { _, _ ->
            val fields = (if (round) listOf("diameter") else listOf("width", "length")).map { field(it, screen.getString(R.string.cc_mm, screen.getString(OPENING[it]!!)), o.optDouble(it)) } +
                FormField("center", screen.getString(R.string.cc_center), FormField.Kind.POINT, "${EditForm.fmt(c.optDouble(0))}, ${EditForm.fmt(c.optDouble(1))}")
            host.ask(title, fields, screen.getString(R.string.ed_apply)) { p ->
                val q = JSONObject()
                for (k in OPENING.keys) if (p.has(k) && Math.abs(p.optDouble(k) / 1000.0 - o.optDouble(k)) > 1e-6) q.put(k, p.optDouble(k) / 1000.0)
                val to = p.optJSONArray("center") ?: c
                val (dx, dy) = (to.optDouble(0) - c.optDouble(0)) to (to.optDouble(1) - c.optDouble(1))
                val edits = JSONArray()
                if (q.length() > 0) edits.put(JSONObject().put("target", guid).put("action", "resize_opening").put("params", q))
                if (Math.abs(dx) + Math.abs(dy) > 1e-6) edits.put(JSONObject().put("target", guid).put("action", "move").put("params", JSONObject().put("dx", dx).put("dy", dy).put("dz", 0.0)))
                if (edits.length() > 0) host.change(screen.getString(R.string.cc_a_opening)) { it.batch(edits) }
            }
        }
        dialog.show()
    }

    /** An opening with its middle at [x], [y], in the coordinates of the model. */
    fun askOpening(guid: String, x: Double, y: Double, had: JSONObject = JSONObject()) {
        fun was(key: String, or: Double?) = if (had.has(key)) had.optDouble(key) else or
        val fields = listOf(
            FormField("center", screen.getString(R.string.cc_center), FormField.Kind.POINT, "${EditForm.fmt(Math.rint(x * 1000) / 1000)}, ${EditForm.fmt(Math.rint(y * 1000) / 1000)}"),
            FormField("round", screen.getString(R.string.cc_round), FormField.Kind.FLAG, had.has("diameter").toString()),
            field("width", screen.getString(R.string.cc_mm, screen.getString(R.string.cc_opening_width)), was("diameter", was("width", 0.6))),
            field("length", screen.getString(R.string.cc_mm, screen.getString(R.string.cc_opening_length)), was("length", 0.4)),
            FormField("angle", screen.getString(R.string.cc_angle), FormField.Kind.NUMBER, EditForm.fmt(had.optDouble("angle", 0.0))),
            field("recess", screen.getString(R.string.cc_recess), was("recess", null)),
        )
        host.ask(screen.getString(R.string.cc_new_opening), fields, screen.getString(R.string.cc_try)) { p ->
            val at = p.optJSONArray("center") ?: JSONArray().put(x).put(y)
            val q = JSONObject().put("center", JSONArray().put(at.optDouble(0)).put(at.optDouble(1)))
            if (p.optBoolean("round")) q.put("diameter", p.optDouble("width") / 1000.0)
            else q.put("width", p.optDouble("width") / 1000.0).put("length", p.optDouble("length") / 1000.0).put("angle", p.optDouble("angle", 0.0))
            if (p.has("recess")) q.put("recess", p.optDouble("recess") / 1000.0)
            attempt(guid, "add_opening", q, "slab", false) { askOpening(guid, at.optDouble(0), at.optDouble(1), q) }
        }
    }

    // ---- tried first

    private fun attempt(guid: String, action: String, params: JSONObject, kind: String, round: Boolean, again: () -> Unit) {
        val label = screen.getString(LABELS[action]!!)
        host.say(screen.getString(R.string.cc_trying))
        host.read("edit", {
            put("target", guid).put("action", action).put("params", params).put("dry_run", true)
            put("validate", false).put("check", JSONArray().put("model_check").put("rebar_check")).put("max_reply_bytes", 0)
        }) { reply -> show(label, EditOutcome(reply, kind, round, say), again) { host.change(label) { it.edit(guid, action, params) } } }
    }

    private fun show(title: String, o: EditOutcome, again: () -> Unit, apply: () -> Unit) {
        AlertDialog.Builder(screen)
            .setTitle((if (o.hurts) "\u26A0 " else "") + title)
            // a touch of a neighbour shows it; nothing has been changed yet
            .setAdapter(CadUi.dialogItems(screen, o.lines.map { CadUi.headed(it.text, it.heading) })) { _, i -> if (o.lines[i].guids.isEmpty()) show(title, o, again, apply) else host.lightUp(o.lines[i].guids, o.lines[i].text) }
            .setPositiveButton(R.string.ed_apply) { _, _ -> apply() }
            .setNeutralButton(R.string.cc_again) { _, _ -> again() }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    companion object {
        private const val ALL = "all"
        private const val ONE = "one"
        private const val ALIKE = "alike"

        /** What has a size that is set here, and what has a concrete. */
        val SIZED = setOf("IfcSlab", "IfcColumn", "IfcBeam", "IfcFooting", "IfcPile", "IfcMember", "IfcPlate")
        val CAST = SIZED + setOf("IfcWall", "IfcWallStandardCase", "IfcRoof", "IfcStair", "IfcStairFlight")

        /** What lies, and is cut from above and not from its side. */
        val FLAT = setOf("IfcSlab", "IfcFooting", "IfcPlate", "IfcRoof")

        private val LABELS = mapOf("resize" to R.string.cc_sizes, "set_concrete" to R.string.cc_concrete, "add_opening" to R.string.cc_new_opening)
        private val OPENING = linkedMapOf("width" to R.string.cc_opening_width, "length" to R.string.cc_opening_length, "diameter" to R.string.cc_diameter)
        private val KEEP = mapOf(
            "top" to R.string.cc_keep_top, "bottom" to R.string.cc_keep_bottom, "middle" to R.string.cc_keep_middle, "axis" to R.string.cc_keep_axis,
            "x-" to R.string.cc_keep_x_low, "x+" to R.string.cc_keep_x_high, "y-" to R.string.cc_keep_y_low, "y+" to R.string.cc_keep_y_high,
        )

        /** The classes of SP 63, then those of EN 1992. */
        val CLASSES = listOf("B15", "B20", "B25", "B30", "B35", "B40", "B45", "B50", "B55", "B60", "C12/15", "C16/20", "C20/25", "C25/30", "C30/37", "C35/45", "C40/50", "C45/55", "C50/60")
    }
}
