// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import androidx.appcompat.app.AlertDialog
import java.io.OutputStream
import org.json.JSONArray

/** The schedule of the reinforcement on the 3D screen: a line lights up its bars, the rest is saved or asked for from here. */
class SteelScreen(private val host: ModelQuestions.Host, private val model: String, private val save: (extension: String, ending: String, write: (OutputStream) -> Unit) -> Unit) {
    private val screen get() = host.screen
    private val say: Say = { id, args -> screen.getString(id, *args) }
    private fun prefs() = screen.applicationContext.getSharedPreferences("view_options", Context.MODE_PRIVATE)
    /** The lengths that the shops here sell, as the person wrote them: one, or several; null: those of the calculation, or the usual one. */
    private val stock get() = prefs().getString(STOCK, null)?.let { lengths(it) }?.let { JSONArray(it) }
    private val spare get() = prefs().getFloat(SPARE, 5f).toDouble()

    fun ask() {
        host.read("rebar_schedule", { put("stock", stock).put("spare", spare).put("max_reply_bytes", 0) }, busy = screen.getString(R.string.st_busy)) { show(SteelSchedule(it, say)) }
    }

    private fun show(s: SteelSchedule) {
        val lines = s.lines()
        AlertDialog.Builder(screen)
            .setTitle(R.string.st_title)
            .setAdapter(CadUi.dialogItems(screen, lines.map { CadUi.headed(it.text, it.heading) })) { _, i -> if (lines[i].guids.isEmpty()) show(s) else host.showBars(lines[i].guids, null, lines[i].text) }
            .setPositiveButton(R.string.st_save) { _, _ -> chooseFormat(s) }
            .setNeutralButton(R.string.st_more) { _, _ -> more(s) }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** A table in the open format or that of Excel, a sheet for a drawing, a file for a bending machine. */
    private fun chooseFormat(s: SteelSchedule) {
        val names = listOf(R.string.takeoff_format_ods, R.string.takeoff_format_xlsx, R.string.st_format_dxf, R.string.st_format_bvbs).map { screen.getString(it) }
        AlertDialog.Builder(screen)
            .setTitle(R.string.st_save)
            .setAdapter(CadUi.dialogItems(screen, names)) { _, i ->
                when (val format = Table.Format.entries.getOrNull(i)) {
                    null -> if (i == 2) saveText("dxf", "dxf", "_rebar.dxf") else saveText("bvbs", "abs", "_rebar.abs")
                    else -> save(format.extension, "_rebar.${format.extension}") { format.write(s.sheets(model), it) }
                }
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun saveText(format: String, extension: String, ending: String) = host.read("rebar_schedule", {
        put("format", format).put("stock", stock).put("spare", spare).put("lang", AppLanguage.current).put("title", model).put("max_reply_bytes", 0)
    }) { r ->
        val left = r.optJSONArray("left_out")
        if (left != null && left.length() > 0) host.say(screen.getString(R.string.st_left_out, List(left.length()) { left.optString(it) }.joinToString()))
        save(extension, ending) { it.write(r.optString("text").toByteArray(Charsets.UTF_8)) }
    }

    private fun more(s: SteelSchedule) {
        val rows = listOfNotNull(
            screen.getString(R.string.st_stock) to { askStock(s) },
            if (s.numbered) null else screen.getString(R.string.st_number) to { host.change(screen.getString(R.string.st_number_short)) { it.edit(null, "number_rebar") } },
            screen.getString(R.string.st_since) to { since() },
        )
        AlertDialog.Builder(screen)
            .setTitle(R.string.st_title)
            .setAdapter(CadUi.dialogItems(screen, rows.map { it.first })) { _, i -> rows[i].second() }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun askStock(s: SteelSchedule) = host.ask(
        screen.getString(R.string.st_stock),
        listOf(
            FormField(STOCK, screen.getString(R.string.st_f_stock), FormField.Kind.TEXT, s.stock.joinToString("; ") { EditForm.fmt(it) }),
            FormField(SPARE, screen.getString(R.string.st_f_spare), FormField.Kind.NUMBER, EditForm.fmt(spare)),
        ),
        screen.getString(R.string.ed_apply),
    ) { p ->
        val (l, more) = p.optString(STOCK) to p.optDouble(SPARE, 5.0)
        if (lengths(l) == null || more !in 0.0..100.0) return@ask host.say(screen.getString(R.string.ed_bad_number, screen.getString(if (lengths(l) == null) R.string.st_f_stock else R.string.st_f_spare)))
        prefs().edit().putFloat(SPARE, more.toFloat()).apply()
        // what stood there already is no choice of the person: the next house may have others
        if (lengths(l) != s.stock) prefs().edit().putString(STOCK, l.trim()).apply()
        ask()
    }

    /** The schedule against that of the file as it was saved last. */
    private fun since() = host.read("rebar_schedule", { put("with", org.json.JSONObject().put("saved", true)).put("stock", stock).put("spare", spare).put("max_reply_bytes", 0) }) { r ->
        val lines = SteelSchedule(r, say).changes()
        val dialog = AlertDialog.Builder(screen).setTitle(R.string.st_since).setNegativeButton(R.string.s0134, null)
        if (lines.isEmpty()) dialog.setMessage(R.string.st_since_none) else dialog.setAdapter(CadUi.dialogItems(screen, lines.map { CadUi.headed(it.text, it.heading) }), null)
        dialog.show()
    }

    companion object {
        /** `11,7` is one length, `10; 12` are two; null for what is none. */
        fun lengths(text: String): List<Double>? = text.trim().split(';', '/', ' ', '\n').filter { it.isNotBlank() }.map { it.trim().replace(',', '.').toDoubleOrNull()?.takeIf { m -> m in 1.0..100.0 } ?: return null }
            .distinct().sorted().takeIf { it.size in 1..6 }

        private const val STOCK = "rebar_stocks"
        private const val SPARE = "rebar_spare"
    }
}
