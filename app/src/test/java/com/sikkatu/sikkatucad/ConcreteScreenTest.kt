// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface
import android.widget.EditText
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.shadows.ShadowDialog
import kotlin.concurrent.thread

/** The sizes and the concrete of a slab on the screen: asked, tried, read, made. */
class ConcreteScreenTest : ScreenTest() {

    private val dialog get() = (ShadowDialog.getLatestDialog() as? androidx.appcompat.app.AlertDialog)?.takeIf { it.isShowing }
    private fun boxes(): List<EditText> = dialog?.window?.let { views(it.decorView) }.orEmpty().filterIsInstance<EditText>()
    private fun rows(): List<String> = dialog?.listView?.adapter?.let { a -> List(a.count) { a.getItem(it).toString() } }.orEmpty()

    private fun Viewer3dActivity.ask(op: String, build: JSONObject.() -> Unit): JSONObject {
        var found = JSONObject()
        thread { found = model.read(op, build).getOrThrow() }.join()
        return found
    }

    private fun Viewer3dActivity.guid(name: String): String =
        ask("find") { put("selector", "IfcProduct").put("limit", 1000) }.getJSONArray("items").let { a -> List(a.length()) { a.getJSONObject(it) } }.first { it.optString("name") == name }.getString("guid")

    private fun Viewer3dActivity.touch(guid: String) {
        onPicked(privately<Viewer3dLoader.Loaded>("loaded").mesh.idOf(guid)!!)
        worked()
    }

    @Test
    fun aSlabGetsAnotherThicknessAfterItsOutcomeWasRead() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        val slab = screen.guid("Slab")
        val old = screen.ask("element_sizes") { put("guid", slab) }.getJSONArray("sizes").getJSONObject(0).getDouble("value")
        screen.touch(slab)
        press(screen, R.id.actionIfcEdit, R.string.cc_sizes)
        until("the sizes are asked; ${screen.banner}") { boxes().isNotEmpty() }
        assertEquals(EditForm.fmt(old * 1000), boxes().first().text.toString())
        boxes().first().setText(EditForm.fmt(old * 1000 + 50))
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the outcome is there: ${rows()}; ${screen.banner}") { rows().any { "Thickness: " in it } }
        assertFalse("it is not counting any more", screen.findViewById<android.view.View>(R.id.bannerText).isShown)
        assertTrue("${rows()}", rows().any { it.startsWith("Bars: ") } && rows().any { it.startsWith("Volume of concrete") } && rows().any { it.startsWith("Strength not checked") })
        assertFalse("nothing is done yet", screen.hasUnsavedEdits())
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the slab is thicker; ${screen.banner}") { screen.hasUnsavedEdits() }
        ready(screen)
        assertEquals(old + 0.05, screen.ask("element_sizes") { put("guid", slab) }.getJSONArray("sizes").getJSONObject(0).getDouble("value"), 1e-6)

        // its card says that nobody has reckoned it since, and whoever has can say so there
        fun card() = views(screen.findViewById<android.view.View>(R.id.propRows)).filterIsInstance<android.widget.TextView>().map { it.text.toString() }
        screen.touch(slab)
        until("the card tells of the strength: ${card()}") { card().any { it == "Checked after the last change" } }
        assertTrue("${card()}", card().let { it[it.indexOf("Checked after the last change") + 1] == "no" })
        thread { screen.model.edit(slab, "set_prop", JSONObject("""{"pset":"SKT_Strength","name":"Checked","value":true}""")).getOrThrow() }.join()
        assertTrue(screen.ask("quick_report") { put("guid", slab) }.isNull("strength"))
    }

    @Test
    fun anOpeningIsMadeByNumbersAndTakenAwayAgain() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        val slab = screen.guid("Slab")
        fun openings() = screen.ask("element_sizes") { put("guid", slab) }.getJSONArray("openings").length()
        val had = openings()
        screen.touch(slab)
        press(screen, R.id.actionIfcEdit, R.string.ifc_add_opening)
        if (had > 0) {
            until("its openings are listed") { rows().isNotEmpty() }
            dialog!!.listView.performItemClick(null, 0, 0)
        }
        until("a place is asked for") { screen.banner == screen.getString(R.string.cc_tap_place) }
        press(screen, R.string.ed_move_numbers)
        until("the numbers are asked") { boxes().size >= 5 }
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the outcome is there: ${rows()}; ${screen.banner}") { rows().any { "Volume of concrete" in it } }
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the slab has an opening; ${screen.banner}") { screen.hasUnsavedEdits() }
        ready(screen)
        assertEquals(had + 1, openings())
        screen.touch(slab)
        // the panel went when the place was asked for
        press(screen, R.id.actionIfcEdit, R.string.ifc_add_opening)
        until("it is listed: ${rows()}") { rows().any { "600 × 400" in it } }
        dialog!!.listView.performItemClick(null, rows().indexOfFirst { "600 × 400" in it }, 0)
        answer(DialogInterface.BUTTON_NEUTRAL)
        until("it is gone") { openings() == had }
    }

    private val reply = JSONObject(
        """{"sizes":[{"name":"width","before":0.4,"after":0.5},{"name":"depth","before":0.4,"after":0.4}],"count":19,"concrete_m3":{"before":7.6,"after":9.5},
        "bars":{"moved":76,"remade":247,"left":2,"kg":{"before":459.1,"after":470.3}},"openings":{"fitted":1,"left":1},
        "neighbours":{"count":2,"followed":1,"list":[{"guid":"w","name":"W1","kind":"wall","by":0.05,"now":"overlap"},{"guid":"c","name":null,"kind":"beam","by":0.02,"now":"gap"}]},
        "old_size_in":["PSet_Revit_Type_Dimensions.b"],
        "checks":{"model_check":{"new":[]},"rebar_check":{"new":[{"code":"joint","severity":"error","count":3,"has":8,"needs":12,"unit":"mm","hosts":[{"name":"К1","class":"IfcColumn"}],"hosts_total":1,"of":["upright","upper"],"guids":["a","b"]}]}},
        "bars_through":{"count":10},"supports":[{"guid":"b","name":"Beam","kind":"beam","where":"below"}],"inside":0.5,"over_openings":1,
        "concrete":{"name":{"before":"fc' 240 ksc","after":"fc' 280 ksc"},"class":{"before":"B25","after":"B30"}}}""",
    )

    @Test
    fun theOutcomeIsToldInEveryLanguage() {
        val ru = EditOutcome(reply, "column", false, Words("values-ru").say)
        val lines = ru.lines.map { it.text }
        assertTrue("$lines", "Сторона вдоль X: 400 → 500 мм" in lines && "Бетон: fc' 240 ksc, B25 → fc' 280 ksc, B30" in lines && "W1: новая грань войдёт внутрь на 50 мм" in lines)
        assertTrue("$lines", lines.any { it.startsWith("Что перестанет сходиться: 1") } && "Снизу на этом месте: Beam" in lines)
        assertEquals(listOf("w"), ru.lines.first { it.text.startsWith("W1") }.guids)
        assertTrue(ru.hurts)
        val walls = (1..9).joinToString { """{"guid":"g$it","name":"wal-$it","kind":"wall","by":0.05,"now":"overlap"}""" }
        val many = EditOutcome(JSONObject("""{"neighbours":{"count":9,"followed":0,"list":[$walls]}}"""), "column", false, Words("values-ru").say).lines.first { it.guids.size == 9 }
        assertEquals("wal-1, wal-2, wal-3 и ещё 6: новая грань войдёт внутрь на 50 мм", many.text)
        for (folder in listOf("values", "values-zh", "values-es", "values-th")) {
            val all = EditOutcome(reply, "column", false, Words(folder).say).lines
            assertEquals(folder, lines.size, all.size)
            assertFalse(folder, all.any { "null" in it.text || Regex("%[0-9]").containsMatchIn(it.text) })
        }
        assertFalse(EditOutcome(JSONObject("""{"sizes":[{"name":"thickness","before":0.2,"after":0.22}],"checks":{}}"""), "slab", false, Words("values-ru").say).hurts)
    }

    @Test
    fun whatSikkatuDoesWithTheEdits() {
        val say = Words("values-ru").say
        assertNull(EditOutcome.fate(JSONObject(), say))
        val fate = EditOutcome.fate(
            JSONObject("""{"sikkatu":{"repeats":["resize"],"edits":[{"action":"resize","repeated":true},{"action":"resize","repeated":true},{"action":"add_opening","repeated":false},{"action":"add_column","repeated":false}]}}"""), say,
        )!!
        assertTrue(fate, "размер × 2" in fate && "отверстие, новый элемент" in fate)
    }
}
