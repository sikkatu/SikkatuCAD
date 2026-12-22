// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface.BUTTON_NEGATIVE
import android.content.DialogInterface.BUTTON_POSITIVE
import android.content.res.Configuration
import android.os.Bundle
import android.view.MotionEvent
import android.view.View
import android.widget.CheckBox
import android.widget.EditText
import java.io.File
import java.util.concurrent.CountDownLatch
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController

/** The main screen: what a person drew stays until it is in a file, or until the person says that it may go. */
class MainScreenTest : ScreenTest() {

    private val plan get() = copyOf("sikkatu-p01.dxf", "plan.dxf")

    /** The drawing on the screen is the one with the line, unsaved, and the core has it too. */
    private fun theEditIsThere(objects: Int) {
        assertEquals("objects on the screen", objects, shown)
        assertTrue("the edit counts as unsaved", OpenDrawing.dirty)
        assertEquals("objects in the core", objects, OpenDrawing.editor!!.scene("plan").getOrThrow().entities.size)
    }

    // ---- the screen is turned, resized, or made anew

    @Test
    fun aTurnOfTheTabletLeavesTheScreenAsItIs() {
        val c = mainWith(plan)
        val screen = c.get()
        screen.addLine()
        val objects = shown
        val across = screen.canvas.width
        turn(c)
        assertSame("the same screen", screen, c.get())
        assertEquals(Configuration.ORIENTATION_PORTRAIT, screen.resources.configuration.orientation)
        assertTrue("the canvas has its new size", screen.canvas.width in 1 until across && screen.canvas.height > screen.canvas.width)
        theEditIsThere(objects)
    }

    @Test
    fun theNextScreenGoesOnWithTheDrawing() {
        val c = mainWith(plan)
        val before = c.get()
        before.addLine()
        val objects = shown
        largerLetters(c)
        val screen = c.get()
        assertNotSame("Android has made the screen anew", before, screen)
        theEditIsThere(objects)
        assertEquals("the canvas shows the drawing", View.VISIBLE, screen.canvas.visibility)
        screen.edit { it.undo() }
        assertEquals("the history is there too", objects - 1, shown)
    }

    /** The screen is made anew while its worker is busy, before it comes to what [asked] of it. */
    private fun madeAnewMeanwhile(c: ActivityController<MainActivity>, asked: (MainActivity) -> Unit) {
        val busy = CountDownLatch(1)
        OpenDrawing.worker.execute { busy.await() }
        asked(c.get())
        c.recreate()
        busy.countDown()
        madeAnew(c)
    }

    @Test
    fun anEditUnderWayReachesTheNextScreen() {
        val c = mainWith(plan)
        val objects = shown
        madeAnewMeanwhile(c) { screen -> screen.ask { line(it) } }
        until("the line is on the new screen") { shown == objects + 1 }
        theEditIsThere(objects + 1)
    }

    @Test
    fun aFileOnItsWayInReachesTheNextScreen() {
        val c = main()
        madeAnewMeanwhile(c) { c.newIntent(viewOf(plan)) }
        opened("plan")
        assertEquals("the canvas shows the drawing", View.VISIBLE, c.get().canvas.visibility)
    }

    @Test
    fun theSheetStaysWhereItWas() {
        val c = mainWith(plan)
        val canvas = c.get().canvas
        val sheet = OpenDrawing.document!!.bounds
        val place = DxfCanvasView.Place(sheet.minX + sheet.width * 0.3, sheet.minY + sheet.height * 0.8, 40 * (canvas.width / sheet.width))
        canvas.showView(DxfCanvasView.SheetView(sheet, fitAll = false, place = place))
        val shownBefore = canvas.sheetView().place!!
        assertEquals(place.x, shownBefore.x, sheet.width / 1000)
        assertEquals(place.y, shownBefore.y, sheet.height / 1000)

        turn(c)
        val turned = canvas.sheetView().place!!
        assertEquals("the middle of the canvas, across", shownBefore.x, turned.x, sheet.width / 1000)
        assertEquals("the middle of the canvas, up", shownBefore.y, turned.y, sheet.height / 1000)
        assertEquals("the size", shownBefore.pxPerUnit, turned.pxPerUnit, shownBefore.pxPerUnit / 1000)

        largerLetters(c)
        val anew = c.get().canvas.sheetView().place!!
        assertEquals("the same on a new screen, across", shownBefore.x, anew.x, sheet.width / 1000)
        assertEquals("the same on a new screen, up", shownBefore.y, anew.y, sheet.height / 1000)
        assertEquals("the same on a new screen, the size", shownBefore.pxPerUnit, anew.pxPerUnit, shownBefore.pxPerUnit / 1000)
    }

    @Test
    fun anotherLanguageKeepsTheDrawing() {
        val c = mainWith(plan)
        val before = c.get()
        before.addLine()
        val objects = shown
        press(before, R.id.actionSettings, "Русский")
        val screen = c.get()
        assertNotSame("the screen is made anew in the other language", before, screen)
        assertNull("there is nothing to ask", question())
        assertEquals("Настройки", screen.getString(R.string.action_settings))
        theEditIsThere(objects)
    }

    // ---- another file

    @Test
    fun anotherDrawingAsksFirst() {
        val c = mainWith(plan)
        val screen = c.get()
        screen.addLine()
        val objects = shown
        val other = copyOf("sikkatu-s01.dxf", "other.dxf")

        c.newIntent(viewOf(other))
        worked()
        assertEquals(screen.getString(R.string.ed_unsaved_text), question())
        theEditIsThere(objects)
        answer(BUTTON_NEGATIVE)
        assertNull(question())
        theEditIsThere(objects)

        c.newIntent(viewOf(other))
        worked()
        answer(BUTTON_POSITIVE)
        opened("other")
        assertFalse("nothing of the new drawing is unsaved", OpenDrawing.dirty)
    }

    @Test
    fun a3dModelOpensAboveTheDrawing() {
        val c = mainWith(plan)
        val screen = c.get()
        screen.addLine()
        val objects = shown
        c.newIntent(viewOf(copyOf("sikkatu-house-b.ifc", "house.ifc")))
        until("the 3D viewer starts") { shadowOf(screen).peekNextStartedActivity()?.component?.className == Viewer3dActivity::class.java.name }
        assertNull("nothing is closed, so nothing is asked", question())
        theEditIsThere(objects)
    }

    @Test
    fun aDrawingOpensWhileProgramsHoldTheirFiles() {
        repeat(4) { assertTrue(CadBridge.api("""{"op":"new_dxf"}""", false).startsWith("200 ")) }
        val screen = main().get()
        newDrawing(screen)
        assertNull("no message of a failure: ${question()}", question())
        assertNotNull(OpenDrawing.session)
        screen.addLine()
    }

    /** "New drawing" with the name that the form offers. */
    private fun newDrawing(screen: MainActivity) {
        press(screen, R.id.actionFile, R.string.ed_new_title)
        answer(BUTTON_POSITIVE)
        until("the new drawing is open, or a message") { OpenDrawing.session != null || question() != null }
    }

    // ---- saving

    @Test
    fun aCancelledSaveIsNoSave() {
        val screen = mainWith(plan).get()
        screen.addLine()
        press(screen, R.id.actionFile, R.string.ed_save_dxf)
        choose(screen, askedWhere(screen), null)
        assertEquals(screen.getString(R.string.save_cancelled), screen.status)
        assertTrue(OpenDrawing.dirty)

        // a picture of the drawing, saved after that, is not the drawing either
        press(screen, R.id.actionSettings, R.string.ui_save_png)
        val picture = newDocument("plan.png")
        choose(screen, askedWhere(screen), picture)
        assertTrue("the picture is saved", picture.length() > 0)
        assertTrue("the edit is still in no file", OpenDrawing.dirty)
    }

    @Test
    fun aSavedDrawingIsSaved() {
        val screen = mainWith(plan).get()
        screen.addLine()
        press(screen, R.id.actionFile, R.string.ed_save_dxf)
        // longer than what comes: nothing of the old text may stay behind the new end
        val target = newDocument("mine.dxf").apply { writeText("0\nLINE\n".repeat(400_000)) }
        choose(screen, askedWhere(screen), target)
        assertEquals(screen.getString(R.string.s0039), screen.status)
        assertFalse(OpenDrawing.dirty)
        assertEquals(shown, objectsIn(target))
        assertTrue("nothing waits any more", waiting().isEmpty())
    }

    private fun waiting(): List<File> = File(app.noBackupFilesDir, "export").listFiles().orEmpty().toList()

    @Test
    fun whatAnAgentDoesWhileAPlaceIsChosenIsNotSaved() {
        val screen = mainWith(plan).get()
        screen.addLine()
        press(screen, R.id.actionFile, R.string.ed_save_dxf)
        val request = askedWhere(screen)
        val before = shown
        line(OpenDrawing.editor!!).getOrThrow()
        until("the agent's line is on the screen") { shown == before + 1 }
        val target = newDocument("mine.dxf")
        choose(screen, request, target)
        assertEquals("the file has what was there when it was made", before, objectsIn(target))
        assertTrue("and the agent's line is in no file", OpenDrawing.dirty)
    }

    @Test
    fun aFileThatWaitsForItsPlaceOutlivesTheScreen() {
        val c = mainWith(plan)
        c.get().addLine()
        val objects = shown
        press(c.get(), R.id.actionFile, R.string.ed_save_dxf)
        val request = askedWhere(c.get())
        c.recreate() // "Save as" is on top; under it Android takes the screen away and makes it anew
        worked()
        val target = newDocument("mine.dxf")
        choose(c.get(), request, target)
        assertEquals("objects in the file", objects, objectsIn(target))
        assertFalse(OpenDrawing.dirty)
    }

    /** Android takes the process away while the app is out of sight; [state] is what the screen wrote down before. */
    private fun processIsGone(c: ActivityController<MainActivity>): Bundle {
        val state = Bundle()
        c.pause().stop().saveInstanceState(state)
        val file = OpenDrawing.export // the file on the disk is what outlives the process
        val kept = file?.file?.readBytes()
        c.destroy()
        forget()
        kept?.let { file.file.writeBytes(it) }
        return state
    }

    @Test
    fun aFileThatWaitsForItsPlaceOutlivesTheWholeApp() {
        val c = mainWith(plan)
        c.get().addLine()
        val objects = shown
        press(c.get(), R.id.actionFile, R.string.ed_save_dxf)
        val request = askedWhere(c.get())
        val state = processIsGone(c)

        val next = Robolectric.buildActivity(MainActivity::class.java).create(state).start().restoreInstanceState(state)
        val target = newDocument("mine.dxf")
        choose(next.get(), request, target) // the answer comes before the screen is shown
        next.postCreate(state).resume().visible()
        opened("plan")
        assertEquals("objects in the file", objects, objectsIn(target))
        assertNull("the edits are in the file: nothing is lost", question())
    }

    @Test
    fun editsThatWentWithTheAppAreNotPassedOverInSilence() {
        val c = mainWith(plan)
        c.get().addLine()
        val objects = shown
        press(c.get(), R.id.actionFile, R.string.ed_save_dxf)
        val request = askedWhere(c.get())
        val state = processIsGone(c)

        val next = Robolectric.buildActivity(MainActivity::class.java).create(state).start().restoreInstanceState(state)
        choose(next.get(), request, null)
        next.postCreate(state).resume().visible()
        opened("plan")
        assertEquals("the file is open again, as it was", objects - 1, shown)
        assertEquals(next.get().getString(R.string.viewer_edits_lost), question())
    }

    // ---- "Save" next to a file of an exchange folder

    /** The main screen with `house/plan.dxf` of the exchange folders, as the Inbox opens it. */
    private fun fromTheInbox(name: String = "house/plan.dxf"): MainActivity {
        val c = main()
        c.newIntent(ForegroundTracker.intentFor(c.get(), ShowRequest(name, null, emptyList(), emptyList())))
        opened(name.substringAfter('/'))
        return c.get()
    }

    @Test
    fun editsOfAnotherDayAreNotWrittenOver() {
        val source = published("sikkatu-p01.dxf", "house/plan.dxf")
        val bytes = source.readBytes()
        val plain = objectsIn(source)
        val edited = File(source.parentFile, "plan.edited.dxf")

        val first = fromTheInbox()
        first.addLine()
        press(first, R.id.actionFile, R.string.save_next)
        assertEquals(first.getString(R.string.save_next_done, "house/plan.edited.dxf"), first.status)
        assertFalse(OpenDrawing.dirty)
        // going on with the same drawing goes on in the same file
        first.addLine()
        press(first, R.id.actionFile, R.string.save_next)
        assertEquals(plain + 2, objectsIn(edited))
        assertEquals(listOf("plan.dxf", "plan.edited.dxf", "plan.edited.json"), source.parentFile!!.list()!!.sorted())

        // another day: the source is opened again and edited in another way
        forget()
        val second = fromTheInbox()
        assertEquals(plain, shown)
        second.addLine()
        press(second, R.id.actionFile, R.string.save_next)
        assertEquals("the edits of the first day", plain + 2, objectsIn(edited))
        assertEquals("the edits of today", plain + 1, objectsIn(File(source.parentFile, "plan.edited-2.dxf")))
        assertEquals(second.getString(R.string.save_next_beside, "house/plan.edited-2.dxf", "plan.edited.dxf"), second.status)
        assertTrue("the source stays as it was", bytes.contentEquals(source.readBytes()))
    }

    @Test
    fun anEditIsSavedEvenWhenItsFolderIsGone() {
        val source = published("sikkatu-p01.dxf", "house/plan.dxf")
        val screen = fromTheInbox()
        screen.addLine()
        assertTrue(source.parentFile!!.deleteRecursively())
        press(screen, R.id.actionFile, R.string.save_next)
        assertEquals(shown, objectsIn(File(source.parentFile, "plan.edited.dxf")))
        assertFalse(OpenDrawing.dirty)
    }

    @Test
    fun aNewVersionOfTheFileDoesNotTakeTheEditsAway() {
        val source = published("sikkatu-p01.dxf", "house/plan.dxf")
        CadBridge.apiSetDir(ApiRuntime.apiDir(app).path).getOrThrow() // the API is on
        val screen = fromTheInbox()
        screen.addLine()
        val objects = shown
        source.writeBytes(copyOf("sikkatu-p02.dxf").readBytes()) // a program publishes the next version
        source.setLastModified(System.currentTimeMillis() - 5000)
        val asked = CadBridge.api("""{"op":"info","file":"house/plan.dxf"}""", false) // and asks about it
        assertTrue(asked, asked.startsWith("200 "))
        until("the bar with the question") { views(screen).any { it is android.widget.TextView && it.text == screen.getString(R.string.ext_changed) } }
        theEditIsThere(objects)
        press(screen, R.string.ext_keep_mine)
        pass(3000)
        worked()
        theEditIsThere(objects)
    }

    // ---- translation

    @Test
    fun aTranslatedCopyLeavesTheDrawingAsItIs() {
        val screen = main().get()
        newDrawing(screen)
        val own = File(OpenDrawing.uri!!.path!!)
        screen.edit { it.add("TEXT", "0", JSONObject().put("at", JSONArray("[0,0]")).put("height", 100).put("text", "Кухня")) }
        val history = OpenDrawing.editor!!.status().getOrThrow()

        press(screen, R.id.actionTexts, R.string.ui_extract)
        val field = views(screen).filterIsInstance<EditText>().first() // the words in the first language, English
        field.setText("Kitchen")
        press(screen, screen.getString(R.string.ui_save_dxf_lang, "EN"))
        val copy = newDocument("house_en.dxf")
        choose(screen, askedWhere(screen), copy)
        assertEquals(listOf("Kitchen"), textsIn(copy))
        assertEquals("the drawing keeps its words", listOf("Кухня"), CadBridge.extractTexts(OpenDrawing.session!!).getOrThrow().map { it.text })
        assertEquals("nothing is added to its history", history.rev, OpenDrawing.editor!!.status().getOrThrow().rev)

        screen.addLine() // an own drawing is written back into its file after every edit
        assertEquals(listOf("Кухня"), textsIn(own))
    }

    // ---- layers

    @Test
    fun anEditOfAnAgentLeavesTheHiddenLayersHidden() {
        val file = plan
        val (off, hidden) = inside(file) { DrawingEditor(it).scene("plan").getOrThrow().layers }
        inside(file) { // one layer is off in the file itself
            val ed = DrawingEditor(it)
            ed.editLayerTable("set_layer_props", JSONObject().put("name", off).put("visible", false)).getOrThrow()
            ed.saveAs("dxf", file.path, allowLoss = true).getOrThrow()
        }
        val screen = mainWith(file).get()
        assertEquals("a layer that is off is not drawn from the start", setOf(off), hiddenOn(screen.canvas))

        screen.findViewById<View>(R.id.actionLayers).performClick()
        pass(200)
        views(screen).filterIsInstance<CheckBox>().single { it.text.startsWith("$hidden  ·") }.performClick()
        assertEquals(setOf(hidden, off), hiddenOn(screen.canvas))

        val before = shown
        line(OpenDrawing.editor!!).getOrThrow()
        until("the agent's line is on the screen") { shown == before + 1 }
        assertEquals("what the person hid stays hidden", setOf(hidden, off), hiddenOn(screen.canvas))
    }

    private fun hiddenOn(canvas: DxfCanvasView): Set<String> = canvas.privately("hiddenLayers")

    // ---- programs

    @Test
    fun noProgramClosesTheDrawingOnTheScreen() {
        val screen = mainWith(plan).get()
        screen.addLine()
        val objects = shown
        CadBridge.apiRead("""{"op":"close_all"}""", false)
        CadBridge.api("""{"op":"close_all"}""", false)
        CadBridge.api("""{"op":"close","session":${OpenDrawing.session}}""", false)
        theEditIsThere(objects)
        screen.addLine()
    }

    // ---- the canvas

    /** A finger takes hold of the middle of the canvas and carries the sheet over [dx], [dy] pixels, again and again. */
    private fun drag(canvas: DxfCanvasView, dx: Float, dy: Float) = repeat(200) {
        val x = canvas.width / 2f
        val y = canvas.height / 2f
        fun touch(action: Int, x: Float, y: Float) = MotionEvent.obtain(0L, 10L, action, x, y, 0).also { canvas.onTouchEvent(it) }.recycle()
        touch(MotionEvent.ACTION_DOWN, x, y)
        touch(MotionEvent.ACTION_MOVE, x + dx, y + dy)
        touch(MotionEvent.ACTION_CANCEL, x + dx, y + dy)
    }

    @Test
    fun everyCornerOfTheSheetComesToTheMiddle() {
        val c = mainWith(plan)
        val canvas = c.get().canvas
        val sheet = OpenDrawing.document!!.bounds
        for (zoom in listOf(2, 6, 30, 100)) {
            val start = DxfCanvasView.Place(sheet.minX + sheet.width / 2, sheet.minY + sheet.height / 2, zoom * minOf(canvas.width / sheet.width, canvas.height / sheet.height))
            for ((dx, dy) in listOf(300f to 300f, 300f to -300f, -300f to 300f, -300f to -300f)) {
                canvas.showView(DxfCanvasView.SheetView(sheet, fitAll = false, place = start))
                drag(canvas, dx, dy)
                val at = canvas.sheetView().place!!
                // the sheet goes with the finger: carried to the right, its left edge comes to the middle and beyond
                if (dx > 0) assertTrue("$zoom: the left edge, ${at.x}", at.x <= sheet.minX) else assertTrue("$zoom: the right edge, ${at.x}", at.x >= sheet.maxX)
                if (dy > 0) assertTrue("$zoom: the top, ${at.y}", at.y >= sheet.maxY) else assertTrue("$zoom: the bottom, ${at.y}", at.y <= sheet.minY)
                // and it never leaves the screen altogether
                assertTrue("$zoom: still in sight", at.x > sheet.minX - canvas.width / at.pxPerUnit && at.x < sheet.maxX + canvas.width / at.pxPerUnit)
                assertTrue("$zoom: still in sight", at.y > sheet.minY - canvas.height / at.pxPerUnit && at.y < sheet.maxY + canvas.height / at.pxPerUnit)
            }
        }
    }
}
