// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface.BUTTON_POSITIVE
import android.widget.EditText
import android.widget.ListView
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import java.io.File
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.shadows.ShadowDialog

/** What a person asks of a model in the 3D viewer: the networks, the sun, the plan of a storey, a way for a pipe. */
class ModelQuestionsScreenTest : ScreenTest() {

    private val house get() = copyOf("sikkatu-house-b.ifc", "house.ifc")

    private val dialog: AlertDialog? get() = (ShadowDialog.getLatestDialog() as? AlertDialog)?.takeIf { it.isShowing }

    private fun list(): ListView {
        until("a list is on the screen; ${question()}") { dialog?.listView != null }
        return dialog!!.listView
    }

    private fun rows(list: ListView): List<String> = (0 until list.adapter.count).map { list.adapter.getItem(it).toString() }

    private fun boxes(): List<EditText> = views(dialog!!.window!!.decorView).filterIsInstance<EditText>()

    /** An open end of cold water in the air at [x], [y], [z] that looks along [dx]. */
    private fun Viewer3dActivity.end(x: Double, y: Double, z: Double, dx: Int, flow: String): String {
        edit {
            it.edit(
                null, "add_element",
                JSONObject(
                    """{"class":"IfcBuildingElementProxy","name":"End","at":[$x,$y,$z],"shape":{"box":{"size":[0.1,0.1,0.1]}},"system":false,
                    "ports":[{"name":"P","at":[${0.1 * dx},0,0.05],"dir":[$dx,0,0],"flow":"$flow","kind":"PIPE","system":"DOMESTICCOLDWATER","diameter":0.022}]}""",
                ),
            )
        }
        ready(this)
        val all = model.read("find") { put("selector", "IfcBuildingElementProxy") }.getOrThrow().getJSONArray("items")
        return all.getJSONObject(all.length() - 1).getString("guid")
    }

    private fun Viewer3dActivity.ports(guid: String) = model.read("ports") { put("guid", guid) }.getOrThrow().getJSONArray("ports")

    @Test
    fun aRunIsLedToWhatThePersonTouches() {
        val screen = viewerWith(house).get()
        val from = screen.end(-3.0, 1.0, 1.0, 1, "SOURCE")
        val to = screen.end(-1.0, 4.0, 1.0, -1, "SINK")
        val mesh = screen.privately<Viewer3dLoader.Loaded>("loaded").mesh
        Viewer3dActivity::class.java.getDeclaredMethod("startRouteFromPort", JSONObject::class.java).apply { isAccessible = true }.invoke(screen, screen.ports(from).getJSONObject(0))
        until("a run is begun") { screen.privately<Any?>("laying") != null }
        press(screen, "Find the way")
        assertEquals(screen.getString(R.string.way_touch), screen.banner)
        screen.onPicked(mesh.idOf(to)!!)
        until("the ways are shown; ${screen.banner}") { views(screen).filterIsInstance<TextView>().any { it.text.startsWith("Short: ") } }
        press(screen, "Lay this run")
        until("the run is in the model; ${screen.banner}") { !screen.ports(to).getJSONObject(0).isNull("connected_to") }
        ready(screen)
        assertTrue(screen.hasUnsavedEdits())

        // both ends are joined, and what is left open is in no list
        press(screen, R.id.actionIfcEdit, R.string.ifc_mep_check)
        until("the networks are clean or listed") { screen.banner == screen.getString(R.string.ifc_check_clean) || dialog?.listView != null }
        dialog?.listView?.let { list -> assertTrue("${rows(list)}", rows(list).none { it.startsWith("Open ends") }) }
    }

    @Test
    fun theOpenEndsAreListedAndLitUp() {
        val screen = viewerWith(house).get()
        screen.end(-3.0, 1.0, 1.0, 1, "SOURCE")
        screen.end(-1.0, 4.0, 1.0, -1, "SINK")
        press(screen, R.id.actionIfcEdit, R.string.ifc_mep_check)
        val list = list()
        assertTrue("${rows(list)}", "Open ends: 2" in rows(list))
        val at = rows(list).indexOf("Open ends: 2")
        list.performItemClick(null, at, at.toLong())
        until("the ends light up; ${screen.banner}") { screen.banner == "Open ends: 2" }
    }

    @Test
    fun theSunOfADayIsListedByWindow() {
        val screen = viewerWith(house).get()
        press(screen, R.id.actionIfcEdit, R.string.sun_title)
        until("the day is asked") { dialog != null && boxes().size == 3 }
        val (date, lat, lon) = boxes()
        date.setText("2026-06-21")
        lat.setText("52")
        lon.setText("5")
        answer(BUTTON_POSITIVE)
        val rows = rows(list())
        val windows = screen.model.read("find") { put("selector", "IfcWindow") }.getOrThrow().getInt("total")
        assertEquals("$rows", windows, rows.size)
        assertTrue("the darkest first: $rows", rows.last().contains(" h ("))
    }

    @Test
    fun thePlanOfTheStoreysIsSavedAsADrawing() {
        val screen = viewerWith(house).get()
        press(screen, R.id.actionIfcEdit, R.string.plan_sheet)
        until("the sheet is asked") { dialog != null && boxes().isNotEmpty() }
        answer(BUTTON_POSITIVE)
        val request = askedWhere(screen)
        val target = File(folder.root, "plan.dxf").apply { writeBytes(ByteArray(0)) }
        choose(screen, request, target)
        // the file grows while it is written: it is there when it can be read
        until("a drawing with walls and dimensions is written") { runCatching { objectsIn(target) }.getOrDefault(0) > 100 }
    }
}
