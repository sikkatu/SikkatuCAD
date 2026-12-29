// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Intent
import android.view.View
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import com.google.android.material.button.MaterialButton
import java.io.ByteArrayOutputStream
import java.util.zip.ZipFile
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowDialog

/** The results of the calculation of a house: from the button of the viewer to the numbers of a place, the table and `show`. */
class ResultsScreenTest : ScreenTest() {

    private fun opened(from: Activity): ResultsActivity {
        var next: Intent? = shadowOf(from).nextStartedActivity
        while (next != null && next.component?.className != ResultsActivity::class.java.name) next = shadowOf(from).nextStartedActivity
        assertNotNull("the screen of the results is started", next)
        return Robolectric.buildActivity(ResultsActivity::class.java, next).setup().get()
    }

    private fun rows(screen: Activity): List<String> = views(screen).filterIsInstance<TextView>().filter { it.visibility == View.VISIBLE }.map { it.text.toString() }

    private fun until(screen: Activity, words: String) = until("\"$words\" in ${rows(screen)}") { rows(screen).any { words in it } }

    private fun touch(screen: Activity, words: String) {
        until(screen, words)
        views(screen).filterIsInstance<TextView>().first { it.isClickable && it.isEnabled && it.text.toString().contains(words) }.performClick()
        pass(50)
    }

    private fun choose(row: Int) {
        (ShadowDialog.getLatestDialog() as AlertDialog).listView.performItemClick(null, row, row.toLong())
        pass(50)
    }

    private inline fun <reified T> of(screen: ResultsActivity, field: String): T? =
        screen.privately<Any?>("shown")?.let { s -> s.javaClass.getDeclaredField(field).apply { isAccessible = true }.get(s) as T }

    private fun labels(screen: ResultsActivity) = of<List<JSONObject>>(screen, "labels").orEmpty()
    private fun items(screen: ResultsActivity) = of<List<JSONObject>>(screen, "items").orEmpty()
    private fun meta(screen: ResultsActivity) = of<JSONObject>(screen, "meta") ?: JSONObject()
    private fun mode(screen: ResultsActivity) = meta(screen).optString("mode")

    private fun house(): Viewer3dActivity {
        published("sikkatu-house-b.results.json", "HOUSE/house.results.json")
        return viewerWith(published("sikkatu-house-b.ifc", "HOUSE/house.ifc")).get()
    }

    @Test
    fun theButtonIsThereWithTheFileAndTellsWhatIsNearestToItsLimit() {
        val viewer = house()
        val button = viewer.findViewById<MaterialButton>(R.id.btnResults)
        until("the results beside the model are found") { button.visibility == View.VISIBLE }
        assertEquals("and there are no loads", View.GONE, viewer.findViewById<View>(R.id.btnLoads).visibility)
        button.performClick()
        val screen = opened(viewer)
        until(screen, "Piles that carry more than they may: 1 (up to 104 %)")
        until(screen, "Not compared with anything yet: 20 of 108 parts.")
        // what the numbers do not say stands with them, as the file has it
        until(screen, "What these numbers do not say\n•  Это не расчёт дома, а числа для проверки программы.\n•  Прочность балок")
        until("the picture") { labels(screen).isNotEmpty() }
        assertTrue("the model is the one of the file: ${rows(screen)}", rows(screen).none { "version of the model" in it || "was edited after" in it })

        // the sentences of the file: what is bad first, and one of a part leads to it
        until(screen, "What the calculation shows")
        until(screen, "⚠ Свая 1 перегружена")
        assertTrue("the file says the sags itself", rows(screen).none { "sag by no more than" in it })
        touch(screen, "Сильнее всего прогнётся балка 2–3/Д")
        until(screen, "Beam 2–3/Д\nПрогиб: 5.1 mm")
        // piles and floors do not stand in one line
        until(screen, "Нагрузка на сваю: nearest to the limit")
        until(screen, "Прогиб: nearest to the limit")
        val piles = rows(screen).count { it.startsWith("Pile ") }
        touch(screen, "and 15 more")
        until("all of them") { rows(screen).count { it.startsWith("Pile ") } == piles + 15 }
        touch(screen, "Beam 2–3/Д  ·  28 %")
        until(screen, "Прогиб: 5.1 mm, may be 18 mm over a span of 3.6 m. Used 28 %")
        val card = rows(screen).first { it.startsWith("Beam 2–3/Д\n") }
        assertTrue(card, "\nAlong the whole length:\n  Изгибающий момент: from " in card && card.endsWith("between the faces of the supports"))
        touch(screen, "Pile 1 (1/А)  ·  104 %")
        until(screen, "Goes down by 6 mm")
        val pile = rows(screen).first { it.startsWith("Pile 1 (1/А)\n") }
        assertTrue(pile, "\n  Люди и мебель — " in pile && "screen of the loads" !in pile)
    }

    @Test
    fun theFourPicturesGoByWhatIsChosen() {
        val viewer = house()
        press(viewer, R.id.actionIfcEdit, R.string.results_title)
        val screen = opened(viewer)
        until(screen, "Reserve")
        touch(screen, "Sag")
        until("the shape") { mode(screen) == "shape" }
        until(screen, "Slabs and beams sag by no more than 28 % of what is allowed.")
        until(screen, "Combination: Прогибы, долгие нагрузки")
        until(screen, "The heaviest of the loads that act long")
        val times = meta(screen).getDouble("times")
        until(screen, "Drawn ${times.toInt()} times larger")
        touch(screen, "Smaller")
        until("smaller") { meta(screen).getDouble("times") == times / 2 }
        // a load case alone
        touch(screen, "Combination: ")
        choose(1 + 4 + 3)
        until(screen, "Combination: only Люди и мебель")
        until("the people alone") { meta(screen).optJSONArray("factors")?.toString() == "[0,0,0,1,0]" }
        until(screen, "how far each slab goes down together with the house")

        // the forces have a combination of their own: at worst
        touch(screen, "Diagrams")
        until("the bars") { mode(screen) == "bars" }
        until(screen, "Combination: at worst for strength")
        assertEquals("worst", meta(screen).getString("combination"))
        until(screen, "■  bottom stretched\n■  top stretched\n■  inside the supports, does not count")
        val all = items(screen).size
        touch(screen, "Этаж 2")
        until("one storey of it") { items(screen).size in 1 until all }
        // a touch on a diagram tells of that place
        val beam = labels(screen).first { it.optString("id") == "bem-14" }.getString("guid")
        screen.onPicked(SceneLayer.PICKED or (items(screen).indexOfFirst { it.getString("guid") == beam && it.getInt("at") == 3 } + 1))
        until(screen, "Here, 1.8 m from the beginning:\n  Изгибающий момент: from ")
        // of the whole beam: what each of its largest numbers stands under
        val card = rows(screen).first { "Here, 1.8 m" in it }
        assertTrue(card, "t·m — Прочность: вес дома + " in card.substringAfter("Along the whole length:") && "inside a support" !in card)
        screen.onPicked(SceneLayer.PICKED or (items(screen).indexOfFirst { it.getString("guid") == beam && it.getInt("at") == 7 } + 1))
        until("7") { rows(screen).any { "Here, 3.6 m from the beginning:\n  This place is inside a support or over it" in it } }
        touch(screen, "Columns")
        until(screen, "Nothing to show here")
        touch(screen, "Whole house")
        touch(screen, "Along the axis")
        until("the columns") { meta(screen).optString("what") == "axial" && items(screen).isNotEmpty() }
        until(screen, "■  tension\n■  compression")

        touch(screen, "Slab maps")
        until("the slabs") { mode(screen) == "slabs" }
        until(screen, "■  over the supports, does not count")
        val bottom = meta(screen).getDouble("most")
        touch(screen, "top stretched")
        until("the other map") { meta(screen).getDouble("most") != bottom }
        touch(screen, "Along Y")
        until("the other way") { meta(screen).optString("what") == "moment_y" }
        touch(screen, "Combination: at worst for strength")
        choose(1)
        until("one map with two sides") { meta(screen).optJSONObject("scale")?.optDouble("from", 0.0)?.let { it < 0 } == true }
        assertTrue("${rows(screen)}", rows(screen).none { it == "top stretched" })
        val cell = items(screen).indexOfFirst { it.getInt("cell") == 5 }
        screen.onPicked(SceneLayer.PICKED or (cell + 1))
        until(screen, "Here:\n  Изгибающий момент вдоль X: ")
        until(screen, "(at worst from ")
        touch(screen, "kN and kN·m")
        until("in the units of an engineer") { rows(screen).any { "kN·m/m" in it && "■" in it } }
        // a touch on nothing takes the card away
        screen.onPicked(0)
        pass(50)
        assertTrue(rows(screen).none { "Here:" in it })
    }

    @Test
    fun theTableHasEveryCheckAndEveryForce() {
        val viewer = house()
        press(viewer, R.id.actionIfcEdit, R.string.results_title)
        val screen = opened(viewer)
        until(screen, "Save as table")
        while (shadowOf(screen).nextStartedActivityForResult != null) Unit
        touch(screen, "Save as table")
        choose(0)
        val asked = askedWhere(screen)
        assertEquals("house_results.ods", asked.intent.getStringExtra(Intent.EXTRA_TITLE))
        val table = newDocument("house_results.ods")
        choose(screen, asked, table)
        until("the table is written") { table.length() > 0 }
        val content = ZipFile(table).use { z -> z.getInputStream(z.getEntry("content.xml")).readBytes().toString(Charsets.UTF_8) }
        for (w in listOf("Checks", "Forces", "Slabs", "Piles", "Pile 1 (1/А)", "Beam 2–3/Д", "Raft", "Этаж 2", "Продольная сила", "Изгибающий момент along X", "Изгибающий момент вдоль Y", "Это не расчёт дома", "Greatest: combination", "Прочность: вес дома + ", "Combination")) assertTrue(w, w in content)
        val styles = Regex("""table:style-name="([^"]+)"""").findAll(content).map { it.groupValues[1] }.toSet()
        for (s in styles) assertTrue("the style $s is there", "style:name=\"$s\"" in content)
        val all = CadBridge.call(viewer.privately("session"), JSONObject().put("op", "results").put("all", true)).getOrThrow()
        Table.Format.XLSX.write(screen.privately<HouseResults>("house").sheets("Analysis", "house.ifc", all, screen.privately("say")), ByteArrayOutputStream())
    }

    @Test
    fun aFileFromElsewhereIsTakenAndAnotherModelIsSaidSo() {
        val viewer = viewerWith(published("sikkatu-release-1.ifc", "HOUSE/house.ifc")).get()
        published("sikkatu-house-b.results.json", "HOUSE/from-mail.json")
        published("sikkatu-house-b.loads.json", "HOUSE/other.loads.json")
        press(viewer, R.id.actionIfcEdit, R.string.results_title)
        assertEquals("nothing lies beside the model", View.GONE, viewer.findViewById<View>(R.id.btnResults).visibility)
        val screen = opened(viewer)
        until(screen, "there are no results of a calculation beside this model")
        until(screen, "from-mail.json")
        assertTrue("a file of loads is not one of results", rows(screen).none { "other.loads.json" in it })
        touch(screen, "from-mail.json")
        until(screen, "These are the results for another version of the model")
        until("the picture") { labels(screen).isNotEmpty() }
    }

    /** The way from one to the other and back; on a phone the viewer has a button for the results alone. */
    @Test
    @Config(qualifiers = "w411dp-h850dp-port-xhdpi")
    fun theLoadsAreOneTouchAway() {
        published("sikkatu-house-b.loads.json", "HOUSE/house.loads.json")
        val viewer = house()
        until("the results beside the model are found") { viewer.findViewById<View>(R.id.btnResults).visibility == View.VISIBLE }
        assertEquals(View.GONE, viewer.findViewById<View>(R.id.btnLoads).visibility)
        viewer.findViewById<View>(R.id.btnResults).performClick()
        val screen = opened(viewer)
        until(screen, "Pile 1 (1/А)  ·  104 %")
        touch(screen, "Pile 1 (1/А)  ·  104 %")
        until("why the loads have another number") { rows(screen).any { "SIKKATU reckons both" in it } }
        touch(screen, "Loads")
        assertTrue(screen.isFinishing)
        assertEquals(LoadsActivity::class.java.name, shadowOf(screen).nextStartedActivity.component?.className)
    }

    /** A calculated house: its piles have one number on both screens, and a sag says what it is worst under. */
    @Test
    fun bothScreensHaveOneNumberForAPile() {
        val loads = published("sikkatu-house-b.loads.json", "HOUSE/house.loads.json")
        val pile = "\"id\":\"pil-1\","
        assertTrue(pile in loads.readText() && "\"language\"" in loads.readText())
        loads.writeText(loads.readText().replace(pile, "$pile\"most_kn\":184.08,").replaceFirst("\"language\"", "\"run\":\"solve-1\",\"language\""))
        val viewer = house()
        val file = java.io.File(ApiRuntime.apiDir(app), "HOUSE/house.results.json")
        file.writeText(file.readText().replace("\"what\":\"sag\",", "\"what\":\"sag\",\"combination\":3,"))
        press(viewer, R.id.actionIfcEdit, R.string.results_title)
        val screen = opened(viewer)
        touch(screen, "Pile 1 (1/А)  ·  104 %")
        until(screen, "Goes down by 6 mm")
        assertTrue("nothing to explain: ${rows(screen)}", rows(screen).none { "SIKKATU reckons both" in it })
        touch(screen, "Сильнее всего прогнётся балка 2–3/Д")
        until(screen, "Used 28 %\n  worst under: Прогибы, долгие нагрузки")
        touch(screen, "Loads")
        val other = Robolectric.buildActivity(LoadsActivity::class.java, shadowOf(screen).nextStartedActivity).setup().get()
        touch(other, "Piles")
        until(other, "The piles are of the calculation of the whole frame")
        touch(other, "1 (1/А)  ·  104 %")
        until(other, "at worst 18.8 t of 18 t that it may carry: 104 %")
        // without a load case it is what the others add up to
        other.onPicked(0)
        pass(50)
        touch(other, "Каркас и фундамент")
        until("less of it") { rows(other).any { Regex("""^1 \(1/А\) {2}· {2}\d\d %$""").matches(it) } }
        val table = ByteArrayOutputStream()
        Table.Format.ODS.write(other.privately<HouseLoads>("house").sheets("Loads", "house.ifc", LoadsLook(), other.privately("say")), table)
        val content = java.util.zip.ZipInputStream(table.toByteArray().inputStream()).use { z -> generateSequence { z.nextEntry }.first { it.name == "content.xml" }.let { z.readBytes().toString(Charsets.UTF_8) } }
        assertTrue("At worst, kN" in content && "184.08" in content)
    }

    /** The price of a mistake stands in the file of a house whose bars are chosen: the most delicate part comes first. */
    @Test
    fun theMistakesOfTheBuildersAreShownWhereTheyCostMost() {
        val file = published("sikkatu-house-b.results.json", "HOUSE/house.results.json")
        val all = JSONObject(file.readText())
        val elements = all.getJSONObject("elements")
        fun guid(id: String) = elements.keys().asSequence().first { elements.getJSONObject(it).optString("id") == id }
        val (beam, raft) = guid("bem-14") to guid("ftg-1")
        all.put("design", JSONObject().put("parts", JSONObject()
            .put(beam, JSONObject("""{"mark":"B14","left":{"ties":0.95,"bottom":1.3}}"""))
            .put(raft, JSONObject("""{"mark":"F1","left":{"bottom":1.2,"top":4}}"""))))
        file.writeText(all.toString())
        val viewer = viewerWith(published("sikkatu-house-b.ifc", "HOUSE/house.ifc")).get()
        press(viewer, R.id.actionIfcEdit, R.string.results_title)
        val screen = opened(viewer)
        touch(screen, "Mistakes of the builders")
        until("the picture") { mode(screen) == "mistakes" && labels(screen).size == 2 }
        until(screen, "The most delicate places")
        val list = rows(screen).map { it.replace('\u00A0', ' ') }
        val (first, second) = list.indexOfFirst { "B14" in it } to list.indexOfFirst { "F1" in it }
        assertTrue("$list", first in 0 until second)
        assertTrue(list[first], "0.95 of the loads\nIf the stirrups stand twice as far apart, it carries only 0.95 of the loads and falls." in list[first])
        assertTrue("under one it has a colour of its own: $list", list.any { it.trim().endsWith("< 1 of the loads") })
        touch(screen, "Lower bars are forgotten")
        until("the picture of one mistake") { meta(screen).optString("what") == "bottom" && labels(screen).size == 2 }
        touch(screen, "B14")
        until(screen, "What a mistake costs here:")
        until(screen, "If a lower bar is forgotten or thinner than it should be, it still carries 1.30 of the loads.")
        // it is kept while the screen is away; a file that says nothing of it falls back to what there is
        assertEquals("bottom", ResultsLook.decode(screen.privately<ResultsLook>("look").encode()).mistake)
        val plain = opened(house().also { press(it, R.id.actionIfcEdit, R.string.results_title) })
        until(plain, "Reserve")
        assertTrue("${rows(plain)}", rows(plain).none { "Mistakes of the builders" in it })
    }

    /** SIKKATU says in its manifest why a house has no results: the button is there, and its screen tells it. */
    @Test
    fun theScreenTellsWhySikkatuGaveNoResults() {
        val model = published("sikkatu-house-b.ifc", "HOUSE/model.ifc")
        val manifest = java.io.File(model.parentFile, "manifest.json")
        val said = "Расчёт устарел: расчётная схема изменилась."
        manifest.writeText("""{"files":[{"path":"model.ifc"}],"left_out":[{"code":"stale-results","message":"$said","path":"model.results.json"}],"run_id":null}""")
        val viewer = viewerWith(model).get()
        until("there is something to say") { viewer.findViewById<View>(R.id.btnResults).visibility == View.VISIBLE }
        assertEquals(View.GONE, viewer.findViewById<View>(R.id.btnLoads).visibility)
        viewer.findViewById<View>(R.id.btnResults).performClick()
        until(opened(viewer), "SIKKATU left the results out: $said")
        assertEquals("SIKKATU не отдал результаты расчёта. $said", CoreMessages.text("code=not_found msg=SIKKATU left the results out: $said", "ru"))

        // a house that was never calculated has no button; the tool says so
        manifest.writeText("""{"files":[{"path":"model.ifc"}],"left_out":[],"run_id":null}""")
        val again = viewerWith(model).get()
        press(again, R.id.actionIfcEdit, R.string.results_title)
        until(opened(again), "SIKKATU has not calculated this house yet")
        assertEquals(View.GONE, again.findViewById<View>(R.id.btnResults).visibility)
    }

    @Test
    fun aProgramOpensTheScreenWhereItWants() {
        published("sikkatu-house-b.results.json", "HOUSE/house.results.json")
        val file = published("sikkatu-house-b.ifc", "HOUSE/house.ifc")
        val look = """{"results":{"mode":"bars","what":"shear","kind":"beam","storey":"Этаж 2","combination":"cmb-4","unit":"kN"}}"""
        val viewer = viewerWith(file) { putExtra(ShowRequest.EXTRA_LOOK, look) }.get()
        val screen = opened(viewer)
        until("the diagrams") { meta(screen).optString("what") == "shear" && meta(screen).optString("combination") == "cmb-4" }
        until(screen, "Combination: Прогибы, долгие нагрузки")
        assertEquals("cmb-4", screen.privately<ResultsLook>("look").by)
        assertTrue(labels(screen).isNotEmpty() && items(screen).isNotEmpty())
        assertTrue("the rest of the look is as it was", viewer.privately<ViewerLook>("viewerLook").look.isPlain)
        // the screen comes back as it was
        val kept = screen.privately<ResultsLook>("look").copy(times = 40.0, walls = true, top = true)
        assertEquals(kept, ResultsLook.decode(kept.encode()))
    }
}
