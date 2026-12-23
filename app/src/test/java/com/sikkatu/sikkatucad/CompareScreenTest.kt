// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Intent
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import java.io.File
import java.util.zip.ZipFile
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.shadows.ShadowDialog

/** "Compare versions" from the button to the list and the picture, for a model and for a drawing. */
class CompareScreenTest : ScreenTest() {

    /** The screen that [from] has started. */
    private fun compared(from: Activity): ActivityController<CompareActivity> {
        var started: Intent? = shadowOf(from).nextStartedActivity
        while (started != null && started.component?.className != CompareActivity::class.java.name) started = shadowOf(from).nextStartedActivity
        assertNotNull("the comparison is started", started)
        return Robolectric.buildActivity(CompareActivity::class.java, started).setup()
    }

    private fun rows(screen: Activity): List<String> = views(screen).filterIsInstance<TextView>().map { it.text.toString() }

    private fun until(screen: Activity, words: String) = until("\"$words\" in ${rows(screen)}") { rows(screen).any { words in it } }

    /** The row with these words in it. */
    private fun touch(screen: Activity, words: String) {
        until(screen, words)
        views(screen).filterIsInstance<TextView>().first { it.isClickable && words in it.text }.performClick()
        pass(50)
    }

    private fun CompareActivity.elements(): List<MeshElement> {
        until("the picture") { privately<MeshModel?>("mesh") != null }
        return privately<MeshModel>("mesh").elements
    }

    private fun MeshElement.isOf(color: Int) = (0..2).all { Math.abs(rgba[it] - (color shr (16 - it * 8) and 0xFF) / 255f) < 0.01f }

    @Test
    fun aMovedWallIsOneEntryAndIsShownWhereItWasAndWhereItIs() {
        published("sikkatu-release-1.ifc", "HOUSE/first.ifc")
        published("sikkatu-house-b.ifc", "HOUSE/older.ifc")
        published("sikkatu-p01.dxf", "HOUSE/plan.dxf")
        val viewer = viewerWith(published("sikkatu-release-2.ifc", "HOUSE/second.ifc"))
        press(viewer.get(), R.id.actionIfcEdit, R.string.cmp_title)
        val c = compared(viewer.get())
        val screen = c.get()
        // the versions that lie beside it are offered, a drawing is not one of them
        until(screen, "first.ifc")
        assertTrue(rows(screen).none { "plan.dxf" in it })
        touch(screen, "first.ifc")
        until(screen, "1 edit")
        until(screen, "Walls: wal-15")
        assertTrue(rows(screen).any { "Moved by 200 mm (Y +200)" in it && "With it: Walls 5, Rooms 2, Doors 1" in it })
        assertTrue(rows(screen).any { "+ added: 1" in it && "− removed: 1" in it && "≠ changed: 7" in it })

        val seen = screen.elements()
        assertEquals("one wall is new", 1, seen.count { it.isOf(VersionPicture.ADDED) })
        assertEquals("the wall, its door and those that end at it, without the rooms", 5, seen.count { it.isOf(VersionPicture.CHANGED) })
        assertEquals("the old bodies of the five and the wall that is gone", 6, seen.count { it.isOf(VersionPicture.REMOVED) && it.transparent })

        touch(screen, "Walls: wal-15")
        assertTrue("every object of the edit is told: ${rows(screen)}", rows(screen).any { "Area: 24.32 m² → 25.02 m²" in it && "Rooms: spc-1 Гостиная: " in it })
        // the list goes to a file, in the open format first
        while (shadowOf(screen).nextStartedActivityForResult != null) Unit // the start of this screen is one of them
        touch(screen, "Save as table")
        val formats = (ShadowDialog.getLatestDialog() as AlertDialog).listView
        assertTrue(formats.adapter.getItem(0).toString().startsWith("OpenDocument"))
        formats.performItemClick(null, 0, 0)
        val asked = askedWhere(screen)
        assertEquals("second_changes.ods", asked.intent.getStringExtra(Intent.EXTRA_TITLE))
        val table = newDocument("second_changes.ods")
        choose(screen, asked, table)
        until("the table is written") { table.length() > 0 }
        val content = ZipFile(table).use { z -> z.getInputStream(z.getEntry("content.xml")).readBytes().toString(Charsets.UTF_8) }
        for (w in listOf("first.ifc → second.ifc", "Walls: wal-15", "Moved by 200 mm (Y +200)", "Area: 24.32 m² → 25.02 m²")) assertTrue(w, w in content)
        // the other way round
        touch(screen, "Swap")
        until(screen, "Moved by 200 mm (Y −200)")
        // and against the file itself
        touch(screen, "Another version")
        touch(screen, "This file as it is saved")
        until(screen, "Nothing is different")
        c.pause().stop().destroy()
        assertEquals("the model stays open", 2, viewer.get().model.read("storeys").getOrThrow().getJSONArray("storeys").length())
    }

    @Test
    fun whatWasDoneToADrawingSinceItWasSaved() {
        val file = copyOf("sikkatu-p01.dxf", "plan.dxf")
        val main = mainWith(file)
        val objects = shown
        main.get().edit { it.add("LINE", "0", JSONObject("""{"start":[-3000,-3000],"end":[-2000,-3000]}""")) }
        press(main.get(), R.id.actionMeasure, R.string.cmp_title)
        val screen = compared(main.get()).get()
        touch(screen, "This file as it is saved")
        until(screen, "1 edit")
        until(screen, "Line · 0")
        until("the picture") { screen.privately<DxfCanvasView?>("canvas") != null }
        val canvas = screen.privately<DxfCanvasView>("canvas")
        assertEquals(1, canvas.privately<DxfDocument>("document").entities.count { it.color == VersionPicture.ADDED })
        touch(screen, "Line · 0")
        val seen = canvas.visibleArea()
        assertTrue("the picture goes to the line: $seen", seen.minX > -4000 && seen.maxX < -1000)
        assertEquals("the drawing itself is as it was", objects + 1, shown)
    }

    @Test
    fun aFileThatDoesNotOpenIsSaid() {
        val main = mainWith(copyOf("sikkatu-p01.dxf", "plan.dxf"))
        press(main.get(), R.id.actionMeasure, R.string.cmp_title)
        val screen = compared(main.get()).get()
        val bad = File(folder.root, "bad.dwg").apply { writeText("no drawing") }
        CompareActivity::class.java.declaredMethods.single { it.name == "compareWith" }.apply { isAccessible = true }.invoke(screen, android.net.Uri.fromFile(bad), "bad.dwg")
        until("the reason and the choice again; ${rows(screen)}") { rows(screen).any { it == "Choose a file" } && rows(screen).none { "Comparing" in it } }
        assertTrue(rows(screen).toString(), rows(screen).none { "code=" in it })
    }
}
