// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Matrix
import android.net.Uri
import android.print.PrintAttributes
import android.view.View
import android.widget.EditText
import android.widget.TextView
import java.io.File
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.shadows.ShadowDialog

/** The drawing on paper as a person makes it: the frame that a finger moves, the scale, and the file that comes of it. */
class PaperScreenTest : ScreenTest() {

    private fun line(a: Point2, b: Point2, layer: String = "0") = "0\nLINE\n8\n$layer\n10\n${a.x}\n20\n${a.y}\n11\n${b.x}\n21\n${b.y}\n"

    /** A rectangle of 9 by 6 metres. */
    private fun plan(unit: Int = 4): File = File(folder.root, "plan.dxf").apply {
        val c = listOf(Point2(0.0, 0.0), Point2(9000.0, 0.0), Point2(9000.0, 6000.0), Point2(0.0, 6000.0))
        writeText("0\nSECTION\n2\nHEADER\n9\n\$ACADVER\n1\nAC1009\n9\n\$INSUNITS\n70\n$unit\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n" + c.indices.joinToString("") { line(c[it], c[(it + 1) % 4]) } + line(c[0], c[2], "draft") + "0\nENDSEC\n0\nEOF\n")
    }

    private val MainActivity.words: List<String> get() = views(this).filterIsInstance<TextView>().map { it.text.toString() }

    private val MainActivity.tools: SheetTools get() = MainActivity::class.java.getDeclaredMethod("getTools").apply { isAccessible = true }.invoke(this) as SheetTools

    private val MainActivity.plan: PlotPlan? get() = (tools.active as? PlotTool)?.privately("plan")

    private fun settled() = repeat(3) {
        var done = false
        LiveAnswers().ask(LiveAnswers.Stroke(), passing = false, {}) { done = true }
        until("the core has answered") { done }
        worked()
    }

    private fun MainActivity.paper() {
        press(this, R.id.actionMeasure, R.string.pl_open)
        until("the paper lies on the sheet; $words") { plan != null }
        settled()
    }

    private val MainActivity.scale: String get() = views(this).filterIsInstance<EditText>().first().text.toString()

    /** The PDF that the screen has made, and what it was asked for. */
    private fun made(screen: Activity): Pair<Intent, PlotAsk> {
        until("the PDF is shown") { shadowOf(screen).peekNextStartedActivity() != null }
        val i = shadowOf(screen).nextStartedActivity
        while (shadowOf(screen).nextStartedActivityForResult != null) Unit // the same once more
        assertEquals(PdfActivity::class.java.name, i.component!!.className)
        return i to PlotAsk.of(JSONObject(i.getStringExtra("ask")!!))
    }

    @Test
    fun aFingerMovesThePaperAndThePdfIsWhatTheFrameShows() {
        val screen = mainWith(plan()).get()
        screen.paper()
        assertEquals("the largest scale of a ruler that shows everything", "40", screen.scale)
        val before = screen.plan!!.pages.single().area
        assertTrue(before.minX < 0 && before.maxX > 9000)
        assertEquals("one scale at a time: that of the paper", View.GONE, screen.findViewById<View>(R.id.scaleCorner).visibility)
        // one finger carries the frame, and what it has carried is what is asked for
        screen.canvas.finger(Point2(4000.0, 3000.0), Point2(4500.0, 3000.0), Point2(6000.0, 4000.0))
        settled()
        val after = screen.plan!!.pages.single().area
        assertEquals(before.minX + 2000, after.minX, 30.0)
        assertEquals(before.minY + 1000, after.minY, 30.0)
        press(screen, R.string.pl_make)
        val (_, ask) = made(screen)
        assertEquals(before.minX + before.width / 2 + 2000, ask.center!!.x, 30.0)
        assertEquals(40.0, ask.scale!!, 0.0)
        assertNull("the model, and no sheet", ask.sheets)
        val file = PdfActivity.fileOf(app, "plan.dxf", PlotAsk())
        assertEquals("plan.pdf", file.name)
        assertTrue(file.readBytes().decodeToString(0, 8).startsWith("%PDF-1.7"))
        assertFalse("the drawing is as it was", OpenDrawing.dirty)
        assertFalse("and the tool is put away", screen.tools.isOn)
        assertEquals("the scale of the screen is back", View.VISIBLE, screen.findViewById<View>(R.id.scaleCorner).visibility)
    }

    @Test
    fun aTypedScaleTakesAsManyPagesAsItNeeds() {
        val screen = mainWith(plan()).get()
        screen.paper()
        val box = views(screen).filterIsInstance<EditText>().first()
        box.requestFocus()
        box.setText("20")
        settled()
        assertEquals(20.0, screen.plan!!.scale, 0.0)
        assertEquals("one page shows a part", 1, screen.plan!!.pages.size)
        press(screen, R.string.pl_tiles)
        settled()
        val pages = screen.plan!!.pages
        assertTrue("$pages", pages.size >= 4 && pages.first().tile == "A1")
        assertTrue("the card counts them; ${screen.words}", "Pages: ${pages.size}" in screen.words)
        // everything on one page again
        press(screen, R.string.pl_all)
        settled()
        assertEquals("40", screen.scale)
        assertEquals(1, screen.plan!!.pages.size)
        // the paper on its other side
        val wide = screen.plan!!.wide
        press(screen, if (wide) R.string.pl_wide else R.string.pl_upright)
        settled()
        assertEquals(!wide, screen.plan!!.wide)
    }

    @Test
    fun theSizeOfThePaperAndTheColoursStayForTheNextTime() {
        val screen = mainWith(plan()).get()
        screen.paper()
        press(screen, "A4")
        val dialog = ShadowDialog.getLatestDialog() as androidx.appcompat.app.AlertDialog
        val at = (0 until dialog.listView.adapter.count).first { dialog.listView.adapter.getItem(it).toString() == "A3" }
        dialog.listView.performItemClick(dialog.listView, at, 0)
        settled()
        assertEquals("a larger sheet has a larger scale", "25", screen.scale)
        press(screen, R.string.pl_colors_own)
        press(screen, R.string.pl_make)
        assertEquals(PlotAsk.Colors.BLACK to "A3", made(screen).second.let { it.colors to it.paper })
        screen.paper()
        assertTrue("${screen.words}", "A3" in screen.words && "Black" in screen.words)
        // Back puts the paper away
        screen.onBackPressedDispatcher.onBackPressed()
        assertFalse(screen.tools.isOn)
    }

    @Test
    fun aDrawingWithoutAUnitIsAskedForIt() {
        val screen = mainWith(plan(unit = 0)).get()
        screen.paper()
        assertTrue("${screen.words}", "Unit: millimeters" in screen.words || screen.words.any { it.startsWith("Unit: ") })
        press(screen, screen.words.first { it.startsWith("Unit: ") })
        val dialog = ShadowDialog.getLatestDialog() as androidx.appcompat.app.AlertDialog
        dialog.listView.performItemClick(dialog.listView, 1, 1)
        settled()
        assertEquals("ten times as large a house", "400", screen.scale)
        press(screen, R.string.pl_make)
        assertEquals(10.0, made(screen).second.unit!!, 0.0)
    }

    @Test
    fun aLayerThatIsNotSeenIsNotPrinted() {
        val screen = mainWith(plan()).get()
        OpenDrawing.layers.choose("draft", drawn = false)
        screen.paper()
        press(screen, R.string.pl_make)
        assertEquals(listOf("draft"), made(screen).second.hidden)
    }

    // ---- the screen of the PDF

    private class Fake(val file: File) : PdfSource {
        override val count = 2
        override fun size(page: Int) = 842f to 595f
        override fun draw(page: Int, into: Bitmap, at: Matrix) = Unit
        override fun close() = Unit
    }

    private val opened = ArrayList<Long>()

    @Before
    fun aReaderOfPdfs() {
        PdfSource.open = { f ->
            opened += f.length()
            Fake(f)
        }
    }

    @After
    fun noReader() = app.getSharedPreferences("plot", 0).edit().clear().commit().let { }

    private fun pdfOf(screen: Activity): ActivityController<PdfActivity> {
        val c = Robolectric.buildActivity(PdfActivity::class.java, made(screen).first).setup()
        until("its pages are counted") { "1/2" in textsOf(c.get()) }
        return c
    }

    private fun textsOf(screen: Activity) = views(screen).filterIsInstance<TextView>().map { it.text.toString() }

    @Test
    fun thePdfIsLookedAtMadeAnewSavedAndSent() {
        val main = mainWith(plan()).get()
        main.paper()
        press(main, R.string.pl_make)
        val pdf = pdfOf(main).get()
        until("the choices are there") { "In color" in textsOf(pdf) }
        views(pdf).first { it.contentDescription == "Next page" }.performClick()
        assertTrue("2/2" in textsOf(pdf))
        views(pdf).first { it.contentDescription == "Next page" }.performClick()
        assertTrue("there is no third one", "2/2" in textsOf(pdf))
        // other colours: the file is another one
        val file = PdfActivity.fileOf(app, "plan.dxf", PlotAsk())
        press(pdf, R.string.pl_colors_own)
        until("it is made anew") { opened.size == 2 }
        assertTrue("Black" in textsOf(pdf))
        // to a file of the person's choice
        press(pdf, R.string.pl_save)
        until("the copy is ready") { pdf.privately<PendingExport?>("pendingExport") != null }
        val where = askedWhere(pdf)
        assertEquals("plan.pdf", where.intent.getStringExtra(Intent.EXTRA_TITLE))
        val target = newDocument("mine.pdf")
        choose(pdf, where, target)
        until("it is written") { target.length() == file.length() }
        assertTrue(target.readBytes().contentEquals(file.readBytes()))
        // to another app
        press(pdf, R.string.pl_share)
        val send = shadowOf(pdf).nextStartedActivity.let { @Suppress("DEPRECATION") it.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)!! }
        assertEquals("application/pdf" to Intent.ACTION_SEND, send.type to send.action)
        @Suppress("DEPRECATION") val uri = send.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)!!
        assertEquals("plan.pdf", uri.lastPathSegment)
        // to a printer: by a screen that the system finds behind the print service, as it prints for no other
        press(pdf, R.string.pl_print)
        val print = shadowOf(pdf).nextStartedActivity
        assertEquals(PrintActivity::class.java.name, print.component!!.className)
        assertFalse("not behind a context in another language", androidx.appcompat.app.AppCompatActivity::class.java.isAssignableFrom(PrintActivity::class.java))
    }

    @Test
    fun thePagesOfNotesHaveANameOfTheirOwn() {
        assertEquals("plan - Notes.pdf", PdfActivity.fileOf(app, "plan.dxf", PlotAsk(sheets = emptyList(), notes = PlotAsk.Notes.ALL)).name)
        assertEquals("plan.pdf", PdfActivity.fileOf(app, "plan.dxf", PlotAsk(notes = PlotAsk.Notes.ALL)).name)
    }

    @Test
    fun aPdfWhoseDrawingIsClosedIsStillLookedAt() {
        val main = mainWith(plan())
        main.get().paper()
        press(main.get(), R.string.pl_make)
        val (intent, _) = made(main.get())
        forget()
        val pdf = Robolectric.buildActivity(PdfActivity::class.java, intent).setup().get()
        until("its pages are counted") { "1/2" in textsOf(pdf) }
        pass(500)
        assertFalse("nothing can be made anew", "In color" in textsOf(pdf))
        assertTrue("Save PDF" in textsOf(pdf))
    }

    @Test
    fun thePrinterIsToldTheSizeOfThePaper() {
        val points = { w: Double, h: Double -> (w / 25.4 * 72).toFloat() to (h / 25.4 * 72).toFloat() }
        assertEquals(PrintAttributes.MediaSize.ISO_A4.asPortrait(), PaperSize.of(points(210.0, 297.0)))
        assertEquals(PrintAttributes.MediaSize.ISO_A3.asLandscape(), PaperSize.of(points(420.0, 297.0)))
        assertEquals(PrintAttributes.MediaSize.NA_LETTER.asPortrait(), PaperSize.of(points(215.9, 279.4)))
        val own = PaperSize.of(points(300.0, 900.0))
        assertEquals(listOf(11811, 35433), listOf(own.widthMils, own.heightMils))
    }
}
