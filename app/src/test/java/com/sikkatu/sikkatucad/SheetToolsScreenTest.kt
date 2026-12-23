// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.widget.EditText
import android.widget.TextView
import java.io.File
import java.util.zip.ZipFile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The tools of the sheet as a finger uses them: what they show before the edit, what the edit leaves, and what undo gives back. */
class SheetToolsScreenTest : ScreenTest() {

    private fun line(h: Int, a: Point2, b: Point2, layer: String = "WALLS") =
        "0\nLINE\n5\n${h.toString(16).uppercase()}\n100\nAcDbEntity\n8\n$layer\n100\nAcDbLine\n10\n${a.x}\n20\n${a.y}\n30\n0\n11\n${b.x}\n21\n${b.y}\n31\n0\n"

    private fun text(h: Int, at: Point2, words: String) =
        "0\nTEXT\n5\n${h.toString(16).uppercase()}\n100\nAcDbEntity\n8\nNOTES\n100\nAcDbText\n10\n${at.x}\n20\n${at.y}\n30\n0\n40\n40\n1\n$words\n100\nAcDbText\n"

    private fun file(objects: String, blocks: String = "") = File(folder.root, "tools.dxf").apply {
        writeText(
            "0\nSECTION\n2\nHEADER\n9\n\$ACADVER\n1\nAC1015\n9\n\$INSUNITS\n70\n4\n9\n\$HANDSEED\n5\nFFFF\n0\nENDSEC\n" +
                "0\nSECTION\n2\nBLOCKS\n${blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n${objects}0\nENDSEC\n0\nEOF\n",
        )
    }

    /** A level line of 1000 mm and two that cross it at 300 and 700, in a frame that keeps the sheet where it is. */
    private fun crossing(): File = file(
        line(0x100, Point2(0.0, 0.0), Point2(1000.0, 0.0)) + line(0x101, Point2(300.0, -200.0), Point2(300.0, 200.0)) +
            line(0x102, Point2(700.0, -200.0), Point2(700.0, 200.0)) + line(0x103, Point2(-200.0, -500.0), Point2(1200.0, -500.0)) +
            line(0x104, Point2(-200.0, 500.0), Point2(1200.0, 500.0)),
    )

    private fun p(x: Double, y: Double) = Point2(x, y)

    private val MainActivity.words: List<String> get() = views(this).filterIsInstance<TextView>().map { it.text.toString() }

    private val MainActivity.tools: SheetTools get() {
        val f = MainActivity::class.java.getDeclaredMethod("getTools").apply { isAccessible = true }
        return f.invoke(this) as SheetTools
    }

    /** Everything the finger has asked the core, and all that was asked because of the answers, is done and shown. */
    private fun settled() = repeat(3) {
        var done = false
        LiveAnswers().ask(LiveAnswers.Stroke(), passing = false, {}) { done = true }
        until("the finger has its answers") { done }
        worked()
    }

    /** A button of the first panel of tools. */
    private fun MainActivity.button(label: Int) = press(this, R.id.actionMeasure, label)

    private fun MainActivity.tool(label: Int) {
        button(label)
        until("the tool is on; ${words}") { tools.isOn }
    }

    /** What the tool shows now: the lines that would go and those that would come. */
    private fun MainActivity.shapes(which: String): List<PickShape> = SheetTool::class.java.getDeclaredField(which).apply { isAccessible = true }.get(tools.active) as List<PickShape>

    /** The finger is on the sheet and does not leave it. */
    private fun DxfCanvasView.hold(vararg points: Point2, held: Long = 0) {
        val down = SystemClock.uptimeMillis()
        val at = points.map { pixel(it) }
        fun touch(action: Int, to: Pair<Float, Float>, time: Long) = MotionEvent.obtain(down, time, action, to.first, to.second, 0).let { onTouchEvent(it); it.recycle() }
        touch(MotionEvent.ACTION_DOWN, at.first(), down)
        pass(held + 1)
        at.drop(1).forEach { touch(MotionEvent.ACTION_MOVE, it, down + held + 10) }
    }

    private fun DxfCanvasView.lift(at: Point2) = pixel(at).let { (x, y) ->
        val now = SystemClock.uptimeMillis()
        val e = MotionEvent.obtain(now, now, MotionEvent.ACTION_UP, x, y, 0)
        onTouchEvent(e)
        e.recycle()
    }

    private val lengths: List<Double> get() = OpenDrawing.document!!.entities.filterIsInstance<DxfLine>().map { Math.hypot(it.end.x - it.start.x, it.end.y - it.start.y) }.sorted()

    private fun edited(before: Long, what: String) {
        until(what) { OpenDrawing.lastRev != before }
        settled()
    }

    /** The arrow over the sheet: the tool stays. */
    private fun undo(screen: MainActivity) {
        val before = OpenDrawing.lastRev
        screen.findViewById<View>(R.id.btnUndo).performClick()
        edited(before, "the step is undone")
    }

    private fun field(screen: MainActivity, value: String, index: Int = 0) {
        val box = views(screen).filterIsInstance<EditText>()[index]
        box.requestFocus()
        box.setText(value)
        settled()
    }

    @Test
    fun aTapCutsAPieceAndTheCardStays() {
        val screen = mainWith(crossing()).get()
        screen.tool(R.string.tool_trim)
        screen.canvas.hold(p(500.0, 0.0))
        until("the piece that goes is shown") { screen.shapes("gone").isNotEmpty() }
        val gone = screen.shapes("gone").single() as PickShape.Line
        assertEquals(listOf(300.0, 700.0), listOf(gone.x0, gone.x1).sorted())
        assertEquals("nothing is done yet", 5, shown)
        val before = OpenDrawing.lastRev
        screen.canvas.lift(p(500.0, 0.0))
        edited(before, "the piece is cut")
        assertEquals(6, shown)
        assertEquals(listOf(300.0, 300.0), lengths.take(2))
        assertTrue("the tool is ready for the next one", screen.tools.isOn && "Trim" in screen.words)

        // the way of a finger cuts all that it crosses, one step of the history
        val step = OpenDrawing.lastRev
        screen.canvas.finger(p(200.0, 100.0), p(400.0, 100.0), p(600.0, 100.0), p(800.0, 100.0))
        edited(step, "both are cut")
        assertEquals(6, shown)
        assertEquals(listOf(200.0, 200.0, 300.0, 300.0), lengths.take(4))
        undo(screen)
        assertEquals(listOf(300.0, 300.0, 400.0, 400.0), lengths.take(4))

        // a place with nothing says so, and Back puts the tool away
        screen.canvas.finger(p(500.0, 250.0))
        until("the card says why; ${screen.words}") { "there is no line at this place" in screen.words }
        screen.onBackPressedDispatcher.onBackPressed()
        assertFalse(screen.tools.isOn)
        assertFalse("Trim" in screen.words)
    }

    @Test
    fun anEndIsDrawnOnToTheNextLine() {
        val screen = mainWith(file(line(0x100, p(0.0, 0.0), p(400.0, 0.0)) + line(0x101, p(900.0, -300.0), p(900.0, 300.0)) + line(0x102, p(0.0, 600.0), p(1000.0, 600.0)))).get()
        screen.tool(R.string.tool_extend)
        val before = OpenDrawing.lastRev
        screen.canvas.finger(p(380.0, 0.0))
        edited(before, "the line is longer")
        assertEquals(listOf(600.0, 900.0, 1000.0), lengths)
    }

    @Test
    fun aCornerIsRoundedByOneTouch() {
        val screen = mainWith(file(line(0x100, p(60.0, 0.0), p(1000.0, 0.0)) + line(0x101, p(0.0, 60.0), p(0.0, 1000.0)))).get()
        screen.tool(R.string.tool_fillet)
        field(screen, "200")
        val before = OpenDrawing.lastRev
        screen.canvas.finger(p(20.0, 20.0))
        edited(before, "the corner is round; ${screen.words}")
        val arc = OpenDrawing.document!!.entities.filterIsInstance<DxfArc>().single()
        assertEquals(200.0, arc.radius, 1e-6)
        assertEquals(p(200.0, 200.0), arc.center.let { p(Math.rint(it.x), Math.rint(it.y)) })
        undo(screen)
        press(screen, "Cut corner")
        field(screen, "300", 0)
        field(screen, "400", 1)
        val step = OpenDrawing.lastRev
        screen.canvas.finger(p(20.0, 20.0))
        edited(step, "the corner is cut; ${screen.words}")
        assertEquals(500.0, lengths.first(), 1e-6)
    }

    @Test
    fun aParallelLineIsPulledOut() {
        val screen = mainWith(crossing()).get()
        screen.tool(R.string.tool_parallel)
        // out of the level line, up to a place with nothing near: the distance is a round number
        screen.canvas.finger(p(500.0, 0.0))
        until("the line is held; ${screen.words}") { screen.words.any { it.startsWith("Pull the new line") } }
        screen.canvas.finger(p(500.0, 60.0), p(500.0, 101.0), p(500.0, 102.0))
        until("the new line is shown") { screen.shapes("come").isNotEmpty() }
        settled()
        val shownAt = (screen.shapes("come").single() as PickShape.Line).y0
        assertTrue("$shownAt", shownAt in 95.0..110.0 && shownAt == Math.rint(shownAt))
        assertEquals(5, shown)
        // near its own line it goes with the finger as well, and is not drawn back to that line
        screen.canvas.finger(p(560.0, 60.0), p(560.0, 31.0), p(560.0, 30.0))
        until("the new line is near; ${screen.words}") { (screen.shapes("come").singleOrNull() as? PickShape.Line)?.y0?.let { it in 20.0..40.0 } == true }
        // the number that is typed counts, on the side of the finger
        field(screen, "150")
        until("the line follows the number") { (screen.shapes("come").singleOrNull() as? PickShape.Line)?.y0 == 150.0 }
        val before = OpenDrawing.lastRev
        press(screen, "Apply")
        edited(before, "the line is there")
        assertEquals(6, shown)
        assertEquals(150.0, OpenDrawing.document!!.entities.filterIsInstance<DxfLine>().last().start.y, 1e-9)
    }

    /** A finger that is quicker than the core: what it took is known only after it has gone. */
    @Test
    fun aQuickFingerIsNotLost() {
        val screen = mainWith(crossing()).get()
        fun flick(vararg way: Point2) {
            val at = way.map { screen.canvas.pixel(it) }
            val down = SystemClock.uptimeMillis()
            fun touch(action: Int, to: Pair<Float, Float>) = MotionEvent.obtain(down, down + 40, action, to.first, to.second, 0).let { screen.canvas.onTouchEvent(it); it.recycle() }
            touch(MotionEvent.ACTION_DOWN, at.first())
            at.drop(1).forEach { touch(MotionEvent.ACTION_MOVE, it) }
            touch(MotionEvent.ACTION_UP, at.last())
        }
        screen.tool(R.string.tool_parallel)
        flick(p(500.0, 0.0), p(500.0, 80.0), p(500.0, 100.0))
        settled()
        assertEquals("out of the line at once", 100.0, (screen.shapes("come").single() as PickShape.Line).y0, 5.0)
        flick(p(500.0, 60.0), p(500.0, 90.0))
        settled()
        assertEquals("a little on", 90.0, (screen.shapes("come").single() as PickShape.Line).y0, 5.0)
        press(screen, "Close")
        screen.tool(R.string.tool_dimension)
        flick(p(500.0, 0.0), p(500.0, 80.0), p(500.0, 170.0))
        settled()
        val row = screen.shapes("come").filterIsInstance<PickShape.Line>().filter { it.y0 == it.y1 }
        assertTrue("$row", row.isNotEmpty() && row.all { it.y0 in 160.0..180.0 })
    }

    @Test
    fun aFrameStretchesWhatItCrosses() {
        val screen = mainWith(crossing()).get()
        screen.tool(R.string.tool_stretch)
        screen.canvas.finger(p(600.0, -100.0), p(900.0, 50.0), p(1100.0, 100.0))
        until("the frame is taken; ${screen.words}") { screen.words.any { it.startsWith("Pull with a finger") } }
        // a finger that starts beside a point and goes nearly level: the way is that of the finger, round and level
        screen.canvas.finger(p(485.0, 40.0), p(550.0, 41.0), p(585.0, 43.0))
        settled()
        val numbers = views(screen).filterIsInstance<EditText>().map { it.text.toString().toDoubleOrNull() }
        assertEquals("$numbers", 0.0, numbers[1])
        assertEquals("$numbers", 100.0, numbers[0]!!, 3.0)
        field(screen, "250")
        until("what comes is shown") { screen.shapes("come").isNotEmpty() }
        val before = OpenDrawing.lastRev
        press(screen, "Apply")
        edited(before, "it is stretched")
        // only the end of the level line lies in the frame; the line at 700 goes through and has no end in it
        assertEquals(1250.0, lengths.sorted()[2], 1e-6)
        assertEquals(listOf(400.0, 400.0), lengths.take(2))
    }

    @Test
    fun manyObjectsAreChosenAndChangedTogether() {
        val screen = mainWith(crossing()).get()
        screen.tool(R.string.tool_group)
        // from left to right: only what lies inside
        screen.canvas.finger(p(250.0, 250.0), p(500.0, 0.0), p(750.0, -250.0))
        until("two are chosen; ${screen.words}") { "2 objects selected" in screen.words }
        assertEquals(setOf("101", "102"), screen.canvas.chosen)
        until("their length; ${screen.words}") { "Length: 800 mm" in screen.words }
        // from right to left: what it touches comes too
        screen.canvas.finger(p(750.0, 100.0), p(500.0, 50.0), p(650.0, -100.0))
        until("the level one as well; ${screen.words}") { "3 objects selected" in screen.words }
        // a tap lets one go
        screen.canvas.finger(p(300.0, 150.0))
        until("one is let go; ${screen.words}") { screen.canvas.chosen == setOf("102", "100") }
        press(screen, "Clear")
        assertEquals(emptySet<String>(), screen.canvas.chosen)

        screen.canvas.finger(p(300.0, 150.0))
        until("one") { screen.canvas.chosen == setOf("101") }
        press(screen, "Similar")
        until("all lines of the layer; ${screen.words}") { "5 objects selected" in screen.words }
        press(screen, "Actions")
        until("the panel; ${screen.words}") { "Line 5" in screen.words && "Delete" in screen.words }
        val before = OpenDrawing.lastRev
        press(screen, "Delete")
        edited(before, "all are gone")
        assertEquals(0, shown)
        until("nothing is chosen") { screen.canvas.chosen.isEmpty() }
        assertTrue("the tool is still there", screen.tools.isOn && "Select several" in screen.words)
        undo(screen)
        assertEquals("one step", 5, shown)
    }

    @Test
    fun manyObjectsAreCopiedWithAFinger() {
        val screen = mainWith(crossing()).get()
        screen.tool(R.string.tool_group)
        screen.canvas.finger(p(250.0, 250.0), p(500.0, 0.0), p(750.0, -250.0))
        until("two are chosen; ${screen.words}") { "2 objects selected" in screen.words }
        press(screen, "Actions")
        until("the panel; ${screen.words}") { "Copy" in screen.words }
        press(screen, "Copy")
        until("a card with numbers; ${screen.words}") { "Apply" in screen.words && "Actions" !in screen.words }
        field(screen, "50", 0)
        field(screen, "3", 2)
        val before = OpenDrawing.lastRev
        press(screen, "Apply")
        edited(before, "the copies are there")
        assertEquals(5 + 6, shown)
        until("the copies are chosen; ${screen.words}") { "6 objects selected" in screen.words }
        assertFalse(screen.canvas.isMoving)
    }

    /** A finger that rests on the sheet begins to choose, and the same finger may go on with a frame. */
    @Test
    fun aRestingFingerChoosesWhatIsUnderIt() {
        val screen = mainWith(crossing()).get()
        screen.onCanvasHold(300.0, 150.0, 10.0)
        until("the object is chosen; ${screen.words}") { screen.canvas.chosen == setOf("101") && "1 object selected" in screen.words }
        screen.canvas.lift(p(300.0, 150.0))
        settled()
        assertEquals("lifting the finger changes nothing", setOf("101"), screen.canvas.chosen)
    }

    @Test
    fun aMirrorIsALineOfTheFinger() {
        val screen = mainWith(file(line(0x100, p(100.0, 0.0), p(400.0, 300.0)) + line(0x101, p(-800.0, -400.0), p(-800.0, 400.0)))).get()
        screen.onCanvasTap(250.0, 150.0, 10.0)
        until("its panel; ${screen.words}") { "Mirror" in screen.words }
        press(screen, "Mirror")
        // nearly upright is meant to be upright
        screen.canvas.finger(p(0.0, -300.0), p(5.0, 100.0), p(6.0, 350.0))
        settled()
        val before = OpenDrawing.lastRev
        press(screen, "Apply")
        edited(before, "the image is there; ${screen.words}")
        val image = OpenDrawing.document!!.entities.filterIsInstance<DxfLine>().last()
        assertEquals(listOf(-100.0, -400.0), listOf(image.start.x, image.end.x).map { Math.rint(it) })
        until("the panel of the object is back; ${screen.words}") { !screen.tools.isOn && "Mirror" in screen.words }
    }

    @Test
    fun aTextInTheMirrorCanBeRead() {
        val screen = mainWith(file(text(0x100, p(100.0, 0.0), "ROOM") + line(0x101, p(-800.0, -400.0), p(-800.0, 400.0)))).get()
        // how the letters lie on the canvas: the way along the row and the way up
        val rows = ArrayList<FloatArray>()
        val paper = object : Canvas(Bitmap.createBitmap(screen.canvas.width, screen.canvas.height, Bitmap.Config.ARGB_8888)) {
            private val kept = ArrayList<Matrix>()
            private var now = Matrix()

            override fun save(): Int = super.save().also { kept += Matrix(now) }

            override fun restore() {
                super.restore()
                now = kept.removeAt(kept.lastIndex)
            }

            override fun translate(dx: Float, dy: Float) {
                now.preTranslate(dx, dy)
            }

            override fun rotate(degrees: Float) {
                now.preRotate(degrees)
            }

            override fun scale(sx: Float, sy: Float) {
                now.preScale(sx, sy)
            }

            override fun drawText(text: String, x: Float, y: Float, paint: Paint) {
                if (text == "ROOM") rows += floatArrayOf(x, y, x + paint.measureText(text), y - paint.textSize).also { now.mapPoints(it) }
            }
        }
        screen.tool(R.string.tool_group)
        screen.canvas.finger(p(130.0, 15.0))
        until("the text is chosen") { screen.canvas.chosen.isNotEmpty() }
        press(screen, R.string.tool_group_actions)
        press(screen, "Mirror")
        for ((a, b) in listOf(p(0.0, -300.0) to p(0.0, 300.0), p(-300.0, -100.0) to p(500.0, -100.0))) {
            screen.canvas.finger(a, p((a.x + b.x) / 2, (a.y + b.y) / 2), b)
            settled()
            rows.clear()
            screen.canvas.draw(paper)
            assertEquals("the text and its image", 2, rows.size)
            rows.forEach { r -> assertTrue("${r.toList()}", r[2] > r[0] && r[3] < r[1]) }
        }
    }

    @Test
    fun aDimensionIsPulledOutOfALine() {
        val screen = mainWith(crossing()).get()
        screen.tool(R.string.tool_dimension)
        screen.canvas.finger(p(500.0, 0.0))
        until("its length is shown at once; ${screen.words}") { "1000" in screen.words }
        screen.canvas.finger(p(500.0, 90.0), p(500.0, 120.0), p(500.0, 130.0))
        settled()
        assertTrue("the number is drawn too", screen.shapes("come").any { it is PickShape.Words && it.text == "1000" })
        val before = OpenDrawing.lastRev
        press(screen, "Apply")
        edited(before, "the dimension is there")
        assertTrue(OpenDrawing.document!!.entities.any { it is DxfText && it.text == "1000" })

        // two lines that are parallel: how far they are apart
        screen.canvas.finger(p(300.0, 100.0))
        until("the first; ${screen.words}") { "400" in screen.words }
        screen.canvas.finger(p(700.0, 150.0))
        until("the distance of the two; ${screen.words}") { "Along" in screen.words && screen.shapes("come").any { it is PickShape.Words && it.text == "400" } }
        screen.canvas.finger(p(500.0, 160.0), p(500.0, 170.0), p(500.0, 300.0))
        settled()
        val step = OpenDrawing.lastRev
        press(screen, "Apply")
        edited(step, "the second dimension")
        assertEquals(2, OpenDrawing.document!!.entities.count { it is DxfText })
    }

    @Test
    fun wordsAreFoundAndReplaced() {
        val screen = mainWith(file(text(0x100, p(0.0, 0.0), "Room 1") + text(0x101, p(0.0, 5000.0), "ROOM 2") + text(0x102, p(9000.0, 0.0), "Hall"))).get()
        screen.button(R.string.tool_text)
        field(screen, "room", 0)
        field(screen, "Cabinet", 1)
        press(screen, "Find")
        until("two places; ${screen.words}") { "Found: 2, places on the sheet: 2." in screen.words }
        // a touch in the list brings the place to the sheet, and only it is changed
        val row = views(screen).filterIsInstance<TextView>().first { it.text.startsWith("ROOM 2") }
        row.performClick()
        settled()
        val seen = screen.canvas.visibleArea()
        assertTrue("$seen", 5000.0 in seen.minY..seen.maxY && 0.0 !in seen.minY..seen.maxY)
        // beside the panel and not under it
        val free = screen.canvas.width - screen.findViewById<View>(R.id.sidePanel).width
        assertTrue("$free", screen.canvas.pixel(p(0.0, 5000.0)).first in 0f..free / 2f)
        val before = OpenDrawing.lastRev
        press(screen, "Replace this one")
        edited(before, "one is changed")
        fun texts() = OpenDrawing.document!!.entities.filterIsInstance<DxfText>().map { it.text }
        assertEquals(listOf("Room 1", "Cabinet 2", "Hall"), texts())
        until("the list is searched again; ${screen.words}") { "Found: 1, places on the sheet: 1." in screen.words }
        val step = OpenDrawing.lastRev
        press(screen, "Replace all")
        edited(step, "the rest")
        assertEquals(listOf("Cabinet 1", "Cabinet 2", "Hall"), texts())
        until("none is left; ${screen.words}") { "Nothing found." in screen.words }
    }

    @Test
    fun blocksAreCountedChosenAndSaved() {
        val block = "0\nBLOCK\n8\n0\n2\nDOOR\n70\n0\n10\n0\n20\n0\n30\n0\n${line(0x50, p(0.0, 0.0), p(900.0, 0.0), "0")}0\nENDBLK\n8\n0\n"
        fun place(h: Int, x: Int) = "0\nINSERT\n5\n${h.toString(16)}\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockReference\n2\nDOOR\n10\n$x\n20\n0\n30\n0\n"
        val screen = mainWith(file(place(0x100, 0) + place(0x101, 2000) + place(0x102, 2000), block)).get()
        screen.button(R.string.tool_blocks)
        until("the count; ${screen.words}") { "DOOR · 3 · exactly on another one: 1" in screen.words }
        press(screen, R.string.takeoff_save)
        val dialog = org.robolectric.shadows.ShadowDialog.getLatestDialog() as androidx.appcompat.app.AlertDialog
        org.robolectric.Shadows.shadowOf(dialog.listView).performItemClick(1)
        val target = newDocument("doors.xlsx")
        choose(screen, askedWhere(screen), target)
        written()
        until("the table is written") { target.length() > 0 }
        val sheet = ZipFile(target).use { z -> z.entries().asSequence().map { it.name to z.getInputStream(it).bufferedReader().readText() }.toMap() }
        assertTrue(sheet.keys.toString(), sheet.values.any { "DOOR" in it })
        press(screen, "DOOR · 3 · exactly on another one: 1")
        until("all are chosen; ${screen.words}") { "3 objects selected" in screen.words }
    }

    /** The magnifier comes when the finger rests, not for a tap, and goes with the finger. */
    @Test
    fun theMagnifierShowsWhatTheFingerCovers() {
        val screen = mainWith(crossing()).get()
        val loupe = screen.canvas.privately<Loupe>("loupe")
        screen.canvas.hold(p(500.0, 0.0), held = 300)
        assertNull("no tool holds the finger: it moves the sheet", loupe.at)
        screen.canvas.lift(p(500.0, 0.0))
        pass(400)
        settled()
        pass(100)
        screen.tool(R.string.tool_trim)
        screen.canvas.hold(p(500.0, 0.0))
        assertNull("a tap", loupe.at)
        pass(300)
        assertEquals(screen.canvas.pixel(p(500.0, 0.0)), loupe.at)
        // the finger that rested looks for its place: nothing is swept
        val (w, h) = screen.canvas.width to screen.canvas.height
        assertTrue("it stands beside the finger", !loupe.window(w, h).contains(loupe.at!!.first, loupe.at!!.second))
        screen.canvas.draw(Canvas(Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)))
        val before = OpenDrawing.lastRev
        screen.canvas.lift(p(500.0, 0.0))
        assertNull(loupe.at)
        edited(before, "the cut is made where the finger left")
        press(screen, R.id.actionLayers, R.string.tool_loupe)
        assertFalse(Loupe.isOn(screen))
        press(screen, "×")
        screen.tool(R.string.tool_trim)
        screen.canvas.hold(p(150.0, 0.0), held = 300)
        assertNull("it was switched off", loupe.at)
        Loupe.set(screen, true)
    }

    @Test
    fun aNumberOfAFingerIsOneThatAPersonWouldWrite() {
        assertEquals(120.0, roundLength(121.7, 3.0), 0.0)
        assertEquals(0.3, roundLength(0.3012, 0.005), 0.0)
        assertEquals(12.35, roundLength(12.3484, 0.03), 0.0)
        assertEquals(-45.0, roundLength(-44.6, 0.6), 0.0)
        assertEquals(7.77, roundLength(7.77, 0.0), 0.0)
        for (v in listOf(1234.567, 0.0123, 99999.4)) for (off in listOf(0.001, 0.4, 7.0)) assertTrue(Math.abs(roundLength(v, off) - v) <= off + 1e-9)
    }
}
