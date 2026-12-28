// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import org.json.JSONArray
import org.json.JSONObject

/**
 * Questions to the model that are answered with a list: what is wrong with the networks, how long the sun shines into the
 * windows, which ways a run can take. A line of the list lights its elements up in the model.
 */
class ModelQuestions(private val host: Host) {
    /** What the questions ask of the 3D screen. */
    interface Host {
        val screen: Activity

        /**
         * [then] gets the reply of a read operation on the screen; why there is none is told by the screen itself. [busy] is
         * said while it runs, and goes with the reply.
         */
        fun read(op: String, build: JSONObject.() -> Unit, busy: String? = null, then: (JSONObject) -> Unit)
        fun lightUp(guids: List<String>, message: String)
        fun say(text: String)
        fun ask(title: String, fields: List<FormField>, ok: String, onOk: (JSONObject) -> Unit)
        fun change(label: String, what: (IfcEditor) -> Result<JSONObject>)
        fun storeys(then: (List<IfcEditor.Storey>) -> Unit)

        /** These bars in colours, all else pale, seen from near by [at] (in the coordinates of the model). */
        fun showBars(guids: List<String>, at: DoubleArray?, message: String)

        /** The model in colours by [what], as `color_by` has it. */
        fun paint(what: String)

        /** Keeps [notes] beside the model, as `add_note` takes them, and says how many. */
        fun notes(notes: List<JSONObject>)

        /**
         * The model in the colours of a request ([colours]: `color_by`, `filter`, `highlight` as `paint` has them), seen so
         * that [box] (the least and the largest corner in the coordinates of the model) fills the screen; null: as usual again. [then]: the card and the
         * shapes that belong to it, once what was lit up before is out of the way.
         */
        fun look(colours: JSONObject?, box: List<DoubleArray>?, then: () -> Unit = {})

        /** The screen of a note that is there already. */
        fun openNote(guid: String)

        /** The card at the bottom, and the shapes over the model (in the coordinates of the model); null: they go. */
        fun card(title: String, hint: String, steps: List<LivePanel.Step>, apply: String, onCancel: () -> Unit = {}, onApply: () -> Unit)
        fun shape(path: List<DoubleArray>?, width: Double, height: Double)
        fun endCard()
    }

    private fun say(@StringRes id: Int, vararg args: Any): String = host.screen.getString(id, *args)

    // ---- the networks

    fun askNetworks() = host.read("mep_check", {}) { reply ->
        val f = MepFindings.of(reply)
        if (f.groups.isEmpty()) {
            host.lightUp(emptyList(), say(R.string.ifc_check_clean))
            return@read
        }
        val rows = f.groups.map { (if (it.error) "\u26A0 " else "") + "${say(it.label)}: ${it.count}" }
        val dialog = AlertDialog.Builder(host.screen)
            .setTitle(R.string.ifc_mep_check)
            .setAdapter(CadUi.dialogItems(host.screen, rows)) { _, i -> host.lightUp(f.groups[i].guids, rows[i]) }
            .setPositiveButton(R.string.mep_all) { _, _ -> host.lightUp(f.groups.flatMap { it.guids }.distinct(), rows.joinToString("\n")) }
            .setNegativeButton(R.string.s0134, null)
        if (f.tees.length() > 0) dialog.setNeutralButton(say(R.string.mep_tees, f.tees.length())) { _, _ -> host.change(say(R.string.mep_tees_title)) { it.batch(f.tees) } }
        dialog.show()
    }

    // ---- the sun

    /** [window]: only that one. */
    fun askSun(window: String?) = host.storeys { askSun(window, it) }

    private fun askSun(window: String?, floors: List<IfcEditor.Storey>) {
        val today = SimpleDateFormat("yyyy-MM-dd", Locale.US).format(Date())
        val fields = listOfNotNull(
            FormField("date", say(R.string.sun_date), FormField.Kind.TEXT, today),
            storeyField(floors).takeIf { window == null && floors.size > 1 },
            FormField("lat", say(R.string.sun_lat), FormField.Kind.NUMBER),
            FormField("lon", say(R.string.sun_lon), FormField.Kind.NUMBER),
        )
        host.ask(say(R.string.sun_title), fields, say(R.string.ed_apply)) { p ->
            host.read("sun", {
                put("date", p.optString("date").trim())
                window?.let { put("guid", it) }
                p.optString("storey").takeIf { it.isNotEmpty() }?.let { put("storey", it) }
                for (key in listOf("lat", "lon")) if (p.has(key)) put(key, p.getDouble(key))
            }) { showSun(SunHours.of(it)) }
        }
    }

    private fun showSun(sun: SunHours) {
        val rows = sun.windows.map { w ->
            val name = w.name.ifBlank { say(R.string.sun_window) }
            if (w.spans.isEmpty()) say(R.string.sun_row_none, name) else say(R.string.sun_row, name, AppLanguage.formatNumber(w.hours, 1), w.spans.joinToString())
        }
        val dialog = AlertDialog.Builder(host.screen)
            .setTitle(say(R.string.sun_day, sun.date, sun.sunrise, sun.sunset))
            .setNegativeButton(R.string.s0134, null)
        if (rows.isEmpty()) dialog.setMessage(R.string.sun_no_windows)
        else dialog.setAdapter(CadUi.dialogItems(host.screen, rows)) { _, i -> host.lightUp(listOf(sun.windows[i].guid), rows[i]) }
        dialog.show()
    }

    // ---- the way of a run

    /** Up to three ways for the run [params] (`from` or `from_element`) to the element [to]; the person takes one. */
    fun askWay(label: String, params: JSONObject, to: String) {
        val ask = JSONObject(params.toString()).put("to_element", to)
        host.read("find_route", { ask.keys().forEach { put(it, ask.get(it)) } }, busy = say(R.string.way_busy)) { reply ->
            val ways = RunWay.listOf(reply)
            if (ways.isNotEmpty()) showWay(label, ask, ways, 0)
        }
    }

    private fun showWay(label: String, ask: JSONObject, ways: List<RunWay>, at: Int) {
        val way = ways[at]
        val steps = ways.mapIndexed { i, w ->
            LivePanel.Step(say(R.string.way_is, say(w.word), LivePanel.format(w.length, 2), w.bends), w.word, if (i == at) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { showWay(label, ask, ways, i) }
        }
        val through = if (way.through.isEmpty()) say(R.string.way_free) else say(R.string.way_through, way.through.joinToString())
        host.card(label, (if (ways.size > 1) say(R.string.way_hint) + "\n" else "") + through, steps, say(R.string.way_lay)) {
            host.endCard()
            host.change(label) { it.edit(null, "add_run", JSONObject(ask.toString()).put("route", way.kind)) }
        }
        val (w, h) = sizeOf(ask)
        host.shape(way.path, w, h)
    }

    /** Whatever ways are shown, they go. */
    fun endWay() = host.endCard()

    fun storeyField(floors: List<IfcEditor.Storey>) =
        FormField("storey", say(R.string.ifc_f_storey), FormField.Kind.CHOICE, "", listOf("") + floors.map { it.guid }, listOf(say(R.string.plan_all)) + floors.map { it.name })

    companion object {
        /** How wide and how high a run of these [params] is, metres. */
        fun sizeOf(params: JSONObject): Pair<Double, Double> {
            val profile = params.optJSONObject("profile")
            profile?.optDouble("circle")?.takeIf { it.isFinite() }?.let { return it to it }
            profile?.optJSONArray("rect")?.takeIf { it.length() == 2 }?.let { return it.getDouble(0) to it.getDouble(1) }
            val d = params.optDouble("diameter", 0.05)
            return params.optDouble("width", d) to params.optDouble("height", d)
        }
    }
}
