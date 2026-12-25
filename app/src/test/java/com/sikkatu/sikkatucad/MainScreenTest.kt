// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface.BUTTON_NEGATIVE
import android.content.DialogInterface.BUTTON_POSITIVE
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.widget.CheckBox
import android.widget.EditText
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.ScrollView
import android.widget.TextView
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream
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
import org.robolectric.RuntimeEnvironment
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

    /** A line and an object that only another program knows: a DXF keeps the text of such a record, a DWG cannot. */
    private fun withAForeignObject(): File {
        val line = "0 LINE 5 50 100 AcDbEntity 8 0 100 AcDbLine 10 0 20 0 11 100 21 50"
        val thing = "0 SKT_THING 5 51 100 AcDbEntity 8 0 100 SktThing 10 0 20 50"
        val whole = "0 SECTION 2 HEADER 9 \$ACADVER 1 AC1015 0 ENDSEC 0 SECTION 2 ENTITIES $line $thing 0 ENDSEC 0 EOF"
        return File(folder.root, "foreign.dxf").apply { writeText(whole.replace(' ', '\n') + "\n") }
    }

    /** What is not in the saved file is said before the place is chosen: the original may be the file to be written over. */
    @Test
    fun objectsThatCannotBeWrittenAreNamedBeforeTheFileIsSaved() {
        val screen = mainWith(withAForeignObject()).get()
        press(screen, R.id.actionFile, R.string.ed_save_dwg)
        assertEquals(screen.getString(R.string.save_left_out, screen.getString(R.string.ed_type_UNKNOWN) + " × 1"), question())
        assertNull("no place is asked for yet", shadowOf(screen).peekNextStartedActivityForResult())
        answer(BUTTON_NEGATIVE)
        assertEquals(screen.getString(R.string.save_stopped), screen.status)
        assertTrue("nothing waits any more", waiting().isEmpty())

        press(screen, R.id.actionFile, R.string.ed_save_dwg)
        answer(BUTTON_POSITIVE)
        val target = newDocument("mine.dwg")
        choose(screen, askedWhere(screen), target)
        assertEquals("the line is there", 1, objectsIn(target))

        press(screen, R.id.actionFile, R.string.ed_save_dxf)
        choose(screen, askedWhere(screen), newDocument("mine.dxf")) // all of it is in the file: nothing is asked
    }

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
        assertEquals("the drawing is as the person left it", objects, shown)
        assertFalse("and its edits are in that file", OpenDrawing.dirty)
        assertNull("nothing is lost", question())
    }

    @Test
    fun editsThatWentWithTheAppAreNotPassedOverInSilence() {
        val c = mainWith(plan)
        c.get().addLine()
        val objects = shown
        press(c.get(), R.id.actionFile, R.string.ed_save_dxf)
        val request = askedWhere(c.get())
        val state = processIsGone(c)
        noCopies() // there was no room for one, say

        val next = Robolectric.buildActivity(MainActivity::class.java).create(state).start().restoreInstanceState(state)
        choose(next.get(), request, null)
        next.postCreate(state).resume().visible()
        opened("plan")
        assertEquals("the file is open again, as it was", objects - 1, shown)
        assertEquals(next.get().getString(R.string.viewer_edits_lost), question())
    }

    // ---- one main screen, and the other screens above it

    /** A main screen that Android has started above another one, or in the task of another app. */
    private fun second(intent: Intent): MainActivity = Robolectric.buildActivity(MainActivity::class.java, intent).let {
        shadowOf(it.get()).setIsTaskRoot(false)
        it.create().get()
    }

    @Test
    fun theIconOfTheAppClosesNothing() {
        // with `singleTask` Android closes every screen above the main one when its icon is touched
        val info = app.packageManager.getActivityInfo(android.content.ComponentName(app, MainActivity::class.java), 0)
        assertEquals(android.content.pm.ActivityInfo.LAUNCH_SINGLE_TOP, info.launchMode)
        assertEquals(android.content.pm.ActivityInfo.DOCUMENT_LAUNCH_NEVER, info.documentLaunchMode)
        val first = mainWith(copyOf("sikkatu-p01.dxf", "plan.dxf")).get()
        val objects = shown
        first.addLine()
        val icon = second(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER))
        assertTrue("the second main screen goes", icon.isFinishing)
        assertNull("and starts nothing", shadowOf(icon).nextStartedActivity)
        assertEquals("the drawing stays with the first", objects + 1, shown)
        first.addLine()
        assertEquals(objects + 2, shown)
    }

    @Test
    fun aFileOfAnotherAppGoesToTheOneMainScreen() {
        mainWith(copyOf("sikkatu-p01.dxf", "plan.dxf"))
        val file = viewOf(copyOf("sikkatu-p02.dxf", "other.dxf")).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        val second = second(file)
        assertTrue(second.isFinishing)
        val on = shadowOf(second).nextStartedActivity
        assertEquals(MainActivity::class.java.name, on.component!!.className)
        assertEquals(file.action to file.data, on.action to on.data)
        val flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_GRANT_READ_URI_PERMISSION
        assertEquals(flags, on.flags and flags)
        // it is passed on once: a screen that finds no other one shows the file itself
        assertFalse(second(on).isFinishing)
        // other apps find the door that does the same, also when the app is there with that very file
        val door = app.packageManager.queryIntentActivities(Intent(Intent.ACTION_VIEW).setDataAndType(Uri.parse("content://files/1"), "application/dxf"), 0).map { it.activityInfo }
        assertEquals(listOf(OpenActivity::class.java.name), door.filter { it.packageName == app.packageName }.map { it.name })
        val open = Robolectric.buildActivity(OpenActivity::class.java, file).create().get()
        assertTrue("it is never seen", open.isFinishing)
        val sent = shadowOf(open).nextStartedActivity
        assertEquals(MainActivity::class.java.name to file.data, sent.component!!.className to sent.data)
        assertEquals(flags, sent.flags and flags)
        // the app's own requests close what is above the main screen, as a file of another app does
        val own = ForegroundTracker.intentFor(app, ShowRequest("a.dxf", null, emptyList(), emptyList()))
        assertEquals(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP, own.flags)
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

    // ---- what the screen says and offers

    private fun MainActivity.view(id: Int): View = findViewById(id)

    private fun MainActivity.words(id: Int): String = findViewById<TextView>(id).text.toString()

    /** Every text that is in sight. */
    private fun MainActivity.allWords(): List<String> = views(this).filterIsInstance<TextView>().map { it.text.toString() }

    /** How many objects the drawing has: a block or a hatch is one, however many lines the screen draws for it. */
    private fun objectsOfTheDrawing(): Int = JSONObject(OpenDrawing.document!!.metadata.getValue("counts")).let { o -> o.keys().asSequence().sumOf { o.getInt(it) } }

    @Test
    fun anOpenedDrawingSaysWhatIsInIt() {
        val screen = mainWith(plan).get()
        assertEquals("Opened: ${objectsOfTheDrawing()} objects", screen.status)
        assertEquals("${OpenDrawing.document!!.layers.size} layers · mm", screen.words(R.id.metaChip))
        // the end of measuring is told when there was a measurement to end
        press(screen, R.id.actionMeasure, R.string.s0184)
        assertEquals(screen.getString(R.string.s0185), screen.status)
        press(screen, R.string.s0184)
        assertEquals(screen.getString(R.string.s0191), screen.status)
    }

    @Test
    fun theWordsAreInTheLanguageOfTheApp() {
        AppLanguageContext.save(app, "ru")
        val screen = mainWith(copyOf("sikkatu-p01.dxf", "plan.dxf")).get()
        val counted = screen.resources.getQuantityString(R.plurals.objects_count, objectsOfTheDrawing(), "${objectsOfTheDrawing()}")
        assertEquals("Открыто: $counted", screen.status)
        assertTrue(screen.words(R.id.metaChip), screen.words(R.id.metaChip).endsWith(" · мм"))
        screen.view(R.id.actionLayers).performClick()
        pass(200)
        assertTrue("a layer says how many objects it has: ${screen.allWords()}", screen.allWords().contains("SKT_PLOT · 1 объект"))
    }

    /** The floor of a room was 60000000 mm². */
    @Test
    fun theAreaOfARoomIsInSquareMetres() {
        val screen = mainWith(plan).get()
        screen.edit(show = true) { it.add("RECT", "0", JSONObject("""{"p1":[0,0],"p2":[10000,6000]}""")) }
        pass(200)
        val words = screen.allWords()
        assertTrue("$words", words.contains("60 m²") && words.contains("32,000 mm"))
        assertTrue("a polyline, by layer: $words", words.contains("Polyline") && words.contains("By layer"))
    }

    @Test
    fun undoAndRedoLieOverTheSheet() {
        val screen = mainWith(plan).get()
        val undo = screen.view(R.id.btnUndo)
        val redo = screen.view(R.id.btnRedo)
        fun panel() = screen.view(R.id.sidePanel).visibility == View.VISIBLE
        assertTrue("both are in sight", undo.isShown && redo.isShown)
        assertFalse("there is nothing to undo yet", undo.isEnabled || redo.isEnabled)

        val before = shown
        screen.addLine()
        screen.view(R.id.panelClose).performClick()
        pass(200)
        assertTrue(undo.isEnabled && !redo.isEnabled)
        undo.performClick()
        until("the line is gone") { shown == before }
        worked()
        assertFalse("no panel comes", panel())
        assertTrue(redo.isEnabled && !undo.isEnabled)
        redo.performClick()
        until("the line is back") { shown == before + 1 }
        worked()
        assertFalse(panel())

        // they rest while a finger measures, and come back after it
        press(screen, R.id.actionMeasure, R.string.s0184)
        assertFalse(undo.isEnabled)
        press(screen, R.string.s0184)
        assertTrue(undo.isEnabled)
    }

    /** The panel shows an object: a step of the history shows its new numbers there, or closes the panel when it is gone. */
    @Test
    fun thePanelGoesWithTheHistory() {
        val screen = mainWith(plan).get()
        screen.edit(show = true) { it.add("RECT", "0", JSONObject("""{"p1":[0,0],"p2":[10000,6000]}""")) }
        val handle = screen.privately<String>("selectedHandle")
        screen.edit(show = true) { it.edit(handle, "scale", JSONObject().put("factor", 2)) }
        pass(200)
        assertTrue("240 m² in ${screen.allWords()}", screen.allWords().contains("240 m²"))
        screen.view(R.id.btnUndo).performClick()
        until("60 m² in ${screen.allWords()}") { screen.allWords().contains("60 m²") }
        worked()
        screen.view(R.id.btnUndo).performClick()
        until("the panel of the object that is gone closes") { !screen.view(R.id.sidePanel).isShown }
    }

    /** On a phone the tabs were written letter under letter, and the third button of a file was not to be seen. */
    @Test
    fun aPhoneHasRoomForTheWordsOfThePanel() {
        RuntimeEnvironment.setQualifiers("w411dp-h891dp-port-mdpi")
        val screen = main().get()
        screen.view(R.id.actionFile).performClick()
        pass(200)
        val panel = screen.view(R.id.sidePanel)
        assertTrue("the panel is ${panel.width} dp wide", panel.width in 300..320)
        val tabs = listOf(R.string.s0353, R.string.s0255, R.string.s0354, R.string.s0355, R.string.s0148).map { words ->
            views(screen).filterIsInstance<TextView>().first { it.isClickable && it.text == screen.getString(words) }
        }
        for (tab in tabs) assertEquals("“${tab.text}” is one line", 1, tab.maxLines)
        assertTrue("what does not fit is reached sideways", tabs[0].parent.parent is HorizontalScrollView)
        for (id in listOf(R.id.actionFile, R.id.actionMeasure, R.id.actionSettings)) assertEquals(1, screen.findViewById<TextView>(id).maxLines)
    }

    /** On a tablet on its side the start screen was one picture: what the app is and its languages were cut off. */
    @Test
    fun theStartScreenLeavesRoomForItsWords() {
        val c = main()
        val screen = c.get()
        val picture = screen.findViewById<ImageView>(R.id.startPicture)
        fun room() = screen.view(R.id.viewerHost).height
        assertTrue("the picture is at most ${picture.maxHeight} of ${room()}", picture.isShown && picture.maxHeight in 1..room() / 2)
        assertTrue("the rest can be reached", screen.view(R.id.emptyPanel) is ScrollView)
        assertFalse("no buttons for a drawing lie on the words", screen.view(R.id.overlayPanelScroll).isShown)
        screen.window.setLayout(800, 420)
        pass(100)
        assertTrue("a low screen has the words alone: ${room()}", !picture.isShown && screen.view(R.id.languageButton).isShown)
    }

    // ---- files that do not open, and files with nothing in them

    @Test
    fun aFileThatDoesNotOpenSaysWhyInPlainSight() {
        for (name in listOf("broken.dxf", "broken.dwg")) {
            val broken = File(folder.root, name).apply { writeText("not a drawing at all") }
            val reason = CadBridge.open(broken.path).exceptionOrNull()!!.message!!
            val c = main(viewOf(broken))
            val screen = c.get()
            until("the message is there") { screen.view(R.id.infoScrollView).isShown }
            pass(300)
            assertEquals(screen.getString(R.string.s0066, name), screen.status)
            val words = screen.allWords()
            assertTrue("the title: $words", words.contains(screen.getString(R.string.s0067)))
            val said = CoreMessages.whyNotOpened(reason, "en") ?: reason
            assertTrue("“$said”, the words of the core, in $words", words.any { it.contains(said) })
            assertFalse("no buttons on the title", screen.view(R.id.overlayPanelScroll).isShown)
            assertFalse("no panel over it", screen.view(R.id.sidePanel).isShown)
            c.pause().stop().destroy()
            forget()
        }
    }

    /** A drawing with nothing in it, in metres, as another program writes it. */
    private fun emptyDrawing(format: String): File {
        val file = File(folder.root, "empty.$format")
        val session = DrawingEditor.newDrawing("m").getOrThrow()
        DrawingEditor(session).saveAs(format, file.path, allowLoss = true).getOrThrow()
        CadBridge.close(session)
        return file
    }

    @Test
    fun anEmptyDrawingOfAnotherProgramIsASheetToDrawOn() {
        for (format in listOf("dxf", "dwg")) {
            val c = mainWith(emptyDrawing(format))
            val screen = c.get()
            assertEquals(screen.getString(R.string.drawing_empty), screen.status)
            assertTrue("the sheet is there", screen.canvas.isShown)
            assertEquals("a sheet of the size of a house, in metres", 40.0, OpenDrawing.document!!.bounds.width, 0.0)
            screen.addLine()
            assertEquals(1, shown)
            c.pause().stop().destroy()
            forget()
        }
    }

    /** Nothing is seen on the sheet, but the drawing has objects: the person is not told that it is empty. */
    @Test
    fun aDrawingThatCannotBeShownIsNotCalledEmpty() {
        val screen = main().get()
        val say = MainActivity::class.java.getDeclaredMethod("whatOpened", DxfDocument::class.java).apply { isAccessible = true }
        val scan = DxfDocument("scan.dxf", emptyList(), metadata = mapOf("counts" to """{"IMAGE":3}"""))
        assertEquals(screen.getString(R.string.drawing_not_shown, "Picture × 3"), say.invoke(screen, scan))
    }

    @Test
    fun aPdfLeavesTheDrawingAsItIs() {
        val c = mainWith(plan)
        val screen = c.get()
        screen.addLine()
        val objects = shown
        val pdf = File(folder.root, "note.pdf").apply { writeText("%PDF-1.4") }
        c.newIntent(viewOf(pdf))
        until("the app has looked into it") { question() != null }
        assertEquals("it can only lie under a drawing", screen.getString(R.string.ul_not_a_drawing), question())
        answer(BUTTON_NEGATIVE)
        assertNull("nothing else is asked", question())
        theEditIsThere(objects)
        assertTrue("no copy of it is made", library.getRecentFiles().none { it.name.endsWith(".pdf") })
        assertFalse("and the lists do not offer it", library.isSupportedCadFile("note.pdf"))
    }

    // ---- the files of the app

    private val library get() = FileLibraryStore(app)

    private fun copies(of: String): List<String> = library.managedRootDirectory().walkTopDown().filter { it.isFile && it.name.startsWith(of) }.map { it.name }.sorted().toList()

    /** The person opens [file] once more, after the screen was closed. */
    private fun openAgain(file: File) {
        forget()
        mainWith(file).pause().stop().destroy()
    }

    @Test
    fun theSameFileBringsNoSecondCopy() {
        val file = plan
        repeat(3) { openAgain(file) }
        assertEquals(listOf("plan.dxf"), copies("plan"))
        assertEquals(1, library.getRecentFiles().size)
        // another drawing under the same name is another file, and each of the two is found again
        val first = file.readBytes()
        copyOf("sikkatu-p04.dxf", "plan.dxf")
        repeat(2) { openAgain(file) }
        file.writeBytes(first)
        openAgain(file)
        assertEquals(listOf("plan.dxf", "plan_1.dxf"), copies("plan"))
        assertEquals("plan.dxf", library.getRecentFiles().first().name)
    }

    @Test
    fun theSameArchiveIsNotUnpackedTwice() {
        val zip = File(folder.root, "house.zip")
        ZipOutputStream(zip.outputStream()).use { out ->
            for (name in listOf("plan.dxf", "note.pdf", "roof.dxf")) {
                out.putNextEntry(ZipEntry("drawings/$name"))
                out.write(copyOf("sikkatu-p01.dxf", "in.dxf").readBytes())
                out.closeEntry()
            }
        }
        repeat(2) {
            forget()
            val c = main(viewOf(zip))
            opened("plan.dxf")
            worked()
            c.pause().stop().destroy()
        }
        assertEquals("the two drawings, once each", listOf("plan.dxf", "roof.dxf"), copies("plan") + copies("roof"))
        assertEquals("the PDF stays in the archive", emptyList<String>(), copies("note"))
        assertEquals(setOf("plan.dxf", "roof.dxf"), library.getRecentFiles().map { it.name }.toSet())
    }

    @Test
    fun whatIsMadeInTheAppGoesIntoOneArchive() {
        val screen = main().get()
        screen.view(R.id.actionFile).performClick()
        pass(200)
        assertFalse("nothing is made yet, nothing is offered", screen.allWords().contains(screen.getString(R.string.export_mine)))
        newDrawing(screen)
        screen.addLine()
        press(screen, R.id.actionFile, R.string.export_mine)
        val archive = newDocument("mine.zip")
        choose(screen, askedWhere(screen), archive)
        assertEquals(screen.getString(R.string.s0039), screen.status)
        val name = OpenDrawing.fileName!!
        ZipFile(archive).use { zip ->
            assertEquals(listOf(name), zip.entries().toList().map { it.name })
            val out = File(folder.root, "out.dxf")
            zip.getInputStream(zip.getEntry(name)).use { from -> out.outputStream().use { from.copyTo(it) } }
            assertEquals("the line is in it", 1, objectsIn(out))
        }
    }

    /** "Delete" on a drawing that was made in the app took the only copy away without a question. */
    @Test
    fun aDrawingOfOnesOwnIsDeletedAfterAQuestion() {
        val screen = main().get()
        newDrawing(screen)
        screen.addLine()
        val file = File(OpenDrawing.uri!!.path!!)
        press(screen, R.id.actionFile, R.string.s0359)
        assertEquals(screen.getString(R.string.files_delete_ask, file.name), question())
        answer(BUTTON_NEGATIVE)
        assertTrue("it stays", file.isFile)
        press(screen, R.id.actionFile, R.string.s0359)
        answer(BUTTON_POSITIVE)
        assertFalse("it is gone", file.exists())
        assertEquals(screen.getString(R.string.files_deleted, file.name), screen.status)
        assertNull("and it is not open any more", OpenDrawing.document)
        assertFalse("there is no way back to it", screen.view(R.id.reopenFileButton).isShown)
    }

    /** The list is the only way to a drawing that was made in the app: many files opened after it do not push it out. */
    @Test
    fun aDrawingOfOnesOwnStaysInTheList() {
        newDrawing(main().get())
        val own = OpenDrawing.uri!!
        repeat(60) { library.addRecentFile(Uri.parse("content://files/$it"), "$it.dxf") }
        assertTrue("it is still there", library.getRecentFiles().any { it.uri == own.toString() })
        assertEquals("the list has its length", 49, library.getRecentFiles().size)
        library.clearRecentFiles()
        assertEquals(listOf(own.toString()), library.getRecentFiles().map { it.uri })
    }

    /** A file of someone else is only taken off the short list: the button does not say "Delete". */
    @Test
    fun aButtonSaysWhatItDoes() {
        val screen = mainWith(plan).get()
        press(screen, R.id.actionFile, R.string.files_remove)
        assertEquals(screen.getString(R.string.s0102), screen.status)
        assertNull(question())
        assertEquals("the copy is still there", listOf("plan.dxf"), copies("plan"))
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
        views(screen).filterIsInstance<CheckBox>().single { it.text.startsWith("$hidden · ") }.performClick()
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

    /** Two fingers go from [from] to [to] pixels apart, the middle between them at the middle of the canvas. */
    private fun pinch(canvas: DxfCanvasView, from: Float, to: Float) {
        val down = SystemClock.uptimeMillis()
        fun fingers(action: Int, count: Int, apart: Float) {
            pass(10)
            val at = Array(count) { i ->
                MotionEvent.PointerCoords().apply {
                    x = canvas.width / 2f + if (i == 0) -apart / 2 else apart / 2
                    y = canvas.height / 2f
                    pressure = 1f
                    size = 1f
                }
            }
            val who = Array(count) { i ->
                MotionEvent.PointerProperties().apply {
                    id = i
                    toolType = MotionEvent.TOOL_TYPE_FINGER
                }
            }
            val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, count, who, at, 0, 0, 1f, 1f, 0, 0, 0, 0)
            canvas.dispatchTouchEvent(event)
            event.recycle()
        }
        val second = 1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT
        fingers(MotionEvent.ACTION_DOWN, 1, from)
        fingers(MotionEvent.ACTION_POINTER_DOWN or second, 2, from)
        for (i in 1..30) fingers(MotionEvent.ACTION_MOVE, 2, from + (to - from) * i / 30)
        fingers(MotionEvent.ACTION_POINTER_UP or second, 2, to)
        fingers(MotionEvent.ACTION_UP, 1, to)
        pass(400)
    }

    /** What nobody can do on the tablet by commands: two fingers make the sheet larger, one carries it to its edges. */
    @Test
    fun twoFingersMakeTheSheetLargerAndOneCarriesIt() {
        val c = mainWith(plan)
        for (upright in listOf(false, true)) {
            if (upright) turn(c)
            val canvas = c.get().canvas
            val sheet = OpenDrawing.document!!.bounds
            canvas.resetToBounds()
            val whole = minOf(canvas.width / sheet.width, canvas.height / sheet.height)
            repeat(2) { pinch(canvas, 200f, 640f) }
            val large = canvas.sheetView().place!!
            assertTrue("larger: ${large.pxPerUnit / whole} times", large.pxPerUnit > 3 * whole)
            drag(canvas, 0f, 250f)
            assertTrue("the top of the sheet comes to the middle", canvas.sheetView().place!!.y >= sheet.maxY)
            drag(canvas, 0f, -250f)
            assertTrue("and the bottom", canvas.sheetView().place!!.y <= sheet.minY)
            repeat(3) { pinch(canvas, 640f, 200f) }
            val small = canvas.sheetView().place!!
            assertTrue("small again: ${small.pxPerUnit / whole} times", small.pxPerUnit < 2 * whole)
            val top = canvas.height / 2 + (small.y - sheet.maxY) * small.pxPerUnit
            val bottom = canvas.height / 2 + (small.y - sheet.minY) * small.pxPerUnit
            assertTrue("the sheet is still in sight: $top to $bottom of ${canvas.height}", top < canvas.height && bottom > 0)
        }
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
