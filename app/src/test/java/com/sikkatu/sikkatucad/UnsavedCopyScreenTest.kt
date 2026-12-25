// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.ContentProvider
import android.content.ContentValues
import android.content.DialogInterface.BUTTON_NEGATIVE
import android.content.DialogInterface.BUTTON_POSITIVE
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.os.Bundle
import android.os.ParcelFileDescriptor
import java.io.File
import java.security.MessageDigest
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.shadows.ShadowContentResolver
import org.robolectric.shadows.ShadowDialog

/** Android takes the app out of memory with edits that no file has: they come back from their copy ([Backups]). */
class UnsavedCopyScreenTest : ScreenTest() {

    private val plan get() = copyOf("sikkatu-p01.dxf", "plan.dxf")
    private val house get() = copyOf("sikkatu-house-b.ifc", "house.ifc")

    /** What a killed process leaves: the state that Android has, and the files. Nobody is told, nothing is closed in order. */
    private fun killed(c: ActivityController<*>): Bundle {
        val state = Bundle()
        c.pause().stop().saveInstanceState(state)
        written()
        val left = File(folder.root, "left")
        copies.copyRecursively(left, overwrite = true)
        c.destroy()
        forget()
        ViewerMemory.closedByUser()
        written()
        copies.deleteRecursively()
        left.copyRecursively(copies)
        left.deleteRecursively()
        CadBridge.api("""{"op":"close_all"}""", false)
        return state
    }

    private fun mainAgain(state: Bundle): MainActivity =
        Robolectric.buildActivity(MainActivity::class.java).create(state).start().restoreInstanceState(state).postCreate(state).resume().visible().get()

    private val copied: Int get() = copies.listFiles().orEmpty().size

    // ---- a drawing

    @Test
    fun theDrawingComesBackWithItsEdits() {
        val c = mainWith(plan)
        c.get().addLine()
        c.get().edit { it.add("TEXT", "0", JSONObject("""{"at":[0,0],"height":100,"text":"Кухня"}""")) }
        val before = OpenDrawing.document!!.entities
        val rev = OpenDrawing.lastRev

        val next = mainAgain(killed(c))
        opened("plan")
        assertNull("nobody is asked: the person has not left the drawing", question())
        assertEquals("the drawing", before.map { it.toString() }, OpenDrawing.document!!.entities.map { it.toString() })
        assertTrue("it is still unsaved", OpenDrawing.dirty)
        assertEquals(next.getString(R.string.copy_taken), next.status)
        assertEquals("the history goes on", rev, OpenDrawing.lastRev)
        pass(2500)
        worked()
        assertEquals("its edits are nobody else's", next.getString(R.string.copy_taken), next.status)

        // and it goes away with the next save
        next.addLine()
        press(next, R.id.actionFile, R.string.ed_save_dxf)
        val target = newDocument("mine.dxf")
        choose(next, askedWhere(next), target)
        assertEquals(before.size + 1, objectsIn(target))
        written()
        assertEquals("no copy is left", 0, copied)
    }

    @Test
    fun theFileIsOpenedAfterAQuestion() {
        val file = plan
        val c = mainWith(file)
        val objects = shown
        c.get().addLine()
        killed(c)

        // the person starts the app by opening the file: were these edits wanted?
        val next = main(viewOf(file)).get()
        until("the question") { question() != null }
        assertTrue(question(), question()!!.contains("plan.dxf"))
        assertNull("nothing is shown before the answer", OpenDrawing.document)
        answer(BUTTON_POSITIVE)
        opened("plan")
        assertEquals("with the edit", objects + 1, shown)
        assertTrue(OpenDrawing.dirty)

        // the next one says no
        killed(Robolectric.buildActivity(MainActivity::class.java).also { next.finish() }.setup())
        main(viewOf(file))
        until("the question") { question() != null }
        answer(BUTTON_NEGATIVE)
        opened("plan")
        assertEquals("the file as it is", objects, shown)
        assertFalse(OpenDrawing.dirty)
        written()
        assertEquals("the copy is gone", 0, copied)
    }

    @Test
    fun theAppOffersTheEditsWhenItIsStarted() {
        val c = mainWith(plan)
        val objects = shown
        c.get().addLine()
        killed(c)
        val next = main().get()
        until("the question") { question() != null }
        answer(BUTTON_POSITIVE)
        opened("plan")
        assertEquals("plan.dxf", OpenDrawing.fileName)
        assertEquals("with the edit", objects + 1, shown)
        assertEquals(next.getString(R.string.copy_taken), next.status)
    }

    /** A file of another program: the right to read it was given to the process that is gone. */
    class Closed : ContentProvider() {
        private fun no(): Nothing = throw SecurityException("no right to read this")
        override fun onCreate() = true
        override fun query(uri: Uri, a: Array<String>?, b: String?, c: Array<String>?, d: String?): Cursor = no()
        override fun getType(uri: Uri): String = no()
        override fun insert(uri: Uri, values: ContentValues?): Uri = no()
        override fun delete(uri: Uri, a: String?, b: Array<String>?): Int = no()
        override fun update(uri: Uri, values: ContentValues?, a: String?, b: Array<String>?): Int = no()
        override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor = no()
    }

    @Test
    fun theEditsComeBackWhenTheFileItselfIsOutOfReach() {
        val c = mainWith(plan)
        c.get().addLine()
        val objects = shown
        killed(c)
        ShadowContentResolver.registerProviderInternal("closed", Closed())
        val about = copies.walkTopDown().single { it.name == "about.json" }
        val uri = "content://closed/17"
        about.writeText(JSONObject(about.readText()).put("uri", uri).toString())
        val hash = MessageDigest.getInstance("SHA-256").digest(uri.toByteArray()).take(16).joinToString("") { "%02x".format(it) }
        assertTrue(about.parentFile!!.renameTo(File(copies, hash)))
        main()
        until("the question") { question() != null }
        answer(BUTTON_POSITIVE)
        opened("plan")
        assertEquals("plan.dxf", OpenDrawing.fileName)
        assertEquals(objects, shown)
    }

    @Test
    fun anAppThatIsWipedAwayKeepsTheEdits() {
        val c = mainWith(plan)
        c.get().addLine()
        c.get().finish()
        c.pause().stop().destroy() // Android ends the screens in order here: nobody was asked, all the same
        worked()
        written()
        main()
        until("the question") { question() != null }
        answer(BUTTON_NEGATIVE)
        written()
        assertEquals("not wanted: gone", 0, copied)
        assertNull("and nothing more is asked", question())
    }

    @Test
    fun aSavedOrLeftDrawingHasNoCopy() {
        val file = plan
        val screen = mainWith(file).get()
        val objects = shown
        screen.addLine()
        written()
        assertEquals("a copy is there", 1, copied)
        screen.edit { it.undo() }
        screen.edit { it.redo() }
        written()
        assertEquals("one file and what it says", 2, copies.listFiles()!!.single().listFiles()!!.size)

        // "Back": the person says that the edits may go
        for (i in 1..3) { // the first ones close the panel
            if (question() == null) screen.onBackPressedDispatcher.onBackPressed()
            pass(200)
        }
        answer(BUTTON_POSITIVE)
        written()
        assertEquals("the person gave the edits up", 0, copied)
        main(viewOf(file))
        opened("plan")
        assertNull(question())
        assertEquals(objects, shown)
    }

    @Test
    fun aDrawingOfTheAppIsInItsFileAtOnce() {
        val screen = main().get()
        MainActivity::class.java.declaredMethods.single { it.name == "createDrawing" }
            .apply { isAccessible = true }.invoke(screen, "mine", null, null, { DrawingEditor.newDrawing() }, { _: DrawingEditor -> }, {})
        opened("mine")
        val file = File(OpenDrawing.uri!!.path!!)
        repeat(3) { screen.addLine() }
        written()
        pass(50)
        assertEquals(3, objectsIn(file))
        assertFalse(OpenDrawing.dirty)
        assertEquals("a copy beside it is not needed", 0, copied)
    }

    @Test
    fun aCopyThatIsNoGoodIsNoReasonNotToOpenTheFile() {
        val c = mainWith(plan)
        val objects = shown
        c.get().addLine()
        val state = killed(c)
        copies.walkTopDown().filter { it.extension == "copy" }.forEach { it.writeText("half of a dr") }
        val next = mainAgain(state)
        opened("plan")
        assertEquals("the file as it is", objects, shown)
        until("the person is told") { question() == next.getString(R.string.viewer_edits_lost) }
        written()
        assertEquals("nobody is asked about it again", 0, copied)
    }

    // ---- a model

    private fun storeysOf(model: IfcEditor): Int = model.read("storeys").getOrThrow().getJSONArray("storeys").length()

    private fun Viewer3dActivity.addStorey() =
        edit { it.edit(null, "add_storey", JSONObject().put("name", "Attic").put("elevation", 9.0)) }

    private fun viewerAgain(file: File, state: Bundle?): Viewer3dActivity {
        val uri = Uri.fromFile(file)
        val intent = Intent(app, Viewer3dActivity::class.java).setData(uri).putExtra(Viewer3dActivity.EXTRA_TITLE, file.name)
        ViewerMemory.opened(uri.toString(), file.name)
        val c = Robolectric.buildActivity(Viewer3dActivity::class.java, intent)
        return if (state == null) c.setup().get()
        else c.create(state).start().restoreInstanceState(state).postCreate(state).resume().visible().get()
    }

    @Test
    fun theModelComesBackWithItsEdits() {
        val file = house
        val c = viewerWith(file)
        val storeys = storeysOf(c.get().model)
        c.get().addStorey()
        val state = killed(c)
        val next = viewerAgain(file, state)
        ready(next)
        assertNull(question())
        assertEquals(storeys + 1, storeysOf(next.model))
        assertTrue(next.hasUnsavedEdits())
        assertEquals(next.getString(R.string.copy_taken), next.banner)
        pass(2500)
        assertEquals("its edits are nobody else's", next.getString(R.string.copy_taken), next.banner)
    }

    @Test
    fun theModelIsOpenedAfterAQuestion() {
        val file = house
        val c = viewerWith(file)
        val storeys = storeysOf(c.get().model)
        c.get().addStorey()
        killed(c)
        val next = viewerAgain(file, null)
        until("the question") { question() != null }
        assertTrue(question(), question()!!.contains("house.ifc"))
        answer(BUTTON_NEGATIVE)
        ready(next)
        assertEquals("the file as it is", storeys, storeysOf(next.model))
        assertFalse(next.hasUnsavedEdits())
        written()
        assertEquals(0, copied)
    }

    @Test
    fun theAppOffersAModelToo() {
        val c = viewerWith(house)
        c.get().addStorey()
        killed(c)
        val screen = main().get()
        until("the question") { question() != null }
        answer(BUTTON_POSITIVE)
        val start = shadowOf(screen).nextStartedActivity
        assertNotNull("the viewer is started", start)
        val next = Robolectric.buildActivity(Viewer3dActivity::class.java, start).setup().get()
        ready(next)
        assertFalse("it does not ask once more", ShadowDialog.getLatestDialog().isShowing)
        assertTrue("with the edit", next.hasUnsavedEdits())
    }

    @Test
    fun theModelThatLayOverTheDrawingIsOfferedWithIt() {
        val main = mainWith(plan)
        main.get().addLine()
        val objects = shown
        val state = Bundle()
        main.pause().stop().saveInstanceState(state)
        val viewer = viewerWith(house)
        viewer.get().addStorey()
        killed(viewer)
        main.destroy()
        // the launcher starts the main screen, and Android leaves out what was above it
        val screen = mainAgain(state)
        opened("plan")
        assertEquals("the drawing has come back by itself", objects, shown)
        assertTrue(question(), question()!!.contains("house.ifc"))
        answer(BUTTON_POSITIVE)
        assertTrue(shadowOf(screen).nextStartedActivity.getBooleanExtra(Viewer3dActivity.EXTRA_TAKE_COPY, false))
        assertTrue("the drawing keeps its edit", OpenDrawing.dirty)
    }

    @Test
    fun aModelThatIsLeftHasNoCopy() {
        val screen = viewerWith(house).get()
        screen.addStorey()
        written()
        assertEquals(1, copied)
        screen.findViewById<android.view.View>(R.id.btnBack).performClick()
        answer(BUTTON_POSITIVE)
        assertTrue(screen.isFinishing)
        written()
        assertEquals("the person gave the edits up", 0, copied)
    }
}
