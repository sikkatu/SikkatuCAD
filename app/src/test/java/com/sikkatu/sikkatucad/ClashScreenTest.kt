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

/** Pipes against beams, and a model against a file of requirements: from the button to the list, the repair and the table. */
class ClashScreenTest : ScreenTest() {

    private fun <T : Activity> started(from: Activity, screen: Class<T>): ActivityController<T> {
        var next: Intent? = shadowOf(from).nextStartedActivity
        while (next != null && next.component?.className != screen.name) next = shadowOf(from).nextStartedActivity
        assertNotNull("${screen.simpleName} is started", next)
        return Robolectric.buildActivity(screen, next).setup()
    }

    private fun rows(screen: Activity): List<String> = views(screen).filterIsInstance<TextView>().map { it.text.toString() }

    private fun until(screen: Activity, words: String) = until("\"$words\" in ${rows(screen)}") { rows(screen).any { words in it } }

    private fun touch(screen: Activity, words: String) {
        until(screen, words)
        views(screen).filterIsInstance<TextView>().first { it.isClickable && words in it.text }.performClick()
        pass(50)
    }

    private fun MeshElement.isOf(color: Int) = (0..2).all { Math.abs(rgba[it] - (color shr (16 - it * 8) and 0xFF) / 255f) < 0.01f }

    private fun Viewer3dActivity.add(action: String, params: String) = edit { it.edit(null, action, JSONObject(params)) }

    /** Two beams out of the way of the house with a pipe through both; the slab over them stops the way up. */
    private fun house(): Viewer3dActivity {
        val viewer = viewerWith(published("sikkatu-release-1.ifc", "HOUSE/house.ifc")).get()
        for (x in listOf(41.0, 43.0)) viewer.add("add_beam", """{"start":[$x,37,2.8],"end":[$x,43,2.8],"width":0.2,"depth":0.4,"name":"B$x"}""")
        viewer.add("add_run", """{"preset":"run_hot_water","path":[[40,40,2.85],[44,40,2.85]],"profile":{"circle":0.1}}""")
        return viewer
    }

    @Test
    fun aPipeThroughTwoBeamsIsFoundMovedAndAccepted() {
        val viewer = house()
        press(viewer, R.id.actionIfcEdit, R.string.clash_title)
        val screen = started(viewer, ClashActivity::class.java).get()
        until(screen, "Beams: B41.0")
        val row = rows(screen).first { "Beams: B4" in it }
        assertTrue(row, "⌀100" in row && Regex("goes in by (199|200) mm") in row && "250 of 400 mm from the bottom, 3,000 mm from the end" in row && "and 1 more" in row)
        assertTrue(row, "↑ raise by 220 mm" in row)
        until("the picture") { screen.privately<MeshModel?>("mesh") != null }
        val seen = screen.privately<MeshModel>("mesh").elements
        assertEquals("both beams", 2, seen.count { it.isOf(VersionPicture.CHANGED) })
        assertEquals("the pipe", 1, seen.count { it.isOf(VersionPicture.REMOVED) })

        // the table, in the open format
        while (shadowOf(screen).nextStartedActivityForResult != null) Unit
        touch(screen, "Save as table")
        (ShadowDialog.getLatestDialog() as AlertDialog).listView.performItemClick(null, 0, 0)
        val asked = askedWhere(screen)
        assertEquals("house_clashes.ods", asked.intent.getStringExtra(Intent.EXTRA_TITLE))
        val table = newDocument("house_clashes.ods")
        choose(screen, asked, table)
        until("the table is written") { table.length() > 0 }
        val content = ZipFile(table).use { z -> z.getInputStream(z.getEntry("content.xml")).readBytes().toString(Charsets.UTF_8) }
        for (w in listOf("Beams: B41.0", "Beams: B43.0", "raise by 220 mm", "GlobalId of the run")) assertTrue(w, w in content)

        // out of the beams at once, and back
        touch(screen, "Beams: B4")
        until(screen, "Beams: B43.0")
        touch(screen, "Move: ↑ 220 mm")
        until(screen, "Nothing runs into anything")
        touch(screen, "Undo the move")
        until(screen, "Beams: B41.0")

        // it is meant to be so: the entry leaves the list and can come back
        touch(screen, "Beams: B4")
        touch(screen, "Meant to be so")
        until(screen, "Accepted: 1")
        assertTrue(rows(screen).none { "Beams: B4" in it })
        touch(screen, "Accepted: 1")
        touch(screen, "Beams: B4")
        touch(screen, "Back into the list")
        until("the entry is as it was: ${rows(screen)}") { rows(screen).any { "raise by" in it } && rows(screen).none { "Accepted" in it } }
        assertEquals("the edits of this screen are taken back", 3, viewer.model.read("history").getOrThrow().getJSONArray("entries").length())
    }

    @Test
    fun theBuildingComesFromAnotherFile() {
        val viewer = viewerWith(published("sikkatu-release-1.ifc", "HOUSE/house.ifc")).get()
        published("sikkatu-release-2.ifc", "HOUSE/pipes.ifc")
        press(viewer, R.id.actionIfcEdit, R.string.clash_title)
        val screen = started(viewer, ClashActivity::class.java).get()
        // a house without pipes asks for the file that has them, and offers the one beside it
        until(screen, "This model has no pipes")
        touch(screen, "pipes.ifc")
        until("the second file was read and has none either; ${rows(screen)}") { rows(screen).any { "house.ifc + pipes.ifc" in it } && rows(screen).any { "has no pipes" in it } }
    }

    @Test
    fun whatAModelLacksIsFilledInForAllAtOnce() {
        val viewer = viewerWith(published("sikkatu-release-1.ifc", "HOUSE/house.ifc")).get()
        val ids = File(ApiRuntime.apiDir(app), "HOUSE/client.ids")
        ids.writeText(
            BasicRequirements.text { id, args -> app.getString(id, *args) }.replace(Regex("<ids:specifications>[\\s\\S]*</ids:specifications>"), """<ids:specifications><ids:specification name="Rating" ifcVersion="IFC4">
                <ids:applicability maxOccurs="unbounded"><ids:entity><ids:name><ids:simpleValue>IFCWALL</ids:simpleValue></ids:name></ids:entity></ids:applicability>
                <ids:requirements><ids:property dataType="IFCLABEL"><ids:propertySet><ids:simpleValue>Client</ids:simpleValue></ids:propertySet><ids:baseName><ids:simpleValue>Rating</ids:simpleValue></ids:baseName>
                <ids:value><xs:restriction base="xs:string"><xs:enumeration value="A"/><xs:enumeration value="B"/></xs:restriction></ids:value></ids:property></ids:requirements></ids:specification></ids:specifications>"""),
        )
        press(viewer, R.id.actionIfcEdit, R.string.ids_title)
        val screen = started(viewer, RequirementsActivity::class.java).get()
        touch(screen, "client.ids")
        until(screen, "✖ Rating")
        touch(screen, "✖ Rating")
        until(screen, "Client · Rating one of: A, B")
        val group = rows(screen).first { "No set Client: " in it }
        val walls = Regex("""(\d+) elements""").find(group)!!.groupValues[1].toInt()
        assertTrue(group, walls > 5)
        touch(screen, "Fill in: Rating ($walls)")
        answer(AlertDialog.BUTTON_POSITIVE) // the first of the two values is offered
        until(screen, "✔ Rating")
        assertEquals("one step of the history", 1, viewer.model.read("history").getOrThrow().getJSONArray("entries").length())

        // the check that the app brings along
        touch(screen, "Other requirements")
        touch(screen, "Basic check of a house")
        until(screen, "✖ Windows have a thermal transmittance")
        assertTrue("what is met is not in the way", rows(screen).none { "Rooms have" in it })
        touch(screen, "Also what is met")
        until(screen, "✔ Rooms have a number and a name")
    }
}
