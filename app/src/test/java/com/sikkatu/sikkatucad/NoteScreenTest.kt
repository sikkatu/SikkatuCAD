// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.media.MediaRecorder
import android.net.Uri
import android.provider.MediaStore
import android.view.View
import android.widget.EditText
import android.widget.ImageView
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import java.io.File
import java.util.zip.ZipFile
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowDialog

/** Notes on a drawing as a person makes them on a building site: a finger on the place, words, a photograph, the voice. */
class NoteScreenTest : ScreenTest() {

    private fun plan(name: String = "plan.dxf"): File = File(folder.root, name).apply {
        val lines = listOf(listOf(0, 0, 9000, 0), listOf(9000, 0, 9000, 6000), listOf(9000, 6000, 0, 6000), listOf(0, 6000, 0, 0))
        writeText("0\nSECTION\n2\nHEADER\n9\n\$ACADVER\n1\nAC1009\n9\n\$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n" + lines.joinToString("") { (a, b, c, d) -> "0\nLINE\n8\n0\n10\n$a\n20\n$b\n11\n$c\n21\n$d\n" } + "0\nENDSEC\n0\nEOF\n")
    }

    private fun textsOf(screen: Activity) = views(screen).filterIsInstance<TextView>().map { it.text.toString() }

    private val MainActivity.panel: NotesPanel get() = MainActivity::class.java.getDeclaredMethod("getNotes").apply { isAccessible = true }.invoke(this) as NotesPanel
    private val MainActivity.pins: List<SheetNote> get() = (canvas.over as? NotePins)?.notes.orEmpty()

    /** The file that the drawing on the screen lies in, and the notes beside it. */
    private val notes: File get() = File(OpenDrawing.uri!!.path!!).let { File(it.parentFile, it.name.substringBeforeLast('.') + ".bcf") }

    private fun placed(screen: MainActivity, vararg finger: Point2, how: Int? = null) {
        press(screen, R.id.actionMeasure, R.string.nt_title)
        press(screen, R.string.nt_new)
        how?.let { press(screen, it) }
        screen.canvas.finger(*finger)
        press(screen, R.string.nt_write)
    }

    /** The screen of the note that was asked for. */
    private fun noteOf(screen: Activity): ActivityController<NoteActivity> {
        until("a note is opened") { shadowOf(screen).peekNextStartedActivity() != null }
        val i = shadowOf(screen).nextStartedActivity
        assertEquals(NoteActivity::class.java.name, i.component?.className)
        return Robolectric.buildActivity(NoteActivity::class.java, i).setup().also { idle(it.get()) }
    }

    /** What the screen of a note has asked its thread for is done and shown. */
    private fun idle(screen: NoteActivity) = repeat(3) {
        val done = java.util.concurrent.atomic.AtomicBoolean()
        screen.privately<java.util.concurrent.ExecutorService>("worker").takeIf { !it.isShutdown }?.execute { done.set(true) } ?: done.set(true)
        until("the note is ready") { done.get() }
        pass(5)
    }

    private fun NoteActivity.box(hint: Int): EditText = views(this).filterIsInstance<EditText>().first { it.hint == getString(hint) }

    private fun NoteActivity.say(hint: Int, text: String) = box(hint).setText(text)

    private fun NoteActivity.press(label: Int) = getString(label).let { words ->
        views(this).filterIsInstance<TextView>().first { it.isClickable && it.text.toString() == words }.performClick()
        idle(this)
    }

    private fun saved(note: NoteActivity) {
        note.press(R.string.nt_save)
        until("the note is saved; ${shadowOf(app).let { org.robolectric.shadows.ShadowToast.getTextOfLatestToast() }}") { note.isFinishing }
    }

    @Test
    fun aFingerShowsThePlaceAndTheNoteIsBesideTheDrawing() {
        val main = mainWith(plan()).get()
        placed(main, Point2(3000.0, 2000.0))
        val note = noteOf(main).get()
        note.say(R.string.nt_text, "Move the outlet")
        note.say(R.string.nt_nobody, "Boris")
        note.say(R.string.nt_author, "Anna")
        saved(note)
        until("the pin is on the sheet") { main.pins.size == 1 }
        val n = main.pins.single()
        assertEquals(listOf("Move the outlet", "Boris", "Anna"), listOf(n.text, n.assigned, n.author))
        assertEquals(3000.0, n.at!!.x, 20.0)
        assertEquals(2000.0, n.at!!.y, 20.0)
        assertTrue("${notes.path}", notes.isFile)
        assertFalse("a note is no edit of the drawing", OpenDrawing.dirty)
        // a touch of the pin opens it; its head stands above the place
        main.canvas.finger(Point2(n.at!!.x, n.at!!.y + 22.0 / main.canvas.place!!.k))
        val again = noteOf(main).get()
        until("it says what was written") { again.box(R.string.nt_text).text.toString() == "Move the outlet" }
        assertTrue("${textsOf(again)}", "Note 1" in textsOf(again) && "Anna" == again.box(R.string.nt_author).text.toString())
        // and the list has it
        press(main, R.id.actionMeasure, R.string.nt_title)
        assertTrue("${textsOf(main)}", "Move the outlet" in textsOf(main))
    }

    @Test
    fun aCloudAndAnArrowAreDrawnAtThePlace() {
        val main = mainWith(plan()).get()
        press(main, R.id.actionMeasure, R.string.nt_title)
        press(main, R.string.nt_new)
        press(main, R.string.nt_cloud)
        main.canvas.finger(Point2(1000.0, 1000.0), Point2(2000.0, 1500.0), Point2(3000.0, 2500.0))
        press(main, R.string.nt_arrow)
        main.canvas.finger(Point2(6000.0, 5000.0), Point2(5000.0, 4000.0), Point2(4000.0, 3000.0))
        press(main, R.string.nt_line)
        main.canvas.finger(Point2(7000.0, 1000.0), Point2(7500.0, 1200.0), Point2(8000.0, 1000.0))
        assertTrue("one line too many can go", main.getString(R.string.nt_undo) in textsOf(main))
        press(main, R.string.nt_undo)
        press(main, R.string.nt_write)
        // back to the drawing without a word: what was drawn is still there
        noteOf(main).get().let {
            it.onBackPressedDispatcher.onBackPressed()
            assertTrue(it.isFinishing)
        }
        main.panel.look()
        pass(50)
        assertTrue("${textsOf(main)}", main.getString(R.string.nt_undo) in textsOf(main))
        press(main, R.string.nt_write)
        val note = noteOf(main).get()
        note.say(R.string.nt_text, "Here")
        saved(note)
        until("the pin is on the sheet") { main.pins.size == 1 }
        assertFalse("and the finger is free again", main.getString(R.string.nt_write) in textsOf(main))
        val n = main.pins.single()
        assertEquals("the cloud and the arrow", 2, n.paths.size)
        assertTrue("the cloud goes round what is meant", n.paths[0].minOf { it.x } < 1000 && n.paths[0].maxOf { it.y } > 2500)
        assertEquals("the pin is at the corner of the cloud", 3000.0, n.at!!.x, 20.0)
        assertTrue("the arrow points to where the finger was lifted", n.paths[1].any { Math.hypot(it.x - 4000, it.y - 3000) < 30 })
    }

    @Test
    fun withoutAPlaceThereIsNoNoteAndWithoutWordsNeither() {
        val main = mainWith(plan()).get()
        press(main, R.id.actionMeasure, R.string.nt_title)
        press(main, R.string.nt_new)
        press(main, R.string.nt_write)
        assertNull("the card asks for the place first", shadowOf(main).nextStartedActivity)
        assertTrue(main.getString(R.string.nt_no_place) in textsOf(main))
        main.canvas.finger(Point2(1000.0, 1000.0))
        press(main, R.string.nt_write)
        val note = noteOf(main).get()
        note.press(R.string.nt_save)
        assertFalse(note.isFinishing)
        assertEquals(note.getString(R.string.nt_say_something), org.robolectric.shadows.ShadowToast.getTextOfLatestToast())
        note.onBackPressedDispatcher.onBackPressed()
        assertTrue("nothing was said: nobody is asked", note.isFinishing)
        assertFalse(notes.exists())
    }

    // ---- a note that is not finished

    private val drafts: File get() = NoteActivity.drafts(app)

    @Test
    fun aNoteThatWasSweptAwayIsGoneOnWith() {
        val screen = mainWith(plan())
        val main = screen.get()
        placed(main, Point2(1000.0, 1000.0))
        val c = noteOf(main)
        c.get().say(R.string.nt_text, "A crack here")
        val (code, _) = shoot(c.get())
        c.get().activityResultRegistry.dispatchResult(code, Activity.RESULT_OK, Intent())
        idle(c.get())
        assertTrue("an agent does not open a file over it", c.get().hasUnsavedEdits())
        // the person goes to another app, and Android takes this one away without a word
        c.pause().stop()
        screen.pause().stop()
        assertEquals(1, NoteDraft.left(drafts).size)
        screen.restart().resume()
        val asked = question().orEmpty()
        assertTrue(asked, "A crack here" in asked && ".dxf" in asked && main.getString(R.string.nt_photos_n, 1) in asked)
        answer(AlertDialog.BUTTON_POSITIVE)
        val next = noteOf(main).get()
        assertTrue("A crack here" in views(next).filterIsInstance<EditText>().map { it.text.toString() })
        saved(next)
        assertTrue("nothing is left of it", NoteDraft.left(drafts).isEmpty())
        until("the pin is on the sheet") { main.panel.look(); main.pins.size == 1 }
        val n = main.pins.single()
        assertEquals("A crack here" to 1, n.text to n.photos.size)
        assertEquals("where the finger was", 1000.0, n.at!!.x, 1.0)
    }

    @Test
    fun aNoteThatIsSavedOrGivenUpIsNotAskedAbout() {
        val screen = mainWith(plan())
        val main = screen.get()
        fun away(c: ActivityController<NoteActivity>) = c.pause().stop()
        fun back(): String? = screen.pause().resume().let { question() }
        placed(main, Point2(1000.0, 1000.0))
        val first = noteOf(main)
        first.get().say(R.string.nt_text, "One")
        away(first)
        first.restart().resume()
        saved(first.get())
        assertNull(back())
        // nothing was said in the end
        placed(main, Point2(2000.0, 1000.0))
        val second = noteOf(main)
        second.get().say(R.string.nt_text, "Two")
        away(second)
        second.restart().resume()
        second.get().say(R.string.nt_text, "")
        away(second)
        assertNull(back())
        // "Later" is for the next start, "Do not save" for good
        second.restart().resume()
        second.get().say(R.string.nt_text, "Three")
        away(second)
        assertNotNull(back())
        answer(AlertDialog.BUTTON_NEUTRAL)
        assertNull(back())
        assertEquals(1, NoteDraft.left(drafts).size)
        MainActivity::class.java.getDeclaredField("notesForLater").apply { isAccessible = true }.let { (it.get(null) as MutableSet<*>).clear() }
        assertNotNull(back())
        answer(AlertDialog.BUTTON_NEGATIVE)
        assertNull(back())
        assertTrue(NoteDraft.left(drafts).isEmpty())
    }

    @Test
    fun aNumberOfASessionOfAnotherProcessIsNotUsed() {
        val main = mainWith(plan()).get()
        placed(main, Point2(1000.0, 1000.0))
        val c = noteOf(main)
        // the same screen after the app was taken away: number so-and-so may be another drawing now
        val again = Intent(c.get().intent).putExtra("process", "the one before")
        val book = Robolectric.buildActivity(NoteActivity::class.java, again).setup().get().privately<NoteBook>("book")
        assertEquals(0L, book.session)
        assertTrue(c.get().privately<NoteBook>("book").session != 0L)
    }

    // ---- photographs and the voice

    /** The camera puts a photograph where it was told to. */
    private fun shoot(note: NoteActivity): Pair<Int, Uri> {
        note.press(R.string.nt_camera)
        val asked = shadowOf(note).nextStartedActivityForResult
        assertEquals(MediaStore.ACTION_IMAGE_CAPTURE, asked.intent.action)
        @Suppress("DEPRECATION") val uri = asked.intent.getParcelableExtra<Uri>(MediaStore.EXTRA_OUTPUT)!!
        app.contentResolver.openOutputStream(uri)!!.use { Bitmap.createBitmap(64, 48, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.JPEG, 90, it) }
        return asked.requestCode to uri
    }

    /** A recorder that has a microphone. */
    private class Recorder : MediaRecorder() {
        private var to = ""
        override fun setOutputFile(path: String) {
            to = path
        }
        override fun prepare() = Unit
        override fun start() = Unit
        override fun stop() = File(to).writeText("what was said")
    }

    @After
    fun noRecorder() {
        app.getSharedPreferences("notes", Context.MODE_PRIVATE).edit().clear().commit()
    }

    @Test
    fun aPhotographAndTheVoiceGoIntoTheNote() {
        VoiceRecorder.make = { Recorder() }
        val main = mainWith(plan()).get()
        placed(main, Point2(3000.0, 2000.0))
        val note = noteOf(main).get()
        val (code, _) = shoot(note)
        note.activityResultRegistry.dispatchResult(code, Activity.RESULT_OK, Intent())
        idle(note)
        assertEquals("it is seen at once", 1, views(note).filterIsInstance<ImageView>().count { it.contentDescription == note.getString(R.string.nt_photo) })
        // the microphone is asked for when it is needed, and not before
        note.press(R.string.nt_record)
        val asked = shadowOf(note).lastRequestedPermission
        assertEquals(listOf(Manifest.permission.RECORD_AUDIO), asked.requestedPermissions.toList())
        shadowOf(app).grantPermissions(Manifest.permission.RECORD_AUDIO)
        note.onRequestPermissionsResult(asked.requestCode, asked.requestedPermissions, intArrayOf(android.content.pm.PackageManager.PERMISSION_GRANTED))
        pass(3200)
        assertTrue("${textsOf(note)}", "Stop 0:03" in textsOf(note))
        views(note).filterIsInstance<TextView>().first { it.text == "Stop 0:03" }.performClick()
        assertTrue("${textsOf(note)}", "0:03" in textsOf(note))
        saved(note) // without a word
        until("the pin is on the sheet") { main.pins.size == 1 }
        val n = main.pins.single()
        assertEquals(listOf("photo-1.jpg") to listOf(SheetNote.Voice("voice-1.m4a", "0:03")), n.photos to n.voice)
        ZipFile(notes).use { zip -> assertEquals("what was said", zip.getInputStream(zip.entries().asSequence().single { it.name.endsWith("voice-1.m4a") }).readBytes().decodeToString()) }
    }

    @Test
    fun aNoteSurvivesThatAndroidTakesTheAppAwayForTheCamera() {
        val main = mainWith(plan())
        placed(main.get(), Point2(3000.0, 2000.0))
        val first = noteOf(main.get())
        first.get().say(R.string.nt_text, "Half written")
        val (code, _) = shoot(first.get())
        val state = android.os.Bundle()
        first.saveInstanceState(state)
        val file = notes
        val intent = first.get().intent
        // the process is gone: no session, no main screen
        forget()
        val again = Robolectric.buildActivity(NoteActivity::class.java, intent).setup(state)
        idle(again.get())
        assertEquals("Half written", again.get().box(R.string.nt_text).text.toString())
        again.get().activityResultRegistry.dispatchResult(code, Activity.RESULT_OK, Intent())
        idle(again.get())
        saved(again.get())
        val read = NoteBook(0L, File(file.parentFile, "plan.dxf"), 1.0).read().getOrThrow()!!.notes.single()
        assertEquals(Triple("Half written", 1, 3000.0), Triple(read.text, read.photos.size, Math.round(read.at!!.x / 100) * 100.0))
    }

    @Test
    fun whatIsNotSavedIsAskedAbout() {
        val main = mainWith(plan()).get()
        placed(main, Point2(3000.0, 2000.0))
        val note = noteOf(main).get()
        note.say(R.string.nt_text, "Something")
        note.onBackPressedDispatcher.onBackPressed()
        assertFalse(note.isFinishing)
        assertEquals(note.getString(R.string.nt_leave_ask), question())
        (ShadowDialog.getLatestDialog() as AlertDialog).getButton(AlertDialog.BUTTON_POSITIVE).performClick()
        until("it is saved") { note.isFinishing }
        until("the pin is on the sheet") { main.pins.size == 1 }
        // nothing was changed: nobody is asked
        press(main, R.id.actionMeasure, R.string.nt_title)
        views(main).first { it.contentDescription == main.getString(R.string.nt_open_it) }.performClick()
        val again = noteOf(main).get()
        until("it is read") { again.box(R.string.nt_text).text.toString() == "Something" }
        again.onBackPressedDispatcher.onBackPressed()
        assertTrue(again.isFinishing)
    }

    @Test
    fun aNoteIsAnsweredAndDone() {
        val main = mainWith(plan()).get()
        for (text in listOf("First", "Second")) {
            placed(main, Point2(if (text == "First") 2000.0 else 7000.0, 3000.0))
            noteOf(main).get().let {
                it.say(R.string.nt_text, text)
                saved(it)
            }
            until("$text is on the sheet") { main.pins.any { it.text == text } }
        }
        val first = main.pins.first()
        // an agent answers through the same drawing
        CadBridge.call(OpenDrawing.session!!, org.json.JSONObject().put("op", "edit_note").put("guid", first.guid).put("comment", "Done today").put("author", "Agent")).getOrThrow()
        until("the screen sees it") { main.panel.notes.first().comments.isNotEmpty() }
        press(main, R.id.actionMeasure, R.string.nt_title)
        views(main).first { it.contentDescription == main.getString(R.string.nt_open_it) }.performClick()
        val note = noteOf(main).get()
        until("the answer is there; ${textsOf(note)}") { textsOf(note).any { "Done today" in it && it.startsWith("Agent") } }
        note.say(R.string.nt_answer, "Thank you")
        note.press(R.string.nt_done)
        until("it is saved") { note.isFinishing }
        until("only the other one is open; ${main.pins}") { main.pins.map { it.text } == listOf("Second") }
        assertEquals("its number stays", 2, main.pins.single().number)
        press(main, R.id.actionMeasure, R.string.nt_title)
        press(main, main.getString(R.string.nt_filter_all, 2))
        assertEquals(listOf(true, false), main.pins.map { it.done })
        assertEquals(listOf("Done today", "Thank you"), main.pins.first().comments.map { it.text })
        // all of them on paper, without the drawing
        press(main, R.string.nt_report)
        until("the PDF is made") { shadowOf(main).peekNextStartedActivity() != null }
        val ask = PlotAsk.of(org.json.JSONObject(shadowOf(main).nextStartedActivity.getStringExtra("ask")!!))
        assertEquals(emptyList<String>() to PlotAsk.Notes.ALL, ask.sheets to ask.notes)
        // and as a file for another program
        press(main, R.string.nt_share)
        // 2.1 is offered first; whoever asks for 3.0 chooses it
        chooseBcf(1, android.content.DialogInterface.BUTTON_POSITIVE)
        until("it is sent") { shadowOf(main).peekNextStartedActivity() != null }
        val send = @Suppress("DEPRECATION") shadowOf(main).nextStartedActivity.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
        assertEquals("plan.bcf", @Suppress("DEPRECATION") send.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)!!.lastPathSegment)
        assertEquals("3.0", bcfOf(File(main.cacheDir, "share/plan.bcf")))
        // the choice stays, and the file can go to a folder instead
        press(main, R.string.nt_share)
        assertEquals(1, (ShadowDialog.getLatestDialog() as AlertDialog).listView.checkedItemPosition)
        chooseBcf(0, android.content.DialogInterface.BUTTON_NEUTRAL)
        until("it asks where") { shadowOf(main).peekNextStartedActivity() != null }
        val where = shadowOf(main).nextStartedActivity
        assertEquals(Intent.ACTION_CREATE_DOCUMENT to "plan.bcf", where.action to where.getStringExtra(Intent.EXTRA_TITLE))
        assertEquals("2.1", bcfOf(File(main.noBackupFilesDir, "export/plan.bcf")))
    }

    /** The row [version] of the question about BCF, and one of its buttons. */
    private fun chooseBcf(version: Int, button: Int) {
        val d = ShadowDialog.getLatestDialog() as AlertDialog
        d.listView.performItemClick(d.listView.getChildAt(version), version, version.toLong())
        d.getButton(button).performClick()
    }

    /** What a file of notes says of its version. */
    private fun bcfOf(file: File): String = java.util.zip.ZipFile(file).use { z ->
        Regex("""VersionId="([^"]+)"""").find(z.getInputStream(z.getEntry("bcf.version")).reader().readText())!!.groupValues[1]
    }

    // ---- where the notes are

    @Test
    fun aNoteOfAModelIsBesideItsFileAndNotInTheCache() {
        val file = copyOf("sikkatu-house-b.ifc", "House.ifc")
        val shown = viewerWith(file)
        val viewer = shown.get()
        val wall = viewer.model.read("find") { put("selector", "IfcWall").put("limit", 1) }.getOrThrow().getJSONArray("items").getJSONObject(0).getString("guid")
        Viewer3dActivity::class.java.getDeclaredMethod("askNote", String::class.java).apply { isAccessible = true }.invoke(viewer, wall)
        val note = noteOf(viewer).get()
        note.say(R.string.nt_text, "This wall")
        saved(note)
        assertTrue(File(folder.root, "House.bcf").isFile)
        val n = viewer.model.read("notes").getOrThrow().getJSONArray("notes").getJSONObject(0)
        assertEquals("This wall" to wall, n.getString("text") to n.getJSONArray("guids").getString(0))
        assertTrue("with its picture", n.getBoolean("snapshot"))
        // the person is back at the model: a pin stands on the wall as on a drawing, and a touch of it opens the note
        val picture = viewer.findViewById<GlSceneView>(R.id.glView)
        fun pins() = picture.privately<List<OverlayItem.Pin>>("pins")
        shown.pause().resume()
        until("the pin is there") { pins().size == 1 }
        assertEquals(1 to n.getString("guid"), pins().single().let { it.number to it.guid })
        // two on one wall do not hide each other
        viewer.model.read("add_note") { put("text", "And this").put("guids", org.json.JSONArray().put(wall)) }.getOrThrow()
        shown.pause().resume()
        until("both are there") { pins().map { it.number } == listOf(1, 2) }
        val (one, two) = pins().map { it.at }
        assertTrue("they are apart", (0..2).any { Math.abs(one[it] - two[it]) > 0.3 })
        picture.privately<(String) -> Unit>("pinTap")(pins().first().guid)
        val again = noteOf(viewer).get()
        assertTrue("${textsOf(again)}", "Note 1" in textsOf(again))
        again.press(R.string.nt_done)
        until("it is saved") { again.isFinishing }
        shown.pause().resume()
        until("a note that is done has no pin") { pins().map { it.number } == listOf(2) }
        // the notes of a model go to another program or to a folder too
        press(viewer, R.id.actionIfcEdit, R.string.ifc_notes)
        press(viewer, R.string.nt_share)
        chooseBcf(1, android.content.DialogInterface.BUTTON_POSITIVE)
        until("it is sent") { shadowOf(viewer).peekNextStartedActivity() != null }
        val send = @Suppress("DEPRECATION") shadowOf(viewer).nextStartedActivity.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
        assertEquals("House.bcf", @Suppress("DEPRECATION") send.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)!!.lastPathSegment)
        assertEquals("3.0", bcfOf(File(viewer.cacheDir, "share/House.bcf")))
        press(viewer, R.string.nt_share)
        chooseBcf(1, android.content.DialogInterface.BUTTON_NEUTRAL)
        until("it asks where") { shadowOf(viewer).peekNextStartedActivity() != null }
        assertEquals("House.bcf", shadowOf(viewer).nextStartedActivity.getStringExtra(Intent.EXTRA_TITLE))
    }

    private val Viewer3dActivity.selected: Int get() = privately("selectedId")

    @Test
    @Config(qualifiers = "w1280dp-h800dp")
    fun oneNoteOfAModelAfterAnother() {
        val file = copyOf("sikkatu-house-b.ifc", "House.ifc")
        val shown = viewerWith(file)
        val viewer = shown.get()
        val wall = viewer.model.read("find") { put("selector", "IfcWall").put("limit", 1) }.getOrThrow().getJSONArray("items").getJSONObject(0).getString("guid")
        val id = viewer.privately<Viewer3dLoader.Loaded>("loaded").mesh.idOf(wall)!!
        val picture = viewer.findViewById<GlSceneView>(R.id.glView)
        val banner = viewer.findViewById<TextView>(R.id.bannerText)
        fun pins() = picture.privately<List<OverlayItem.Pin>>("pins").size
        fun back(c: NoteActivity) {
            until("the note is left") { c.isFinishing }
            shown.pause().resume()
            worked()
        }

        // nothing is selected and there is no note yet: the button says what to do, and does it
        press(viewer, R.id.actionIfcEdit, R.string.ifc_notes)
        assertTrue("${textsOf(viewer)}", viewer.getString(R.string.ifc_notes_none) in textsOf(viewer))
        press(viewer, R.string.nt_new)
        assertEquals(viewer.getString(R.string.nt_touch_element), viewer.banner)
        assertTrue("a pin in the way is not opened", picture.throughPins)
        // "Back" and another tool end the question
        viewer.onBackPressedDispatcher.onBackPressed()
        assertFalse(viewer.privately("asksForNote"))
        press(viewer, R.id.actionIfcEdit, R.string.ifc_notes)
        press(viewer, R.string.nt_new)
        Viewer3dActivity::class.java.declaredMethods.first { it.name == "startPlacing" }.apply { isAccessible = true }.invoke(viewer, "Door", "add_preset", JSONObject(), 0.0, null)
        assertFalse(viewer.privately("asksForNote"))
        viewer.onBackPressedDispatcher.onBackPressed()
        press(viewer, R.id.actionIfcEdit, R.string.ifc_notes)
        press(viewer, R.string.nt_new)
        viewer.onPicked(0) // beside the house
        assertNull(shadowOf(viewer).nextStartedActivity)
        viewer.onPicked(id)
        noteOf(viewer).get().let { it.say(R.string.nt_text, "One"); saved(it); back(it) }
        until("its pin is there") { pins() == 1 }
        assertFalse(picture.throughPins)

        // one more on the same wall, which is selected this time
        viewer.onPicked(id)
        assertEquals(id, viewer.selected)
        press(viewer, R.id.actionIfcEdit, R.string.ifc_notes)
        assertTrue("One" in textsOf(viewer))
        press(viewer, R.string.nt_new)
        noteOf(viewer).get().let { it.say(R.string.nt_text, "Two"); saved(it); back(it) }
        until("both have a pin") { pins() == 2 }
        assertEquals("the wall is not red any more", 0, viewer.selected)
        assertTrue("the list has it at once", "Two" in textsOf(viewer))

        // a touch in the list shows the wall; the note is deleted, and nothing stays red
        views(viewer).first { it.contentDescription == viewer.getString(R.string.nt_row, 1, "One") }.performClick()
        assertEquals(id, viewer.selected)
        assertTrue("and nothing else of the model changes", viewer.privately<ViewFilter>("viewFilter").isEmpty)
        for (left in 1 downTo 0) {
            picture.privately<(String) -> Unit>("pinTap")(picture.privately<List<OverlayItem.Pin>>("pins").first().guid)
            noteOf(viewer).get().let {
                press(it, R.string.nt_delete)
                answer(AlertDialog.BUTTON_POSITIVE)
                back(it)
            }
            until("its pin is gone") { pins() == left }
            assertEquals(0, viewer.selected)
        }
        press(viewer, R.string.nt_new)
        viewer.onPicked(id)
        noteOf(viewer).get().let { it.say(R.string.nt_text, "Three"); saved(it); back(it) }
        until("a note after all were deleted") { pins() == 1 }

        // what the program says is beside the open panel, not under it
        press(viewer, R.id.actionIfcEdit, R.string.ifc_notes)
        Viewer3dActivity::class.java.getDeclaredMethod("showBanner", String::class.java).apply { isAccessible = true }.invoke(viewer, "Said")
        val panel = viewer.findViewById<View>(R.id.sidePanel)
        assertEquals(View.VISIBLE, panel.visibility)
        assertTrue(banner.translationX <= -panel.layoutParams.width / 2f && banner.elevation > panel.elevation)
        viewer.findViewById<View>(R.id.panelClose).performClick()
        until("the panel has gone") { panel.visibility == View.GONE }
        assertEquals("and in the middle again without the panel", 0f, banner.translationX, 0f)
        banner.performClick()
        assertEquals("a touch takes it away", View.GONE, banner.visibility)
    }

    /** Beside the list there is no room for the model on a phone: the list goes away when a note is touched in it. */
    @Test
    @Config(qualifiers = "w360dp-h780dp")
    fun onAPhoneTheWallOfANoteIsNotUnderTheList() {
        val file = copyOf("sikkatu-house-b.ifc", "House.ifc")
        val shown = viewerWith(file)
        val viewer = shown.get()
        val wall = viewer.model.read("find") { put("selector", "IfcWall").put("limit", 1) }.getOrThrow().getJSONArray("items").getJSONObject(0).getString("guid")
        viewer.onPicked(viewer.privately<Viewer3dLoader.Loaded>("loaded").mesh.idOf(wall)!!)
        press(viewer, R.id.actionIfcEdit, R.string.ifc_notes)
        press(viewer, R.string.nt_new)
        noteOf(viewer).get().let {
            it.say(R.string.nt_text, "One")
            saved(it)
            until("the note is left") { it.isFinishing }
        }
        shown.pause().resume()
        until("it is in the list") { "One" in textsOf(viewer) }
        views(viewer).first { it.contentDescription == viewer.getString(R.string.nt_row, 1, "One") }.performClick()
        until("the list has gone") { viewer.findViewById<View>(R.id.sidePanel).visibility == View.GONE }
        assertTrue(viewer.selected != 0)
    }

    @Test
    fun theNotesGoWithTheirDrawing() {
        val store = FileLibraryStore(app)
        val dir = store.drawingsDirectory()
        val first = plan().copyTo(File(dir, "a.dxf"), overwrite = true)
        val second = plan().copyTo(File(dir, "a.edited.dxf"), overwrite = true)
        val bcf = File(dir, "a.bcf").apply { writeText("notes") }
        listOf(first, second).forEach { store.registerDrawing(it) }
        val zip = File(folder.root, "mine.zip")
        store.zipOwnFiles(zip)
        assertEquals(1, ZipFile(zip).use { z -> z.entries().asSequence().count { it.name == "a.bcf" } })
        fun drop(f: File) = assertTrue(store.deleteManagedFile(store.getRecentFiles().first { it.localPath == f.absolutePath }))
        drop(first)
        assertTrue("the edited copy has the same notes", bcf.isFile)
        drop(second)
        assertFalse(bcf.isFile)
        // the archive brings them back to where the core looks for them
        val back = store.importArchiveToManagedStorage(app.contentResolver, Uri.fromFile(zip), "mine.zip").map { File(it.localPath!!) }
        assertNotNull(back.firstOrNull { it.name == "a.dxf" })
        assertEquals("notes", File(back.first().parentFile, "a.bcf").readText())
    }
}
