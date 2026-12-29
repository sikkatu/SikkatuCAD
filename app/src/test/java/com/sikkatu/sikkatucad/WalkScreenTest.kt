// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.view.KeyEvent
import android.view.View
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowDialog
import kotlin.math.abs

/** "Walk" on the screen of the viewer; what the walking itself does is in [WalkTest]. */
@Config(sdk = [35], qualifiers = "w1280dp-h800dp-land")
class WalkScreenTest : ScreenTest() {

    private val Viewer3dActivity.view: GlSceneView get() = findViewById(R.id.glView)
    private val Viewer3dActivity.walker: Walker? get() = view.privately("walker")
    private fun Viewer3dActivity.shows(id: Int) = findViewById<View>(id).isShown

    private fun walk(screen: Viewer3dActivity): Walker {
        screen.findViewById<View>(R.id.btnWalk).performClick()
        until("the pad is there") { screen.shows(R.id.walkPad) }
        until("the rooms are known") { screen.shows(R.id.btnWalkRooms) }
        return screen.walker!!
    }

    private fun choose(row: (String) -> Boolean) {
        until("a list is on the screen") { (ShadowDialog.getLatestDialog() as? AlertDialog)?.isShowing == true }
        val list = (ShadowDialog.getLatestDialog() as AlertDialog).listView
        val i = (0 until list.adapter.count).first { row(list.adapter.getItem(it).toString()) }
        list.performItemClick(list.adapter.getView(i, null, list), i, i.toLong())
        pass(50)
    }

    @Test
    fun oneStartsBeforeTheHouseAndComesBackToTheModel() {
        val screen = viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()
        assertTrue(screen.shows(R.id.viewBar))
        val w = walk(screen)
        val mesh = screen.privately<Viewer3dLoader.Loaded>("loaded").mesh
        assertFalse("the bars of the viewer are gone", screen.shows(R.id.viewBar) || screen.shows(R.id.sectionBar))
        val plan = screen.view.privately<WalkPlan>("walkPlan")
        assertTrue("outside", plan.world.floors.none { w.x > it[0] && w.y > it[1] && w.x < it[2] && w.y < it[3] })
        // before the front door: straight on one comes into the house
        assertTrue("the house has doors", plan.doors.isNotEmpty())
        val ahead = Walker(plan.world, w.x, w.y, w.z, plan.heading)
        ahead.ahead = 1f
        repeat(180) { ahead.step(1 / 30.0) }
        assertTrue("in at the front door", plan.world.floors.any { ahead.x > it[0] && ahead.y > it[1] && ahead.x < it[2] && ahead.y < it[3] } && ahead.z > w.z + 0.05)
        assertTrue("within some metres of the house", w.x > mesh.lo[0] - 12 && w.x < mesh.hi[0] + 12 && w.y > mesh.lo[1] - 12 && w.y < mesh.hi[1] + 12)

        // into a room, and to another storey
        val rooms = screen.privately<WalkMode>("walk").privately<WalkRooms>("rooms")
        val room = rooms.all.last()
        screen.findViewById<View>(R.id.btnWalkRooms).performClick()
        choose { it.startsWith(room.name + ",") && it.endsWith(room.storey) }
        until("one is there") { rooms.at(w.x + mesh.centre[0], w.y + mesh.centre[1], w.z + mesh.centre[2]) === room }
        val below = plan.storeys.first { it.floor > -mesh.centre[2] - 0.5 }
        screen.findViewById<View>(R.id.btnWalkStorey).performClick()
        choose { it == below.name }
        until("one is on ${below.name}") { abs(w.z - below.floor) < 0.5 }

        // the keys do what the pad does
        screen.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_W))
        screen.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DPAD_RIGHT))
        assertEquals(1f to 1f, w.ahead to w.turning)
        screen.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_W))
        screen.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_DPAD_RIGHT))
        assertEquals(0f to 0f, w.ahead to w.turning)
        screen.findViewById<View>(R.id.btnWalkThrough).performClick()
        assertTrue(w.through)

        // back closes the card first, then the walk, and never the model
        screen.onPicked(mesh.elements.first().id)
        assertTrue(screen.shows(R.id.propertyPanel))
        screen.onBackPressedDispatcher.onBackPressed()
        assertFalse(screen.shows(R.id.propertyPanel))
        assertTrue(screen.shows(R.id.walkPad))
        screen.onBackPressedDispatcher.onBackPressed()
        assertNull(screen.walker)
        assertFalse(screen.isFinishing)
        assertTrue(screen.shows(R.id.viewBar) && screen.shows(R.id.sectionBar))
        assertFalse(screen.shows(R.id.walkPad) || screen.shows(R.id.walkPlace) || screen.shows(R.id.walkBar))
    }

    /** The model is made anew by an edit while one is in it: the place stays the same. */
    @Test
    fun anEditDoesNotThrowOneOutOfTheHouse() {
        val screen = viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()
        val w = walk(screen)
        val loaded = screen.privately<Viewer3dLoader.Loaded>("loaded")
        val at = listOf(w.x + loaded.mesh.centre[0], w.y + loaded.mesh.centre[1], w.z + loaded.mesh.centre[2])
        val plan = screen.view.privately<WalkPlan>("walkPlan")
        val wall = loaded.groups!!.let { g -> loaded.mesh.elements.first { g.kind(it.id)?.name == "wall" } }
        val goes: (IfcEditor) -> Result<org.json.JSONObject> = { it.edit(loaded.mesh.guidOf(wall.id)!!, "delete", org.json.JSONObject()) }
        // the way that every tool goes, without the wait for the button "Edit", which is not there now
        Viewer3dActivity::class.java.declaredMethods.single { it.name == "runEdit" }.apply { isAccessible = true }.invoke(screen, "Edit", null, goes)
        until("the walk has the new model") { screen.view.privately<WalkPlan>("walkPlan") !== plan }
        assertTrue(w === screen.walker)
        val c = screen.privately<Viewer3dLoader.Loaded>("loaded").mesh.centre
        until("one stands where one stood") { abs(w.x + c[0] - at[0]) + abs(w.y + c[1] - at[1]) + abs(w.z + c[2] - at[2]) < 1e-3 }
    }

    /** A phone has no room for one more button at the bottom: the panel "View" has it. */
    @Test
    @Config(sdk = [35], qualifiers = "w400dp-h800dp")
    fun onAPhoneTheButtonIsInThePanel() {
        val screen = viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()
        assertFalse(screen.shows(R.id.btnWalk))
        screen.findViewById<View>(R.id.btnLook).performClick()
        pass(200)
        worked()
        press(screen, R.string.walk_title)
        until("the pad is there") { screen.shows(R.id.walkPad) }
        assertEquals(screen.getString(R.string.walk_hint), screen.findViewById<TextView>(R.id.bannerText).text.toString())
    }
}
