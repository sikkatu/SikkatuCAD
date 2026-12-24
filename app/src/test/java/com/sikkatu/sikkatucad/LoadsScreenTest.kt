// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Intent
import android.view.View
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import com.google.android.material.button.MaterialButton
import java.io.File
import java.util.zip.ZipFile
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowDialog

/** The loads of a house: from the button of the viewer to the numbers of a part, a touch, the table and `show`. */
class LoadsScreenTest : ScreenTest() {

    private fun opened(from: Activity): LoadsActivity {
        var next: Intent? = shadowOf(from).nextStartedActivity
        while (next != null && next.component?.className != LoadsActivity::class.java.name) next = shadowOf(from).nextStartedActivity
        assertNotNull("the screen of the loads is started", next)
        return Robolectric.buildActivity(LoadsActivity::class.java, next).setup().get()
    }

    private fun rows(screen: Activity): List<String> = views(screen).filterIsInstance<TextView>().filter { it.visibility == View.VISIBLE }.map { it.text.toString() }

    private fun until(screen: Activity, words: String) = until("\"$words\" in ${rows(screen)}") { rows(screen).any { words in it } }

    private fun touch(screen: Activity, words: String) {
        until(screen, words)
        views(screen).filterIsInstance<TextView>().first { it.isClickable && it.text.toString().contains(words) }.performClick()
        pass(50)
    }

    /** The names and numbers over the picture. */
    private fun labels(screen: LoadsActivity): List<JSONObject> = screen.privately<Any?>("shown")?.let { s ->
        s.javaClass.getDeclaredField("labels").apply { isAccessible = true }.get(s) as List<*>
    }.orEmpty().filterIsInstance<JSONObject>()

    private fun items(screen: LoadsActivity): List<JSONObject> = screen.privately<Any?>("shown")?.let { s ->
        s.javaClass.getDeclaredField("items").apply { isAccessible = true }.get(s) as List<*>
    }.orEmpty().filterIsInstance<JSONObject>()

    private fun house(): Viewer3dActivity {
        published("sikkatu-house-b.loads.json", "HOUSE/house.loads.json")
        return viewerWith(published("sikkatu-house-b.ifc", "HOUSE/house.ifc")).get()
    }

    @Test
    fun theButtonIsThereWithTheFileAndTellsWhoCarriesHowMuch() {
        val viewer = house()
        val button = viewer.findViewById<MaterialButton>(R.id.btnLoads)
        until("the loads beside the model are found") { button.visibility == View.VISIBLE }
        button.performClick()
        val screen = opened(viewer)
        until(screen, "The house weighs 332.5 t")
        until(screen, "Piles that carry more than they may: 1 (up to 104 %)")
        until("the picture") { labels(screen).size == 19 }
        assertTrue("the model is the one of the file: ${rows(screen)}", rows(screen).none { "⚠" in it })
        // the most loaded column comes first, and a touch tells all of it
        val first = rows(screen).first { Regex("""^\d/. {2}· {2}[\d.]+ t$""").matches(it) }
        val most = rows(screen).first { "carries the most" in it }
        assertTrue("$first / $most", first.substringBefore(" ") in most && first.substringAfterLast("· ").trim() in most)
        touch(screen, first)
        until(screen, "Column ${first.substringBefore(" ")}\ncarries")
        val card = rows(screen).first { it.startsWith("Column ${first.substringBefore(" ")}\n") }
        assertTrue(card, "Lies on it:" in card && "Comes to it:" in card && "Hands on:\n  Raft 1–4/" in card)

        // the piles by what they may carry; the combination changes nothing of it
        touch(screen, "Piles")
        // one of several at a column: by its number, with its place
        until("the piles: ${rows(screen)}") { rows(screen).any { it == "1 (1/А)  ·  104 %" } }
        touch(screen, "Combination: as it is")
        (ShadowDialog.getLatestDialog() as AlertDialog).listView.performItemClick(null, 1, 1)
        until(screen, "Combination: Прочность: вес дома + люди и мебель + работы на кровле (90 %)")
        until("still the piles: ${rows(screen)}") { rows(screen).any { "·  104 %" in it } }

        // the table, in the open format, for the combination that is on
        while (shadowOf(screen).nextStartedActivityForResult != null) Unit
        touch(screen, "Save as table")
        (ShadowDialog.getLatestDialog() as AlertDialog).listView.performItemClick(null, 0, 0)
        val asked = askedWhere(screen)
        assertEquals("house_loads.ods", asked.intent.getStringExtra(Intent.EXTRA_TITLE))
        val table = newDocument("house_loads.ods")
        choose(screen, asked, table)
        until("the table is written") { table.length() > 0 }
        val content = ZipFile(table).use { z -> z.getInputStream(z.getEntry("content.xml")).readBytes().toString(Charsets.UTF_8) }
        for (w in listOf("Columns", "Piles", "Load cases", "2/Г", "1 (1/А)", "плитка 12 мм, стяжка 50 мм — 120 kg/m²", "Прочность: вес дома")) assertTrue(w, w in content)
        val styles = Regex("""table:style-name="([^"]+)"""").findAll(content).map { it.groupValues[1] }.toSet()
        for (s in styles) assertTrue("the style $s is there", "style:name=\"$s\"" in content)
        // the other format takes the same numbers
        Table.Format.XLSX.write(screen.privately<HouseLoads>("house").sheets("Loads", "house.ifc", LoadsLook(), screen.privately("say")), java.io.ByteArrayOutputStream())
    }

    @Test
    fun aTouchOnALayerTellsWhatItIsMadeOf() {
        val viewer = house()
        press(viewer, R.id.actionIfcEdit, R.string.loads_title)
        val screen = opened(viewer)
        until(screen, "Who carries how much")
        touch(screen, "What lies where")
        until("the whole house") { items(screen).size > 100 }
        val all = items(screen).size
        touch(screen, "Этаж 2")
        until("one storey of it") { items(screen).size in 1 until all }
        val storey = items(screen).size
        // a room says all that lies on its floor
        assertTrue(labels(screen).any { it.optString("name") == "Спальня 1" && it.getDouble("kpa") > 2.0 })
        touch(screen, "■  Люди и мебель")
        until("without the people") { items(screen).size in 1 until storey }
        until(screen, "□  Люди и мебель")
        // the core numbers the loads as the file does
        val file = JSONObject(File(ApiRuntime.apiDir(app), "HOUSE/house.loads.json").readText()).getJSONArray("loads")
        val at = items(screen).indexOfFirst { file.optJSONObject(it.getInt("load"))?.optString("what") == "floor" }
        screen.onPicked(SceneLayer.PICKED or (at + 1))
        until(screen, "плитка 12 мм, стяжка 50 мм — 120 kg/m²")
        val card = rows(screen).first { "плитка" in it }
        assertTrue(card, card.startsWith("Полы\nfrom: ") && "\non: Slab 1–2/" in card && "данные проекта" in card)
        touch(screen, "kN and kPa")
        until(screen, "The house weighs 3,262 kN")
        // a touch on nothing changes nothing
        screen.onPicked(0)
        pass(50)
        assertTrue(rows(screen).none { "плитка" in it })
    }

    /** A stair and a water tank are no parts of the frame and lie on it: a touch tells how much they are and who takes them. */
    @Test
    fun aTouchOnWhatLiesOnTheFrameTellsWhatItPutsThere() {
        val viewer = house()
        val file = File(ApiRuntime.apiDir(app), "HOUSE/house.loads.json")
        val said = JSONObject(file.readText())
        val loads = said.getJSONArray("loads").let { a -> (0 until a.length()).map { a.getJSONObject(it) } }
        val stair = loads.first { it.optString("what") == "stair" }.getString("from")
        // a wall of the fixture stands for the tank
        val tank = "0yBMqfsgk75wXs8ni3aRlC"
        val floor = loads.first { it.optString("what") == "floor" }
        val values = said.getJSONArray("cases").let { a -> (0 until a.length()).map { a.getJSONObject(it) } }.first { it.getString("id") == floor.getString("case") }.getJSONArray("values")
        values.put(JSONObject("""{"of":["thg-1"],"per":"plan","source":"words of the client","text":"water tank: 1030 kg, 1.10 × 1.10 m","value":8.35,"what":"thing"}"""))
        said.getJSONArray("loads").put(JSONObject(floor.toString()).put("what", "thing").put("from", tank).put("kn", 9.81).put("values", org.json.JSONArray(listOf(values.length() - 1))))
        said.getJSONObject("names").put("thing", "Your heavy things")
        file.writeText(said.toString())
        press(viewer, R.id.actionIfcEdit, R.string.loads_title)
        val screen = opened(viewer)
        until("the picture") { labels(screen).isNotEmpty() }
        fun pick(guid: String) = screen.onPicked(screen.privately<MeshModel>("mesh").idOf(guid)!!)
        pick(tank)
        until(screen, "Water tank\nputs 1 t on the house\nwater tank: 1030 kg, 1.10 × 1.10 m\nHands on:\n  Slab ")
        pick(stair)
        until(screen, "Of these:")
        val card = rows(screen).first { "Of these:" in it }
        assertTrue(card, card.startsWith("Stair ") && "\nputs " in card && "  Люди и мебель — " in card && "\nHands on:\n  " in card)
    }

    @Test
    fun aFileFromElsewhereIsTakenAndAnotherModelIsSaidSo() {
        val viewer = viewerWith(published("sikkatu-release-1.ifc", "HOUSE/house.ifc")).get()
        val button = viewer.findViewById<MaterialButton>(R.id.btnLoads)
        published("sikkatu-house-b.loads.json", "HOUSE/from-mail.json")
        press(viewer, R.id.actionIfcEdit, R.string.loads_title)
        assertEquals("nothing lies beside the model", View.GONE, button.visibility)
        val screen = opened(viewer)
        until(screen, "there is no file of loads beside this model")
        touch(screen, "from-mail.json")
        until(screen, "These loads were reckoned for another version of the model")
        until("the picture") { labels(screen).isNotEmpty() }
    }

    @Test
    fun aProgramOpensTheScreenWhereItWants() {
        published("sikkatu-house-b.loads.json", "HOUSE/house.loads.json")
        val file = published("sikkatu-house-b.ifc", "HOUSE/house.ifc")
        val look = """{"loads":{"mode":"way","combination":"cmb-1","cases":["lc-1","lc-2"]}}"""
        val viewer = viewerWith(file) { putExtra(ShowRequest.EXTRA_LOOK, look) }.get()
        val screen = opened(viewer)
        until("the streams") { labels(screen).size == 38 }
        until(screen, "Combination: Прочность")
        until(screen, "–  Кровля")
        assertTrue("the rest of the look is as it was", viewer.privately<ViewerLook>("viewerLook").look.isPlain)
    }
}
