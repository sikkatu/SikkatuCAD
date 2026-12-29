// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface
import android.widget.EditText
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.shadows.ShadowDialog
import kotlin.concurrent.thread

/** Bars laid by a rule on the screen: the numbers asked, the outcome read, the bars laid, changed, held and taken out. */
class LayScreenTest : ScreenTest() {

    private val dialog get() = (ShadowDialog.getLatestDialog() as? androidx.appcompat.app.AlertDialog)?.takeIf { it.isShowing }
    private fun boxes(): List<EditText> = dialog?.window?.let { views(it.decorView) }.orEmpty().filterIsInstance<EditText>()
    private fun rows(): List<String> = dialog?.listView?.adapter?.let { a -> List(a.count) { a.getItem(it).toString() } }.orEmpty()

    private fun Viewer3dActivity.ask(op: String, build: JSONObject.() -> Unit): JSONObject {
        var found = JSONObject()
        thread { found = model.read(op, build).getOrThrow() }.join()
        return found
    }

    private fun Viewer3dActivity.named(selector: String): Map<String, String> =
        ask("find") { put("selector", selector).put("limit", 5000) }.getJSONArray("items").let { a -> List(a.length()) { a.getJSONObject(it) } }.associate { it.optString("name") to it.getString("guid") }

    private fun Viewer3dActivity.touch(guid: String) {
        onPicked(privately<Viewer3dLoader.Loaded>("loaded").mesh.idOf(guid)!!)
        worked()
    }

    @Test
    fun aSlabIsLaidChangedAndEmptiedAgain() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        val slab = screen.named("IfcSlab").getValue("Slab")
        val others = screen.ask("rebar_rule") { put("guid", slab) }.getJSONObject("bars").getInt("others")
        assertTrue("the sample has bars of its own", others > 0)
        screen.touch(slab)
        press(screen, R.id.actionIfcEdit, R.string.lay_title)
        until("the numbers are asked; ${screen.banner}") { boxes().isNotEmpty() }
        // they stay where they are unless it is said that the new ones take their place
        answer(DialogInterface.BUTTON_POSITIVE)
        until("it is told that there are bars; ${screen.banner}") { "already" in screen.banner && "$others" in screen.banner }
        assertFalse(screen.hasUnsavedEdits())
        press(screen, R.string.lay_title)
        until("the numbers are asked") { boxes().isNotEmpty() }
        views(dialog!!.window!!.decorView).filterIsInstance<android.widget.CheckBox>().first { "$others" in it.text }.isChecked = true
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the outcome is there: ${rows()}; ${screen.banner}") { rows().any { it.startsWith("Bars: ") } }
        assertTrue("${rows()}", rows().any { it.startsWith("Bottom: ") } && rows().any { it.startsWith("Strength not reckoned") })
        assertFalse("nothing is done yet", screen.hasUnsavedEdits())
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the bars lie; ${screen.banner}") { screen.hasUnsavedEdits() }
        ready(screen)
        val laid = screen.ask("rebar_rule") { put("guid", slab) }
        assertTrue("$laid", laid.getBoolean("laid") && laid.getJSONObject("bars").let { it.getInt("laid") > 50 && it.getInt("others") == 0 })

        // a bar that is held stays when the rows get wider
        val bar = screen.named("IfcReinforcingBar").getValue("Slab.b4")
        screen.touch(bar)
        until("its card is there") { screen.privately<JSONObject?>("barAbout")?.has("laid") == true }
        press(screen, R.string.lay_hold)
        until("it is held") { screen.ask("rebar") { put("guid", bar) }.optBoolean("frozen") }
        ready(screen)
        screen.touch(slab)
        press(screen, R.string.lay_title)
        until("the rule is there: ${rows()}") { rows().size == 3 }
        assertTrue("${rows()}", rows()[0].startsWith("Change the numbers\nBottom: Ø") && "1" in rows()[1])
        dialog!!.listView.performItemClick(null, 0, 0)
        until("the numbers are asked again") { boxes().isNotEmpty() }
        boxes().first().setText("300")
        answer(DialogInterface.BUTTON_POSITIVE)
        until("less steel is told: ${rows()}; ${screen.banner}") { rows().any { it.startsWith("\u26A0 Bottom: less steel") } }
        assertTrue("${rows()}", rows().any { it.startsWith("Held bars left where they are: 1") })
        answer(DialogInterface.BUTTON_NEUTRAL)
        until("the numbers are there as they were typed") { boxes().firstOrNull()?.text.toString() == "300" }
        dialog!!.dismiss()

        // and all of it goes
        press(screen, R.string.lay_title)
        until("the rule is there again") { rows().size == 3 }
        dialog!!.listView.performItemClick(null, 2, 0)
        until("no rule is left; ${screen.banner}") { !screen.ask("rebar_rule") { put("guid", slab) }.getBoolean("laid") }
    }

    private fun rule(text: String) = LayRule(JSONObject(text), Words("values-ru").say)

    @Test
    fun aRuleIsReadAndWrittenBackAsTheCoreHasIt() {
        val slab = rule("""{"kind":"slab","bottom":{"d_mm":12,"step_mm":200},"top":null,"under_mm":25,"over_mm":25,"side_mm":25,"edges":true,"steel":"A500C","stock_m":11.7}""")
        assertEquals(listOf("Низ: Ø12 через 200"), slab.words())
        val f = slab.fields()
        assertEquals(listOf("Низ: диаметр", "Низ: шаг, мм", "Верх: диаметр", "Верх: шаг, мм"), f.take(4).map { it.label })
        assertEquals(listOf("12", "200", "", "200"), f.take(4).map { it.initial })
        assertEquals("нет", f[2].labels.first())
        // no upper net was there and none is asked for: the core hears nothing of it
        val same = JSONObject("""{"bottom.d_mm":"12","bottom.step_mm":150,"top.d_mm":"","top.step_mm":200,"edges":false,"under_mm":30,"steel":"A500C","stock_m":11.7}""")
        assertEquals("""{"bottom":{"d_mm":12,"step_mm":150},"edges":false,"under_mm":30,"steel":"A500C","stock_m":11.7}""", plain(slab.with(same)))
        val more = JSONObject("""{"bottom.d_mm":"12","bottom.step_mm":150,"top.d_mm":"10","top.step_mm":200}""")
        assertEquals("""{"bottom":{"d_mm":12,"step_mm":150},"top":{"d_mm":10,"step_mm":200}}""", plain(slab.with(more)))
        val beam = rule("""{"kind":"beam","top":{"n":2,"d_mm":12},"bottom":{"n":2,"d_mm":16},"spans":{"n":1,"d_mm":16},"ties":{"d_mm":8,"near_mm":100,"between_mm":200}}""")
        assertEquals(listOf("Верх: 2 Ø12", "Низ: 2 Ø16", "Добавки в пролётах: 1 Ø16", "Хомуты: Ø8 через 100 / 200"), beam.words())
        // a part that was there and is taken out goes as nothing
        assertTrue(beam.with(JSONObject("""{"top.d_mm":"12","spans.d_mm":""}""")).isNull("spans"))
        assertEquals(listOf("Продольные: 4 Ø16", "Хомуты: Ø8 через 150"), rule("""{"kind":"column","bars":{"n":4,"d_mm":16},"ties":{"d_mm":8,"step_mm":150,"dense_mm":100}}""").words())
        assertEquals("""{"a":{"b":2,"c":3},"d":4}""", plain(LayScreen.merged(JSONObject("""{"a":{"b":1,"c":3}}"""), JSONObject("""{"a":{"b":2},"d":4}"""))))
    }

    /** Bars over the columns are asked for where a slab hangs on them; how far they go is left to the span until somebody says. */
    @Test
    fun aSlabOnColumnsAndAStairHaveTheirOwnNumbers() {
        val say = Words("values-ru").say
        val text = """{"kind":"slab","bottom":{"d_mm":12,"step_mm":200},"top":{"d_mm":10,"step_mm":150},"columns":null,"steel":"A500C"}"""
        assertFalse(LayRule(JSONObject(text), say, JSONObject("""{"count":0,"reach":0}""")).fields().any { it.key.startsWith("columns") })
        val flat = LayRule(JSONObject(text), say, JSONObject("""{"count":9,"reach":1.4}"""))
        val f = flat.fields().filter { it.key.startsWith("columns") }
        assertEquals(listOf("Добавочные над колоннами: диаметр", "Добавочные над колоннами: шаг, мм", "Добавочные над колоннами: за грань колонны, мм (пусто: по пролёту, 1400)"), f.map { it.label })
        assertEquals(listOf("", "150", ""), f.map { it.initial })
        assertEquals("""{"top":{"d_mm":10,"step_mm":150}}""", plain(flat.with(JSONObject("""{"top.d_mm":"10","top.step_mm":150,"columns.d_mm":"","columns.step_mm":150}"""))))
        assertEquals("""{"columns":{"d_mm":16,"step_mm":150}}""", plain(flat.with(JSONObject("""{"top.d_mm":"","columns.d_mm":"16","columns.step_mm":150,"columns.reach_mm":""}"""))).replace(""""top":null,""", "").replace(""","top":null""", ""))
        // it was said how far, and now it is left to the span again
        val had = LayRule(JSONObject("""{"kind":"slab","bottom":{"d_mm":12,"step_mm":200},"top":{"d_mm":10,"step_mm":150},"columns":{"d_mm":16,"step_mm":200,"reach_mm":1000}}"""), say)
        assertEquals("Добавочные над колоннами: Ø16 через 200", had.words().last())
        assertTrue(had.with(JSONObject("""{"top.d_mm":"10","columns.d_mm":"16","columns.step_mm":200,"columns.reach_mm":""}""")).getJSONObject("columns").isNull("reach_mm"))
        assertTrue(had.with(JSONObject("""{"top.d_mm":"10","columns.d_mm":""}""")).isNull("columns"))

        val stair = LayRule(JSONObject("""{"kind":"stair","bottom":{"d_mm":12,"step_mm":150},"top":{"d_mm":10,"step_mm":150},"cross":{"d_mm":8,"step_mm":200},"ends_pct":25,"under_mm":25,"over_mm":25,"side_mm":25,"steel":"A500C","stock_m":11.7}"""), say)
        assertEquals(listOf("Низ: Ø12 через 150", "Верх: Ø10 через 150", "Поперёк марша: Ø8 через 200"), stair.words())
        assertEquals(listOf("bottom.d_mm", "bottom.step_mm", "top.d_mm", "top.step_mm", "ends_pct", "cross.d_mm", "cross.step_mm", "under_mm", "over_mm", "side_mm", "steel", "stock_m"), stair.fields().map { it.key })
        assertTrue("IfcStairFlight" in LayScreen.LAID)
        assertTrue(LayOutcome(JSONObject("""{"rebar":{"laid":5,"kg":{"before":0,"after":10}},"checks":{}}"""), "stair", say, 1).lines.any { it.text.startsWith("Частей без стержней: 1") })
    }

    /** Whole numbers without their point, so that a rule is compared as it is read. */
    private fun plain(o: JSONObject) = o.toString().replace(Regex("""\.0(?=[,}])"""), "")

    @Test
    fun theOutcomeIsToldInEveryLanguage() {
        val reply = JSONObject(
            """{"rebar":{"elements":4,"laid":448,"kept":400,"changed":10,"created":38,"deleted":3,"frozen":2,"stuck":1,"kg":{"before":517.3,"after":420.1},
            "amounts":[{"what":"bottom","was":5.65,"now":3.77,"unit":"cm2/m","weaker":true},{"what":"top","was":3.93,"now":5.65,"unit":"cm2/m"},{"what":"bars","now":4.52,"unit":"cm2"}]},
            "checks":{"rebar_check":{"new":[{"code":"joint","severity":"error","count":3,"has":8,"needs":12,"unit":"mm","hosts":[{"name":"К1","class":"IfcColumn"}],"hosts_total":1,"of":["upright","upper"],"guids":["a","b"]}]}}}""",
        )
        val ru = LayOutcome(reply, "slab", Words("values-ru").say)
        // the point or the comma goes by the language of the tablet, which another test may have left
        val lines = ru.lines.map { it.text.replace(Regex("(?<=[0-9]),(?=[0-9])"), ".") }
        assertTrue("$lines", "Стержней: 448. Сталь: 517.3 → 420.1 кг" in lines && "\u26A0 Низ: стали меньше, было 5.65, станет 3.77 см² на метр" in lines && "Верх: 3.93 → 5.65 см² на метр" in lines && "Продольные: 4.52 см²" in lines)
        assertTrue("$lines", lines.any { it.startsWith("Закреплённые стержни остались на месте: 2") } && lines.any { it.startsWith("\u26A0 Не нашлось") } && lines.last().startsWith("Прочность не считалась"))
        assertTrue(ru.hurts)
        for (folder in listOf("values", "values-zh", "values-es", "values-th")) {
            val all = LayOutcome(reply, "slab", Words(folder).say).lines
            assertEquals(folder, lines.size, all.size)
            assertFalse(folder, all.any { "null" in it.text || Regex("%[0-9]").containsMatchIn(it.text) })
        }
        // an edit that changed nothing tells it of its one step only
        val into = LayOutcome(JSONObject("""{"rebar":{"laid":64,"kg":{"before":0,"after":56.2},"into":[{"guid":"g","name":"Плита П1","bars":16,"reach":0.42}]},"checks":{}}"""), "stair", Words("values-ru").say)
        assertEquals(listOf("g"), into.lines.single { it.text.replace("0,42", "0.42") == "Стержней, которые заходят в «Плита П1» и связывают с ним: 16, до 0.42 м" }.guids)
        assertFalse(into.hurts)
        val same = LayOutcome.of(JSONObject("""{"results":[{"rebar":{"laid":5}}]}"""))!!
        assertEquals(5, same.getInt("laid"))
        assertFalse(LayOutcome(JSONObject("""{"rebar":{"laid":5,"kg":{"before":0,"after":10}},"checks":{}}"""), "slab", Words("values-ru").say).hurts)
    }
}
