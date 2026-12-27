// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface
import android.view.View
import android.widget.TextView
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.shadows.ShadowDialog
import kotlin.concurrent.thread

/** A plate of the palette is cast into the concrete that a finger touches: it is tried first, then it is there. */
class EmbedScreenTest : ScreenTest() {

    private val dialog get() = (ShadowDialog.getLatestDialog() as? androidx.appcompat.app.AlertDialog)?.takeIf { it.isShowing }
    private fun rows(): List<String> = dialog?.listView?.adapter?.let { a -> List(a.count) { a.getItem(it).toString() } }.orEmpty()

    private fun Viewer3dActivity.all(selector: String): List<JSONObject> {
        var found = JSONObject()
        thread { found = model.read("find") { put("selector", selector).put("limit", 5000) }.getOrThrow() }.join()
        return VersionChanges.objects(found.optJSONArray("items"))
    }

    /** What a finger does on the model: the graphics of a tablet are not here, where its ray ends is said. */
    private fun Viewer3dActivity.touch(point: DoubleArray, normal: DoubleArray, guid: String?) {
        val mesh = privately<Viewer3dLoader.Loaded>("loaded").mesh
        val view = findViewById<GlSceneView>(R.id.glView)
        val among = view.privately<(Int) -> Boolean>("surfaceOf")
        val bar = mesh.idOf(all("IfcReinforcingBar").first().getString("guid"))!!
        assertFalse("bars are looked through", among(bar))
        val s = guid?.let { GlSceneView.Surface(DoubleArray(3) { i -> point[i] - mesh.centre[i] }, normal, mesh.idOf(it)!!.also { id -> assertTrue(among(id)) }) }
        view.privately<(GlSceneView.Surface?) -> Unit>("surfaceAsker")(s)
    }

    private fun waits(screen: Viewer3dActivity): Boolean = screen.findViewById<GlSceneView>(R.id.glView).privately<Any?>("surfaceAsker") != null

    @Test
    fun aPlateIsCastIntoTheConcreteThatIsTouched() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        val slab = screen.all("IfcSlab").first().getString("guid")
        val wall = screen.all("IfcWall").first().getString("guid")
        screen.edit { it.edit(slab, "lay_rebar", JSONObject().put("replace", true)) }
        ready(screen)
        screen.findViewById<View>(R.id.actionIfcEdit).performClick()
        press(screen, R.string.ifc_palette)
        until("the palette is there; ${screen.banner}") { views(screen).filterIsInstance<TextView>().any { it.text.toString() == "Embedded" } }
        press(screen, "Embedded")
        until("the plates are there") { views(screen).any { it.contentDescription == "Embedded plate 300×200" } }
        views(screen).first { it.contentDescription == "Embedded plate 300×200" }.performClick()
        until("the form is there") { dialog != null }
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the finger is asked; ${screen.banner}") { waits(screen) && screen.banner == screen.getString(R.string.embed_tap) }

        // beside the concrete, then at its very edge: why it cannot be there is told, and the finger is still asked
        screen.touch(doubleArrayOf(0.0, 0.0, 0.0), doubleArrayOf(0.0, 0.0, 1.0), null)
        assertEquals(screen.getString(R.string.embed_no_concrete), screen.banner)
        assertTrue(waits(screen))
        screen.touch(doubleArrayOf(2.0, 0.0, 0.1), doubleArrayOf(0.0, -1.0, 0.0), slab)
        until("the edge is too narrow; ${screen.banner}") { screen.banner.contains("part does not go on this face") }
        assertTrue(waits(screen))

        screen.touch(doubleArrayOf(2.0, 1.5, 0.2), doubleArrayOf(0.0, 0.0, 1.0), slab)
        until("the outcome is there: ${rows()}; ${screen.banner}") { rows().any { it.startsWith("Its middle stands at x ") } }
        assertTrue("${rows()}", rows()[0].endsWith("level 0.200") && rows().any { it.startsWith("Anchors 150 mm long with plates at their ends. Concrete behind them: 32 mm.") })
        assertFalse("${rows()}", rows().any { it.contains("\u26A0") })
        assertFalse("the finger is free", waits(screen))
        assertEquals("nothing is done yet", 0, screen.all("IfcDiscreteAccessory").size)
        // another place: the finger is asked again
        answer(DialogInterface.BUTTON_NEUTRAL)
        until("the finger is asked again") { waits(screen) }
        screen.touch(doubleArrayOf(1.0, 1.0, 0.2), doubleArrayOf(0.0, 0.0, 1.0), slab)
        until("the outcome is there; ${screen.banner}") { rows().any { it.startsWith("Its middle stands at x 1.0") } }
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the plate is there; ${screen.banner}") { screen.all("IfcDiscreteAccessory").size == 1 }
        ready(screen)
        assertEquals("Embedded plate 300×200", screen.all("IfcDiscreteAccessory").first().getString("name"))
        assertTrue(wall.isNotEmpty())
    }

    @Test
    fun theOutcomeIsToldInRussian() {
        val say = Words("values-ru").say
        fun told(json: String) = EmbedOutcome(JSONObject(json), say)
        val o = told(
            """{"embed":{"at":[4.2,2.5,3.0],"looks":[0,0,-1],"left":4.4,"right":1.6,"down":2.7,"up":2.7,"length":0.15,"end":"plate","deep":0.166,"concrete":0.2,"mass":2.18,"clear":true,"moved":0.031},
                "bars_aside":{"moved":3,"stuck":0},"checks":{"rebar_check":{"new":[]}}}""",
        )
        assertFalse(o.hurts)
        assertEquals(
            listOf(
                "Середина встанет в точке x 4.20, y 2.50, отметка 3.000",
                "До краёв грани: вдоль 4.40 и 1.60, поперёк 2.70 и 2.70 м",
                "Сдвинута на 31 мм от места касания: мешал край бетона или стержни",
                "Анкеры длиной 150 мм с пластинами на концах. Бетона за ними остаётся 34 мм. Масса 2.18 кг",
                "Стержней отодвинуто, чтобы анкеры прошли: 3. Ни один не разрезан",
                "Сколько выдержит закладная, программа не считает: нагрузку на неё проверяет проектировщик",
            ),
            o.lines.map { it.text.replace('\u00A0', ' ') },
        )
        val met = told(
            """{"embed":{"at":[0.2,0,1.5],"looks":[1,0,0],"left":0.2,"right":0.2,"down":1.5,"up":1.5,"length":0.44,"end":"bent","deep":0.44,"concrete":1.0,"mass":1.1,"clear":false},
                "checks":{"rebar_check":{"new":[{"code":"embed_bar","severity":"error","of":["lower","embed"],"count":2,"has":4,"needs":13.6,"hosts":[{"class":"IfcBeam","name":"Б1"}],"hosts_total":1,"guids":["a"],"unit":"mm",
                "move":{"side":1,"by":40,"way":"aside"}}]}}}""",
        )
        assertTrue(met.hurts)
        val lines = met.lines.map { it.text.replace('\u00A0', ' ') }
        assertEquals("До краёв грани: слева 0.20, справа 0.20, снизу 1.50, сверху 1.50 м", lines[1])
        assertEquals("Болты в бетоне на 440 мм, на концах отогнуты. Бетона за ними остаётся 560 мм. Масса 1.10 кг", lines[2])
        assertEquals("\u26A0 Анкеры упираются в стержни, которые отодвинуть нельзя. Выберите другое место", lines[3])
        assertEquals("Б1. Анкеры закладной упираются в нижние стержни, мест: 2, до 10 мм. Освободятся, если закладную сдвинуть на 40 мм вбок", lines[5])
        assertEquals(listOf("a"), met.lines[5].guids)
    }
}
