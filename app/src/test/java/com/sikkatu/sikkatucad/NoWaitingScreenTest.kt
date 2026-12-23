// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.net.Uri
import android.os.Looper
import android.view.View
import android.widget.EditText
import android.widget.ScrollView
import android.widget.TextView
import java.io.File
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.hypot
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The main screen goes on while something large is under way. That no question to the core is waited for on the UI thread is
 * looked at in every test of the screens ([ScreenTest]).
 */
class NoWaitingScreenTest : ScreenTest() {

    private val plan get() = copyOf("sikkatu-p01.dxf", "plan.dxf")

    /** What the app has asked the core since [listen], with the name of the thread. */
    private val asked: MutableList<Pair<String, String>> = Collections.synchronizedList(ArrayList())

    /** Listens to the questions to the core from now on; [before] may hold one up, on the thread that asks. */
    private fun listen(before: (String) -> Unit = {}) {
        val first = CadBridge.listener
        asked.clear()
        CadBridge.listener = {
            first?.invoke(it)
            asked += Thread.currentThread().name to it
            before(it)
        }
    }

    private fun askedFor(op: String): List<JSONObject> =
        synchronized(asked) { asked.map { it.second } }.filter { it.startsWith("{") }.map { JSONObject(it) }.filter { it.optString("op") == op }

    // ---- a finger on the sheet (the core may be at work for a program)

    /** The core has no time for the fingers: their questions wait until [done] is over. (On the UI thread they fail at once.) */
    private fun whileTheCoreIsBusy(done: () -> Unit) {
        val free = CountDownLatch(1)
        listen { if (("\"snap_at\"" in it || "\"measure_points\"" in it) && Looper.myLooper() != Looper.getMainLooper()) free.await(20, TimeUnit.SECONDS) }
        try {
            done()
        } finally {
            free.countDown()
        }
    }

    @Test
    fun aFingerMeasuresWithoutWaitingForTheCore() {
        val canvas = mainWith(plan).get().canvas
        val walls = OpenDrawing.document!!.entities.filterIsInstance<DxfPolyline>().first { it.points.size > 3 }.points
        canvas.setMeasureMode(MeasureMode.ANGLE)
        whileTheCoreIsBusy {
            canvas.finger(walls[0])
            canvas.finger(walls[1], walls[0], walls[1])
            canvas.finger(walls[2])
            assertEquals("nothing is known yet", emptyList<Point2>(), canvas.privately<List<Point2>>("anglePoints"))
        }
        until("the three points are there") { canvas.privately<List<Point2>>("anglePoints").size == 3 }
        val points = canvas.privately<List<Point2>>("anglePoints")
        for (i in 0..2) assertTrue("the answers come in the order of the touches: $points", hypot(points[i].x - walls[i].x, points[i].y - walls[i].y) < 1.0)
    }

    @Test
    fun ofAFingerThatMovesOnlyTheLastPlaceIsAskedFor() {
        val canvas = mainWith(plan).get().canvas
        val area = OpenDrawing.document!!.entityBounds
        val way = (0..60).map { Point2(area.minX + area.width * it / 60, area.minY + area.height * it / 60) }
        canvas.setMeasureMode(MeasureMode.DISTANCE)
        whileTheCoreIsBusy { canvas.finger(*way.toTypedArray()) }
        until("the point is there") { canvas.privately<Point2?>("measureStart") != null }
        val questions = askedFor("snap_at").size
        assertTrue("$questions questions for 61 places of one finger", questions <= 3)
    }

    @Test
    fun aFingerDrawsWithoutWaitingForTheCore() {
        val screen = mainWith(plan).get()
        val area = OpenDrawing.document!!.entityBounds
        val before = shown
        MainActivity::class.java.getDeclaredMethod("startDrawing", String::class.java).apply { isAccessible = true }.invoke(screen, "LINE")
        val from = Point2(area.minX + area.width * 0.2, area.minY + area.height * 0.3)
        val to = Point2(area.minX + area.width * 0.8, area.minY + area.height * 0.7)
        whileTheCoreIsBusy { screen.canvas.finger(from, Point2((from.x + to.x) / 2, (from.y + to.y) / 2), to) }
        val tool = screen.privately<DrawTool>("drawing")
        until("the line is under the finger: ${tool.points}") { tool.points.size == 2 }
        val length = hypot(tool.points[1].x - tool.points[0].x, tool.points[1].y - tool.points[0].y)
        assertEquals("the length of the line", hypot(to.x - from.x, to.y - from.y), length, area.width * 0.05)
        assertEquals("nothing is in the drawing before the person says so", before, shown)
    }

    // ---- after an edit

    @Test
    fun onlyWhatAnEditChangedComesFromTheCore() {
        val screen = mainWith(plan).get()
        val had = OpenDrawing.document!!.entities
        listen()
        screen.addLine()
        val asks = askedFor("scene").single()
        assertTrue("the core is told what the screen has: $asks", asks.has("since"))
        val now = OpenDrawing.document!!
        assertEquals("one object is new", 1, now.fresh.size)
        val same = Collections.newSetFromMap(java.util.IdentityHashMap<DxfEntity, Boolean>()).apply { addAll(had) }
        assertEquals("the others are those that were there", had.size, now.entities.count { it in same })
    }

    @Test
    fun theSheetAfterManyEditsIsTheDrawing() {
        val screen = mainWith(plan).get()
        fun theSame(after: String) {
            val whole = DrawingEditor(OpenDrawing.session!!).scene("plan").getOrThrow() // another editor has nothing yet: it gets all
            val shown = OpenDrawing.document!!
            assertEquals("the objects after $after", whole.entities, shown.entities)
            assertEquals("the layers after $after", whole.layerInfos, shown.layerInfos)
            assertEquals("the size after $after", whole.bounds, shown.bounds)
            assertEquals("the counts after $after", whole.metadata, shown.metadata)
        }
        val texts = OpenDrawing.document!!.entities.filterIsInstance<DxfText>().mapNotNull { it.handle }.filter { '/' !in it }
        val layer = OpenDrawing.document!!.entities.first { it.handle == texts[0] }.layer!!
        screen.addLine()
        theSame("a line")
        screen.edit { it.edit(texts[0], "delete") }
        theSame("a deletion")
        screen.edit { it.edit(texts[1], "move", JSONObject("""{"dx":250,"dy":-100}""")) }
        theSame("a move")
        screen.edit { it.editLayerTable("set_layer_props", JSONObject().put("name", layer).put("color", 3)) }
        theSame("another colour of a layer")
        repeat(4) {
            screen.edit { ed -> ed.undo() }
            theSame("undo ${it + 1}")
        }
        repeat(4) {
            screen.edit { ed -> ed.redo() }
            theSame("redo ${it + 1}")
        }
    }

    // ---- a crowded sheet

    /** Counts what is drawn. */
    private class Counter : Canvas() {
        var lines = 0
        var pictures = 0

        override fun drawLine(startX: Float, startY: Float, stopX: Float, stopY: Float, paint: Paint) {
            lines++
        }

        override fun drawBitmap(bitmap: Bitmap, matrix: Matrix, paint: Paint?) {
            pictures++
        }
    }

    private fun DxfCanvasView.frame() = Counter().also { draw(it) }

    /** A sheet with [n] short lines in a square of 100 by 100. */
    private fun lines(n: Int): File = File(folder.root, "many.dxf").apply {
        val side = kotlin.math.ceil(kotlin.math.sqrt(n.toDouble())).toInt()
        bufferedWriter().use { w ->
            w.write("0\nSECTION\n2\nHEADER\n9\n\$ACADVER\n1\nAC1015\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n")
            for (i in 0 until n) {
                val x = 100.0 * (i % side) / side
                val y = 100.0 * (i / side) / side
                w.write("0\nLINE\n5\n${(0x100 + i).toString(16)}\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n10\n$x\n20\n$y\n30\n0\n11\n${x + 0.4}\n21\n${y + 0.4}\n31\n0\n")
            }
            w.write("0\nENDSEC\n0\nEOF\n")
        }
    }

    @Test
    fun aFrameOfACrowdedSheetIsAPicture() {
        val n = SheetPicture.CROWD + 2000
        val screen = mainWith(lines(n)).get()
        val canvas = screen.canvas
        assertEquals(n, shown)
        until("the picture of the sheet is painted") { canvas.frame().pictures == 1 }
        val frame = canvas.frame()
        assertTrue("the frame draws ${frame.lines} lines itself", frame.lines < 1000)
        val kept = Counter().also { canvas.drawComplete(it) }
        assertEquals("a picture that is kept is drawn object by object", 0, kept.pictures)
        assertTrue("and none is left out: ${kept.lines}", kept.lines >= n)

        // an edit: the new line is there at once, over the picture without it
        val late = canvas.privately<List<DxfEntity>>("late")
        screen.edit { it.add("LINE", "0", JSONObject("""{"start":[0,0],"end":[100,100]}""")) }
        canvas.frame()
        until("the next picture has the line") { canvas.frame().pictures == 1 && late.isEmpty() }
    }

    @Test
    fun theSizesOfACrowdedSheetComeWhenTheyAreReady() {
        val screen = mainWith(lines(SheetPicture.CROWD + 100)).get()
        val canvas = screen.canvas
        canvas.showArea(RectBounds(10.0, 10.0, 12.0, 12.0)) // near enough for the length of a line to be written
        val plain = canvas.frame().lines
        canvas.setAutoDimensionEnabled(true)
        assertEquals("the first frame does not wait for them", plain, canvas.frame().lines)
        until("they are drawn") { canvas.frame().lines > plain }
        val sized = canvas.frame().lines
        canvas.showArea(RectBounds(30.0, 30.0, 32.0, 32.0))
        canvas.frame()
        until("the next place has its own") { canvas.frame().lines >= sized / 2 && canvas.privately<SheetSizer>("sizer").privately<Any?>("done") != null }
        canvas.setAutoDimensionEnabled(false)
        assertTrue("switched off: none is drawn", canvas.frame().lines < sized)
    }

    @Test
    fun whatIsNotSeenIsNotDrawn() {
        val screen = mainWith(lines(4000)).get()
        val canvas = screen.canvas
        val all = canvas.frame()
        assertEquals("a sheet that is not crowded is drawn as it is", 0, all.pictures)
        assertTrue("${all.lines}", all.lines >= 4000)
        canvas.showArea(RectBounds(10.0, 10.0, 20.0, 20.0))
        val part = canvas.frame()
        val seen = OpenDrawing.document!!.entities.count { it is DxfLine && it.start.x in 9.6..20.0 && it.start.y in 9.6..20.0 }
        assertTrue("$seen lines are in sight, ${part.lines} are drawn", part.lines in seen..1500)
    }

    // ---- long lists

    private fun text(i: Int) = "row %04d".format(i)

    @Test
    fun aLongListOfTextsComesInPortions() {
        val n = 5000
        val file = File(folder.root, "texts.dxf")
        file.bufferedWriter().use { w ->
            w.write("0\nSECTION\n2\nHEADER\n9\n\$ACADVER\n1\nAC1015\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n")
            for (i in 0 until n) {
                w.write("0\nTEXT\n5\n${(0x100 + i).toString(16)}\n100\nAcDbEntity\n8\n0\n100\nAcDbText\n10\n${i % 70}\n20\n${i / 70}\n30\n0\n40\n0.5\n1\n${text(i)}\n100\nAcDbText\n")
            }
            w.write("0\nENDSEC\n0\nEOF\n")
        }
        val screen = mainWith(file).get()
        press(screen, R.id.actionTexts, R.string.ui_extract)
        fun rows() = views(screen).filterIsInstance<TextView>().map { it.text.toString() }.filter { it.startsWith("row ") }
        pass(500)
        val first = rows()
        assertTrue("${first.size} rows are made at once", first.size in 10..200)
        assertEquals("in the order of the file", (first.indices).map { text(it) }, first)

        // the person writes a translation, and goes down the list
        val field = views(screen).filterIsInstance<EditText>().first()
        field.setText("first")
        val scroll = generateSequence(field.parent) { it.parent }.filterIsInstance<ScrollView>().first()
        repeat(10) {
            scroll.scrollTo(0, scroll.getChildAt(0).height)
            pass(100)
        }
        val more = rows()
        assertTrue("${more.size} rows after going down", more.size >= first.size + 100)
        assertEquals("none is missing, none is there twice", (more.indices).map { text(it) }, more)
        assertEquals("first", field.text.toString())
    }

    // ---- the folder of the person

    private val slow = CountDownLatch(1)

    @After
    fun theFolderAnswers() {
        slow.countDown()
        TreeFolder.reader = readTreeFolder
    }

    private val readTreeFolder = TreeFolder.reader

    private fun uri(path: String): Uri = Uri.parse("content://files/tree/$path")

    /** The person has opened a folder with these files to the app; a name that ends with "/" is a folder. */
    private fun opened(folder: Map<String, List<String>>, before: (String) -> Unit = {}) {
        FileLibraryStore(app).setTreeRootUri(uri("root"))
        TreeFolder.reader = { _, at ->
            val path = at.path!!.removePrefix("/tree/")
            before(path)
            folder[path].orEmpty().map { TreeFolder.Item(uri("$path/${it.removeSuffix("/")}"), it.removeSuffix("/"), it.endsWith("/")) }
        }
    }

    private fun MainActivity.said(words: String): Boolean = views(this).filterIsInstance<TextView>().any { it.text.toString() == words }

    @Test
    fun aSlowFolderHoldsNothingUp() {
        val screen = mainWith(plan).get()
        val names = (1..300).map { "plan %03d.dxf".format(it) }
        opened(mapOf("root" to names + "readme.txt" + "older/", "root/older" to listOf("old.dwg"))) { slow.await(20, TimeUnit.SECONDS) }
        press(screen, R.id.actionFile, R.string.s0355)
        assertTrue("the screen says what it waits for", screen.said(screen.getString(R.string.files_reading)))
        screen.addLine() // the drawing goes on meanwhile
        slow.countDown()
        press(screen, R.id.actionFile, R.string.s0355)
        until("the folder is shown") { screen.said("plan 001.dxf") }
        assertFalse(screen.said(screen.getString(R.string.files_reading)))
        assertFalse("not a drawing", screen.said("readme.txt"))
        assertFalse("the rows come in portions", screen.said("plan 300.dxf"))

        press(screen, screen.getString(R.string.s0145, "older"))
        until("the folder in it is shown") { screen.said("old.dwg") }
        press(screen, R.string.s0142)
        until("up again") { screen.said("plan 001.dxf") }
    }

    @Test
    fun aSearchHoldsNoEditUpAndCanBeStopped() {
        val screen = mainWith(plan).get()
        val places = Collections.synchronizedList(ArrayList<String>())
        // a hundred folders, each with a plan; the third one does not answer
        val folders = mapOf("root" to (100..199).map { "$it/" }) + (100..199).associate { "root/$it" to listOf("plan $it.dxf", "photo.png") }
        screen.addLine()
        val objects = shown
        opened(folders) {
            places += it
            if (it == "root/102") slow.await(20, TimeUnit.SECONDS)
        }
        press(screen, R.id.actionFile, R.string.s0148)
        views(screen).filterIsInstance<EditText>().first().setText("PLAN")
        pressLast(screen, R.string.s0148)
        until("the search has come to the folder that does not answer") { "root/102" in places }
        screen.findViewById<View>(R.id.btnUndo).performClick()
        until("the step is taken back meanwhile") { shown == objects - 1 }
        press(screen, R.string.files_stop)
        slow.countDown()
        until("the search is over; the screen says \"${screen.status}\"") { screen.status == screen.getString(R.string.s0157, 3) }
        assertEquals("nothing was read after that", listOf("root", "root/100", "root/101", "root/102"), places.toList())
        assertTrue("what was found is there", screen.said("plan 100.dxf") && screen.said("plan 102.dxf"))
        assertFalse(screen.said(screen.getString(R.string.files_stop)))
    }

    /** Presses the button at the bottom of the panel: the tab "Search" has the same words as the button. */
    private fun pressLast(screen: MainActivity, words: Int) {
        views(screen).filterIsInstance<TextView>().last { it.isClickable && it.text.toString() == screen.getString(words) }.performClick()
        pass(50)
    }

    // ---- out of sight

    @Test
    fun theCoreIsLeftAloneWhileTheAppIsOutOfSight() {
        val c = mainWith(plan)
        listen()
        pass(3500)
        worked()
        val seen = askedFor("status").size
        assertTrue("$seen looks in three seconds", seen in 2..5)
        c.pause()
        pass(2500)
        worked()
        assertTrue("another app lies beside it: it goes on looking", askedFor("status").size > seen)

        c.stop()
        worked()
        asked.clear()
        pass(20_000)
        worked()
        assertEquals("out of sight", 0, askedFor("status").size)

        val before = shown
        line(OpenDrawing.editor!!).getOrThrow() // an agent
        c.start().resume()
        worked()
        assertEquals("the edit made meanwhile is there at once", before + 1, shown)
    }
}
