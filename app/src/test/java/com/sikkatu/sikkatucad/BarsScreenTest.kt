// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.view.View
import android.widget.TextView
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.shadows.ShadowDialog
import kotlin.concurrent.thread

/** The reinforcement of a model on the screen: its colours, the card of a bar, all bars of a position and of a slab. */
class BarsScreenTest : ScreenTest() {

    private val Viewer3dActivity.table: LookTable get() = privately<ViewerLook>("viewerLook").privately("table")

    /** The elements of the model by their names, asked beside the screen, as the app itself does. */
    private fun Viewer3dActivity.guid(name: String): String = guids.getOrPut(name) {
        var found = JSONObject()
        thread { found = model.read("find") { put("selector", "IfcProduct").put("limit", 1000) }.getOrThrow() }.join()
        found.getJSONArray("items").let { a -> List(a.length()) { a.getJSONObject(it) } }.first { it.optString("name") == name }.getString("guid")
    }

    private val guids = HashMap<String, String>()

    private fun Viewer3dActivity.sign(name: String): Int = table.signOf(privately<Viewer3dLoader.Loaded>("loaded").mesh.idOf(guid(name))!!)

    private fun words(root: View): List<String> = views(root).filterIsInstance<TextView>().map { it.text.toString() }

    private fun Viewer3dActivity.touch(name: String) {
        onPicked(privately<Viewer3dLoader.Loaded>("loaded").mesh.idOf(guid(name))!!)
        worked()
    }

    @Test
    fun theBarsAreInColoursAndTheConcreteIsAShadow() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        assertEquals(LookTable.OWN, screen.sign("Slab"))
        press(screen, R.id.btnLook, R.string.bars_diameter)
        until("the bars have their colours") { screen.sign("S0") == LookTable.PAINTED }
        assertEquals("a finger goes through the concrete", LookTable.PALE, screen.sign("Slab"))
        val legend = words(screen.findViewById(R.id.lookLegend))
        assertTrue("$legend", legend.containsAll(listOf("By diameter", "Ø8", "Ø12", "Ø20")))
        // the concrete can be chosen all the same, and stays chosen under other colours
        screen.touch("Slab")
        press(screen, R.string.bars_face)
        until("the sides are there") { "Bottom" in words(screen.findViewById(R.id.lookLegend)) }
        assertEquals("the slab is still chosen", screen.privately<Viewer3dLoader.Loaded>("loaded").mesh.idOf(screen.guid("Slab")), screen.privately<Int>("selectedId"))
        // the same button again: the usual colours. The legend has the same words over it.
        views(screen.findViewById<View>(R.id.sideContent)).filterIsInstance<TextView>().first { it.text.toString() == screen.getString(R.string.bars_face) }.performClick()
        until("as before") { screen.sign("Slab") == LookTable.OWN }
    }

    @Test
    fun aBarHasACardAndTouchesGoFromTheBarToAllOfThem() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        press(screen, R.id.btnLook, R.string.bars_position)
        until("the bars have their colours") { screen.sign("S0") == LookTable.PAINTED }
        screen.touch("B0")
        until("the card is there") { words(screen.findViewById(R.id.propRows)).any { "Position 4" in it } }
        val card = words(screen.findViewById(R.id.propRows)).first { "Position 4" in it }
        assertEquals(
            listOf("Position 4 · straight", "Ø16 A500C · 3.900 m", "4 bars alike, 15.6 m, 24.6 kg", "Lies in: Beam, Level 1", screen.getString(R.string.bars_again)).joinToString("\n"), card,
        )
        assertNotNull(views(screen.findViewById<View>(R.id.propRows)).filterIsInstance<BarSketch>().singleOrNull())
        assertEquals("nothing has changed yet", LookTable.PAINTED, screen.sign("S0"))
        screen.touch("B0")
        assertEquals("only its position", listOf(LookTable.PAINTED, LookTable.PALE), listOf("B1", "S0").map { screen.sign(it) })
        assertEquals("Position 4: 4 bars, 24.6 kg", screen.banner)
        screen.touch("B0")
        assertEquals("Beam: 4 bars", screen.banner)
        screen.touch("B0")
        assertEquals("all of them again", LookTable.PAINTED, screen.sign("S0"))
        screen.touch("B0")
        screen.onPicked(0)
        assertEquals("a touch of nothing shows all", LookTable.PAINTED, screen.sign("S0"))
    }

    @Test
    fun theCheckListsWhatIsWrongAndLightsItUp() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        press(screen, R.id.actionIfcEdit, R.string.barc_tool)
        fun dialog() = ShadowDialog.getLatestDialog() as? androidx.appcompat.app.AlertDialog
        fun rows() = dialog()?.takeIf { it.isShowing }?.listView?.adapter?.let { a -> List(a.count) { a.getItem(it).toString() } }.orEmpty()
        until("the geometry is judged; ${screen.banner}") { dialog()?.isShowing == true }
        // the code is asked for once and kept
        dialog()!!.getButton(android.content.DialogInterface.BUTTON_NEUTRAL).performClick()
        until("the code is judged too: ${rows()}") { rows().any { it.contains("Bars too far apart") } }
        val kinds = rows()
        dialog()!!.listView.let { it.performItemClick(null, kinds.indexOfFirst { k -> k.contains("Bars too far apart") }, 0) }
        until("the places are there: ${rows()}") { rows().any { it.contains("500 mm from bar to bar") } }
        val place = rows().first()
        val scene = screen.findViewById<GlSceneView>(R.id.glView)
        val free = scene.free!!
        val room = mutableListOf<Int>()
        scene.free = { free().also { room += it[2].toInt() } }
        dialog()!!.listView.performItemClick(null, 0, 0)
        assertEquals("the panel is on its way out: the place comes to the middle of the whole width", screen.resources.displayMetrics.widthPixels, room.first())
        until("the bars are lit; ${screen.banner}") { screen.banner == place }
        until("the concrete is a shadow") { screen.sign("Slab") == LookTable.PALE }
        assertEquals("these bars alone have their colours", LookTable.PALE, screen.sign("S0"))
        assertFalse("nothing is judged any more", screen.banner == screen.getString(R.string.barc_busy))
        screen.touch("S0")
        assertEquals("a bar that was a shadow is chosen: all have their colours", LookTable.PAINTED, screen.sign("S0"))
    }

    @Test
    fun theScheduleIsListedSavedAndItsNumbersAreKept() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        fun dialog() = (ShadowDialog.getLatestDialog() as? androidx.appcompat.app.AlertDialog)?.takeIf { it.isShowing }
        fun rows() = dialog()?.listView?.adapter?.let { a -> List(a.count) { a.getItem(it).toString() } }.orEmpty()
        fun choose(words: String) {
            until("$words: ${rows()}") { rows().any { words in it } }
            dialog()!!.listView.performItemClick(null, rows().indexOfFirst { words in it }, 0)
        }
        press(screen, R.id.actionIfcEdit, R.string.st_title)
        until("the positions are listed; ${screen.banner}") { rows().any { "Positions: " in it } }
        assertTrue("${rows()}", rows().any { "To buy" in it } && rows().any { "11.7 m" in it })
        dialog()!!.getButton(android.content.DialogInterface.BUTTON_NEUTRAL).performClick()
        choose("Keep the numbers")
        until("the numbers are in the model; ${screen.banner}") { screen.hasUnsavedEdits() }
        ready(screen)
        // a drawing with the sketches; the panel is open as it was
        press(screen, R.string.st_title)
        until("the schedule again") { rows().any { "Positions: " in it } }
        dialog()!!.getButton(android.content.DialogInterface.BUTTON_POSITIVE).performClick()
        choose("Sheet with sketches")
        val request = askedWhere(screen)
        val target = java.io.File(folder.root, "rebar.dxf").apply { writeBytes(ByteArray(0)) }
        choose(screen, request, target)
        until("the sheet is written") { runCatching { objectsIn(target) }.getOrDefault(0) > 50 }
    }

    @Test
    fun aModelWithoutBarsHasNoButtonsForThem() {
        val screen = viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()
        screen.findViewById<View>(R.id.btnLook).performClick()
        assertNull(words(screen.findViewById(R.id.sideContent)).firstOrNull { it == screen.getString(R.string.bars_diameter) })
    }

    @Test
    fun aBentBarIsToldByItsSidesInEveryLanguage() {
        val about = JSONObject(
            """{"position":{"mark":"7","diameter":0.0085,"steel":"A240","form":"stirrup","sides":[60,284,384,284,384,60],"length":1.5,"count":12,"total":18.0,"mass":8.0,
            "sketch":[[0,0],[1,0],[1,1],[0,1],[0,0]]},"host":{"name":"К1","storey":"Этаж 1"}}""",
        )
        val lines = BarCard.lines(about, null, Words("values-ru").say)
        assertEquals("Позиция 7 · хомут", lines[0])
        assertTrue(lines[1], lines[1].startsWith("Ø8.5 A240 · 1.500 м") || lines[1].startsWith("Ø8,5 A240 · 1,500 м"))
        assertEquals("Лежит в: К1, Этаж 1", lines[3])
        for (l in listOf("values", "values-zh", "values-es", "values-th")) assertEquals(5, BarCard.lines(about, null, Words(l).say).size)
    }
}
