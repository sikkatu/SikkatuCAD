// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.app.Dialog
import android.content.DialogInterface.BUTTON_NEGATIVE
import android.content.DialogInterface.BUTTON_POSITIVE
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.view.View
import android.widget.CheckBox
import android.widget.EditText
import android.widget.ImageView
import android.widget.TextView
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import java.io.File
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.shadows.ShadowDialog

/** A house sketch on the main screen, the picture under it, and the answer to a sheet of plans. */
class SketchScreenTest : ScreenTest() {

    private val sketch get() = copyOf("sikkatu-p01.dxf", "house.dxf")

    private val info: HouseSketch.Info get() = HouseSketch.read(OpenDrawing.editor!!.sketch().getOrThrow())

    private fun room(name: String, storey: Int = 1): HouseSketch.Room = info.rooms.single { it.name == name && it.storey == storey }

    private fun middle(r: HouseSketch.Room) = Point2((r.box.minX + r.box.maxX) / 2, (r.box.minY + r.box.maxY) / 2)

    /** A finger touches the place [p] of the drawing. */
    private fun MainActivity.touch(p: Point2) {
        onCanvasTap(p.x, p.y, 50.0)
        worked()
        pass(200)
    }

    private val MainActivity.panel: String get() = findViewById<TextView>(R.id.sideTitle).text.toString()

    private fun words(screen: Activity): List<String> = views(screen).filterIsInstance<TextView>().map { it.text.toString() }

    private fun words(dialog: Dialog): List<String> = views(dialog.window!!.decorView).filterIsInstance<TextView>().map { it.text.toString() }

    /** Chooses a row of the list on the screen. */
    private fun pick(row: String) {
        val list = (ShadowDialog.getLatestDialog() as AlertDialog).listView
        val i = (0 until list.adapter.count).first { list.adapter.getItem(it).toString() == row }
        shadowOf(list).performItemClick(i)
        pass(50)
        worked()
    }

    private fun box(caption: String): EditText {
        val all = views(ShadowDialog.getLatestDialog().window!!.decorView)
        val at = all.indexOfFirst { it is TextView && it !is EditText && it.text.toString().startsWith(caption) }
        assertTrue("a box \"$caption\"", at >= 0)
        return all.drop(at).filterIsInstance<EditText>().first()
    }

    private fun typed(key: String, value: String, screen: MainActivity) {
        val card: LivePanel = screen.privately("livePanel")
        card.privately<Map<String, EditText>>("boxes").getValue(key).setText(value)
    }

    // ---- a room as a whole

    @Test
    fun aTouchInARoomOpensItAndItMovesWithAllItHas() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(sketch).get()
        val before = room("Кухня")
        assertTrue("it has a name, doors and a window", before.parts.size >= 3)
        screen.touch(Point2(before.box.minX + 700, before.box.minY + 700))
        assertEquals("Room “Кухня”", screen.panel)
        press(screen, R.string.sk_room_move)
        typed("dx", "6000", screen)
        press(screen, R.string.ed_apply)
        val after = room("Кухня")
        assertEquals(before.box.minX + 6000, after.box.minX, 1e-6)
        assertEquals("the same doors and windows", before.parts, after.parts)
        assertEquals("the panel of the room is back", "Room “Кухня”", screen.panel)
        press(screen, R.string.ed_close)
        screen.findViewById<View>(R.id.btnUndo).performClick()
        worked()
        assertEquals("one step of the history", before.box, room("Кухня").box)
    }

    @Test
    fun theNameOfARoomIsTheRoomAndCanBeChanged() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(sketch).get()
        val before = room("Гостиная")
        val label = OpenDrawing.document!!.entities.filterIsInstance<DxfText>().first { it.handle == before.label }
        screen.touch(label.position)
        assertEquals("Room “Гостиная”", screen.panel)
        press(screen, R.string.sk_room_rename)
        pick("Office")
        assertEquals("office", room("Office").kind)
        assertEquals("Room “Office”", screen.panel)
        press(screen, R.string.sk_room_outline)
        assertEquals("the outline is an object still", screen.getString(R.string.ed_selected), screen.panel)
    }

    @Test
    fun aRoomIsTurnedMirroredCopiedAndDeletedWhole() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(sketch).get()
        val rooms = info.rooms.size
        val before = room("Кухня")
        screen.touch(Point2(before.box.minX + 700, before.box.minY + 700))
        press(screen, R.string.sk_room_turn)
        pick("A quarter to the left")
        val turned = room("Кухня")
        assertEquals(before.box.width, turned.box.height, 1e-6)
        assertEquals(before.parts, turned.parts)
        press(screen, R.string.sk_room_mirror)
        pick("Left becomes right")
        assertEquals(before.parts, room("Кухня").parts)
        press(screen, R.string.sk_room_copy)
        press(screen, R.string.ed_apply)
        assertEquals(rooms + 1, info.rooms.size)
        assertEquals("two of the name", 2, info.rooms.count { it.name == "Кухня" })
        press(screen, R.string.sk_room_delete)
        assertEquals(rooms, info.rooms.size)
        assertEquals("the copy took nothing of the first one", before.parts, room("Кухня").parts)
    }

    // ---- a storey

    @Test
    fun aStoreyIsCopiedAfterAQuestionWhenTheOtherOneIsNotEmpty() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(sketch).get()
        val first = info.rooms.filter { it.storey == 1 }.map { it.name }.sorted()
        press(screen, R.id.actionMeasure, R.string.s0198)
        press(screen, R.string.sk_copy_storey)
        answer(BUTTON_POSITIVE) // the empty third storey is offered first
        assertEquals(first, info.rooms.filter { it.storey == 3 }.map { it.name }.sorted())
        assertEquals("the copy is on the screen", 3, OpenDrawing.sketchStorey)
        assertTrue(screen.status, screen.status.startsWith("Storey 1 is copied to storey 3."))
        assertTrue(screen.status, "doors to the street" in screen.status)

        // what lies under a storey is seen and not touched: the rooms of both are at the same place
        screen.touch(middle(room("Гостиная", 3)))
        assertEquals("Гостиная", info.rooms.single { it.handle == screen.privately<String?>("selectedHandle") && it.storey == 3 }.name)

        press(screen, R.id.actionMeasure, R.string.s0198)
        press(screen, R.string.sk_copy_storey)
        answer(BUTTON_POSITIVE)
        assertEquals("the other storeys have a plan", "Storey 1 already has a plan. Put the copy in its place? Undo brings the old plan back.", question())
        answer(BUTTON_NEGATIVE)
        assertEquals(1, OpenDrawing.editor!!.sketch().getOrThrow().getJSONArray("rooms").let { a -> (0 until a.length()).count { a.getJSONObject(it).let { r -> r.getInt("storey") == 1 && r.getJSONObject("label").getString("text") == "Кухня" } } })
    }

    // ---- the picture under the sheet

    /** A scan of 400 x 300 pixels, white as paper. */
    private fun scan(): File {
        val b = Bitmap.createBitmap(400, 300, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.WHITE) }
        return File(folder.root, "scan.png").apply { outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) } }
    }

    private fun MainActivity.underlay(): Underlay? = canvas.backdrop.picture?.place

    private fun MainActivity.give(file: File) {
        press(this, R.string.ul_pick)
        val asked = shadowOf(this).nextStartedActivityForResult
        assertEquals(Intent.ACTION_OPEN_DOCUMENT, asked.intent.action)
        choose(this, asked, file)
    }

    @Test
    fun aScanLiesUnderTheSketchToScaleAndStays() {
        AppLanguageContext.save(app, "en")
        val file = sketch
        val c = mainWith(file)
        val screen = c.get()
        press(screen, R.id.actionMeasure, R.string.s0198)
        press(screen, R.string.ul_title)
        assertEquals("Underlay of storey 1", screen.panel)
        screen.give(scan())
        val placed = screen.underlay()!!
        assertFalse(placed.scaled)
        assertTrue("it is said that the scale is missing", words(screen).any { it == screen.getString(R.string.ul_no_scale) })

        press(screen, R.string.ul_scale)
        val tool: DrawTool = screen.privately("drawing")
        assertFalse("the line goes over the picture, not to the corners of the drawing", tool.snaps)
        tool.points += listOf(placed.toSheet(100.0, 100.0), placed.toSheet(300.0, 100.0))
        press(screen, R.string.ul_scale_next)
        box("How long").setText("8000")
        answer(BUTTON_POSITIVE)
        val scaled = screen.underlay()!!
        assertTrue(scaled.scaled)
        assertEquals("200 pixels are 8 m", 40.0, scaled.unit, 1e-6)
        assertTrue("16 × 12 m: ${words(screen)}", words(screen).any { it == "To scale: the picture is 16 × 12 m" || it == "To scale: the picture is 16.00 × 12.00 m" })

        // another storey has no picture; the first one has it again, and so has the screen after the drawing was closed
        press(screen, R.id.actionMeasure, R.string.s0198)
        press(screen, screen.getString(R.string.sk_storey_n, 2))
        assertNull(screen.underlay())
        press(screen, screen.getString(R.string.sk_storey_n, 1))
        assertEquals(scaled, screen.underlay())
        val uri = OpenDrawing.uri!!
        c.pause().stop().destroy()
        forget()
        val again = main(Intent(app, MainActivity::class.java).setData(uri).putExtra(MainActivity.EXTRA_OPEN_STORED, true)).get()
        until("the picture is there again") { worked(); again.underlay() == scaled }
        assertEquals("nothing of it is in the drawing", objectsIn(file), shown)

        press(again, R.id.actionMeasure, R.string.s0198)
        press(again, R.string.ul_title)
        press(again, R.string.ul_remove)
        answer(BUTTON_POSITIVE)
        assertNull(again.underlay())
        assertEquals(emptyList<File>(), File(app.filesDir, "underlays").walkTopDown().filter { it.isFile }.toList())
    }

    @Test
    fun theScanIsCarriedByTheFingerAndGoesBackWhenThePersonLeaves() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(sketch).get()
        press(screen, R.id.actionMeasure, R.string.s0198)
        press(screen, R.string.ul_title)
        screen.give(scan())
        val before = screen.underlay()!!
        press(screen, R.string.ul_move)
        typed("dx", "2500", screen)
        assertEquals(before.corner.x + 2500, screen.underlay()!!.corner.x, 1e-6)
        screen.onBackPressedDispatcher.onBackPressed()
        pass(200)
        assertEquals("Back leaves it where it was", before, screen.underlay())
        // the panel of the picture is there again each time: its scale is set from it, and it was three presses away
        assertEquals("Underlay of storey 1", screen.panel)
        press(screen, R.string.ul_move)
        press(screen, R.string.s0134)
        press(screen, R.string.ul_move)
        typed("deg", "90", screen)
        press(screen, R.string.ed_apply)
        press(screen, R.string.ul_scale)
        screen.privately<DrawTool>("drawing").points += listOf(before.toSheet(0.0, 0.0), before.toSheet(100.0, 0.0))
        press(screen, R.string.ul_scale_next)
        answer(BUTTON_NEGATIVE)
        assertEquals("no length is given: the scale can be set again", "Underlay of storey 1", screen.panel)
        screen.findViewById<View>(R.id.panelClose).performClick()
        pass(200)
        press(screen, R.id.actionMeasure, R.string.ul_title)
        assertEquals("it is in the tools at once", "Underlay of storey 1", screen.panel)
        assertEquals(90.0, screen.underlay()!!.angle, 1e-9)
        assertEquals("it is written down", 90.0, UnderlayStore(File(app.filesDir, "underlays")).of(OpenDrawing.uri.toString()).single().angle, 1e-9)
    }

    @Test
    fun aPictureThatIsOpenedBecomesASketchWithIt() {
        AppLanguageContext.save(app, "en")
        val screen = main(viewOf(scan())).get()
        assertEquals(screen.getString(R.string.ul_not_a_drawing), question())
        answer(BUTTON_POSITIVE)
        until("a sketch with the picture under it") { worked(); screen.underlay() != null }
        assertEquals("scan.dxf", OpenDrawing.fileName)
        assertTrue(HouseSketch.isSketch(OpenDrawing.document!!.layers))
        assertEquals("Underlay of storey 1", screen.panel)
    }

    /** Android takes the app away while the person looks for the file. */
    @Test
    fun aScanThatWasChosenWhileTheAppWasGoneIsNotLost() {
        AppLanguageContext.save(app, "en")
        val c = mainWith(sketch)
        press(c.get(), R.id.actionMeasure, R.string.s0198)
        press(c.get(), R.string.ul_title)
        press(c.get(), R.string.ul_pick)
        val asked = shadowOf(c.get()).nextStartedActivityForResult
        val state = Bundle()
        c.saveInstanceState(state).pause().stop().destroy()
        forget()
        val next = Robolectric.buildActivity(MainActivity::class.java, c.get().intent).create(state)
        next.get().activityResultRegistry.dispatchResult(asked.requestCode, Activity.RESULT_OK, Intent().setData(Uri.fromFile(scan())))
        next.start().resume().visible()
        until("the picture is under the drawing") { worked(); next.get().underlay() != null }
        assertEquals("house.dxf", OpenDrawing.fileName)
    }

    /** A PDF of three pages of one size, or one with a password. */
    private fun pdf(locked: Boolean = false): File {
        UnderlayPictures.open = {
            if (locked) throw SecurityException("password required or incorrect password")
            object : UnderlayPictures.Pages {
                override val count = 3
                override fun page(index: Int, max: Int): Bitmap = Bitmap.createBitmap(max, max * 3 / 4, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.WHITE) }
                override fun close() = Unit
            }
        }
        return File(folder.root, "plans.pdf").apply { writeText("%PDF-1.4") }
    }

    private val openPdf = UnderlayPictures.open

    @After
    fun theReaderOfPdfsIsTheRealOneAgain() {
        UnderlayPictures.open = openPdf
    }

    private fun turnPage(screen: Activity, @StringRes way: Int) {
        views(ShadowDialog.getLatestDialog().window!!.decorView).single { it.contentDescription == screen.getString(way) }.performClick()
        worked()
    }

    private fun MainActivity.scale(length: Int) {
        press(this, R.string.ul_scale)
        val u = underlay()!!
        privately<DrawTool>("drawing").points += listOf(u.toSheet(0.0, 0.0), u.toSheet(u.width.toDouble(), 0.0))
        press(this, R.string.ul_scale_next)
        box("How long").setText("$length")
        answer(BUTTON_POSITIVE)
    }

    @Test
    fun aPageOfAPdfIsChosenAndTheNextStoreyTakesItsScale() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(sketch).get()
        press(screen, R.id.actionMeasure, R.string.s0198)
        press(screen, R.string.ul_title)
        val file = pdf()
        screen.give(file)
        val seen = { words(ShadowDialog.getLatestDialog()) }
        assertTrue("${seen()}", "1 of 3" in seen())
        turnPage(screen, R.string.ul_page_before) // there is none before the first
        turnPage(screen, R.string.ul_page_next)
        assertTrue("${seen()}", "2 of 3" in seen())
        answer(BUTTON_POSITIVE)
        screen.scale(20_000)
        val first = screen.underlay()!!
        assertEquals(20_000.0, first.unit * first.width, 1e-6)

        press(screen, R.id.actionMeasure, R.string.s0198)
        press(screen, screen.getString(R.string.sk_storey_n, 2))
        press(screen, R.string.ul_title)
        screen.give(file)
        turnPage(screen, R.string.ul_page_next)
        turnPage(screen, R.string.ul_page_next)
        answer(BUTTON_POSITIVE)
        val second = screen.underlay()!!
        assertEquals(2, second.storey)
        assertTrue("nothing is left to set", second.scaled)
        assertEquals(Triple(first.unit, first.corner, first.angle), Triple(second.unit, second.corner, second.angle))
        assertEquals(screen.getString(R.string.ul_added_scaled), screen.status)
        assertEquals("nothing is left in the cache", 0, File(app.cacheDir, "underlay").listFiles().orEmpty().size)
    }

    @Test
    fun aPdfWithAPasswordSaysSo() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(sketch).get()
        press(screen, R.id.actionMeasure, R.string.s0198)
        press(screen, R.string.ul_title)
        screen.give(pdf(locked = true))
        assertEquals(screen.getString(R.string.ul_locked), question())
    }

    @Test
    fun aFileThatIsNoPictureIsRefusedInWords() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(sketch).get()
        press(screen, R.id.actionMeasure, R.string.s0198)
        press(screen, R.string.ul_title)
        screen.give(File(folder.root, "broken.pdf").apply { writeText("%PDF-1.4 and nothing more") })
        assertNull(screen.underlay())
        assertTrue(question().orEmpty(), question()!!.startsWith("The file could not be read"))
    }

    // ---- the answer to a sheet of plans

    /** The main screen with a file of the exchange folder, as the Inbox opens it. */
    private fun fromTheInbox(name: String): ActivityController<MainActivity> {
        val c = main()
        c.newIntent(ForegroundTracker.intentFor(c.get(), ShowRequest(name, null, emptyList(), emptyList())))
        opened(name.substringAfterLast('/'))
        worked()
        return c
    }

    private fun star(screen: Activity, words: String) {
        views(screen).filterIsInstance<ImageView>().single { it.contentDescription == words }.performClick()
        worked()
    }

    @Test
    fun aSheetOfPlansIsAnsweredBesideIt() {
        AppLanguageContext.save(app, "en")
        val file = published("sikkatu-variants.dxf", "house/variants.dxf")
        val c = fromTheInbox("house/variants.dxf")
        val screen = c.get()
        assertTrue(screen.getString(R.string.an_asked), words(screen).contains(screen.getString(R.string.an_asked)))
        press(screen, R.string.an_answer)
        star(screen, "Вариант c1: 4 of 5")
        star(screen, "Вариант c2: 2 of 5")
        press(screen, R.string.an_choose) // the first of the two
        press(screen, R.string.an_note_add)
        val sheet = PlanSheet.of(OpenDrawing.document!!)!!
        val bedroom = sheet.variants[0].rooms.first { it.storey == 2 }
        screen.touch(bedroom.at)
        val title = "Variant c1, storey 2, near “${bedroom.text}”"
        assertTrue(title, views(ShadowDialog.getLatestDialog().window!!.decorView).any { it is TextView && it.text.toString() == title })
        box("What to change").setText("a wider window")
        answer(BUTTON_POSITIVE)
        val answered = File(file.parentFile, "variants.answer.json")
        assertFalse("nothing goes before it is sent", answered.exists())

        // the draft is there when the sheet is opened again
        c.pause().stop().destroy()
        forget()
        val again = fromTheInbox("house/variants.dxf").get()
        assertTrue(words(again).contains(again.getString(R.string.an_state_draft)))
        press(again, R.string.an_answer)
        press(again, R.string.an_send)
        assertEquals("Sent: house/variants.answer.json", again.status)
        val o = JSONObject(answered.readText())
        assertEquals(sheet.run, o.getString("run"))
        assertEquals("c1", o.getString("choice"))
        assertEquals(ApiRouter.sha256(file), o.getJSONObject("sheet").getString("sha256"))
        assertEquals(listOf(4, 2), (0..1).map { o.getJSONArray("variants").getJSONObject(it).getInt("score") })
        assertEquals("a wider window", o.getJSONArray("notes").getJSONObject(0).getString("text"))
        assertTrue(o.getString("text").contains("Build variant c1."))
        assertTrue(words(again).contains(again.getString(R.string.an_state_sent)))
    }

    /** The words that the sheet draws now. */
    private fun drawn(screen: MainActivity): List<String> {
        val c = Canvas(Bitmap.createBitmap(screen.canvas.width, screen.canvas.height, Bitmap.Config.ARGB_8888))
        screen.canvas.draw(c)
        return shadowOf(c).let { s -> (0 until s.textHistoryCount).map { s.getDrawnTextEvent(it).text } }
    }

    @Test
    fun theSizesAreThoseOfTheWholeDrawingAndEveryOneIsSaidOnce() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(sketch).get()
        val sides = { drawn(screen).filter { it.endsWith(" m") } }
        assertTrue("the sides of the rooms: ${drawn(screen)}", sides().size >= 5)
        screen.findViewById<View>(R.id.autoDimensionChip).performClick()
        val whole = "Overall size: Width 20,000 mm · Height 30,000 mm"
        assertEquals(whole, screen.status)
        val all = drawn(screen)
        assertTrue("$all", all.containsAll(listOf("Width 20,000 mm", "Height 30,000 mm", "Кухня")))
        assertTrue("the rooms, to a millimetre: $all", all.count { it.length == 5 && it[1] == ',' } >= 10)
        assertEquals("the sides are not said again in metres", emptyList<String>(), sides())
        assertFalse("the arrow to the north has no size: $all", "2,500" in all)
        assertEquals("a name is written once", 1, all.count { it == "Холл" })
        // a part of the sheet is looked at: the drawing is as big as it was
        screen.canvas.showArea(RectBounds(3500.0, 3500.0, 16000.0, 14000.0))
        press(screen, R.id.actionMeasure, R.string.s0181)
        press(screen, R.string.s0181)
        assertEquals(whole, screen.status)
        assertFalse(drawn(screen).any { it.startsWith("Width 12,500") })
        // and it grows with what is drawn, whatever its header said
        OpenDrawing.editor!!.sketchAdd(HouseSketch.params(HouseSketch.Tool.ROOM, 1, listOf(Point2(20000.0, 0.0), Point2(24000.0, 5000.0)), "hall", "Hall")!!).getOrThrow()
        until("the room is there") { pass(1000); worked(); screen.canvas.autoDimensionSummary() == "Width 24,000 mm · Height 30,000 mm" }
    }

    @Test
    fun theSizesOfARealSheetAreAllReadable() {
        // how many of the four looks at the file have to show at least ten sizes: the last one of the sketch is at a corner of its plot
        for ((file, full) in listOf("sikkatu-variants.dxf" to 4, "sikkatu-p01.dxf" to 3)) {
            mainWith(copyOf(file, file)).get()
            val doc = OpenDrawing.document!!
            val b = doc.entityBounds
            val sizes = SheetSizes(SheetSizes.sidesOf(doc.entities, Point2(b.minX + b.width / 2, b.minY + b.height / 2)), number = { DrawingUnits.along(it, doc.units) })
            var looks = 0
            for (k in listOf(0.02, 0.05, 0.1, 0.2)) {
                val screen = SketchNumbersTest.screen(k, 1300, 800, Point2(b.minX, b.minY))
                val all = sizes.on(screen, emptyList())
                if (all.size >= 10) looks++
                val boxes = all.map { MarkBox.of(it.mark, screen) }
                for (i in boxes.indices) for (j in 0 until i) assertFalse("$file at $k: ${all[i].mark.text} over ${all[j].mark.text}", boxes[i].meets(boxes[j]))
            }
            assertTrue("$file: $looks", looks >= full)
        }
    }

    @Test
    fun theStripOfTheAnswerGivesWayToWhatIsDoneOnTheSheet() {
        AppLanguageContext.save(app, "en")
        val screen = mainWith(copyOf("sikkatu-variants.dxf", "variants.dxf")).get()
        val asked = { words(screen).contains(screen.getString(R.string.an_asked)) }
        assertTrue(asked())
        press(screen, R.id.actionMeasure, R.string.s0184)
        screen.findViewById<View>(R.id.panelClose).performClick()
        pass(200)
        assertFalse("a distance is measured", asked())
        screen.onBackPressedDispatcher.onBackPressed()
        pass(200)
        assertTrue(asked())
        press(screen, R.string.an_answer)
        press(screen, R.string.an_note_add)
        assertTrue(words(screen).contains(screen.getString(R.string.an_note_where)))
        assertFalse("one strip at a time", asked())
        screen.onBackPressedDispatcher.onBackPressed()
        pass(200)
        assertFalse(words(screen).contains(screen.getString(R.string.an_note_where)))
        assertTrue(asked())
    }

    @Test
    fun anEmptyAnswerIsNotSentAndOneFromElsewhereIsShared() {
        AppLanguageContext.save(app, "en")
        ApiRuntime.apiDir(app).listFiles()?.forEach { it.deleteRecursively() }
        val screen = mainWith(copyOf("sikkatu-variants.dxf", "variants.dxf")).get()
        press(screen, R.string.an_answer)
        press(screen, R.string.an_send)
        assertEquals(screen.getString(R.string.an_nothing), screen.status)
        press(screen, R.string.an_choose)
        while (shadowOf(screen).nextStartedActivity != null) Unit
        press(screen, R.string.an_send)
        @Suppress("DEPRECATION")
        val send = shadowOf(screen).nextStartedActivity.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!!
        assertTrue(send.getStringExtra(Intent.EXTRA_TEXT)!!.contains("Build variant c1."))
        @Suppress("DEPRECATION")
        assertTrue(send.getParcelableExtra<Uri>(Intent.EXTRA_STREAM).toString().endsWith("/variants.answer.json"))
        assertFalse("the person may leave the list of apps again", AnswerDrafts(File(app.filesDir, "answers")).of(PlanSheet.of(OpenDrawing.document!!)!!.run).sent)
    }
}
