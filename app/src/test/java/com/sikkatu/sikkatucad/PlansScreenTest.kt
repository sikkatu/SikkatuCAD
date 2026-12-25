// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface.BUTTON_NEGATIVE
import android.content.DialogInterface.BUTTON_POSITIVE
import android.widget.EditText
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import java.io.File
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.shadows.ShadowDialog

/** A page of a PDF becomes a drawing, the walls of a foreign plan a house sketch. */
class PlansScreenTest : ScreenTest() {

    private var next = 0x100

    private fun line(layer: String, x0: Int, y0: Int, x1: Int, y1: Int) =
        "0\nLINE\n5\n${(next++).toString(16).uppercase()}\n100\nAcDbEntity\n8\n$layer\n100\nAcDbLine\n10\n$x0\n20\n$y0\n30\n0\n11\n$x1\n21\n$y1\n31\n0\n"

    /** Two rooms of 6 by 5 m and 4 by 5 m inside walls of 200 mm, a door of 900 mm between them, an axis and nothing else. */
    private fun house(): File {
        val walls = StringBuilder()
        fun wall(x0: Int, y0: Int, x1: Int, y1: Int) = walls.append(line("A-WALL", x0, y0, x1, y1))
        fun ring(x0: Int, y0: Int, x1: Int, y1: Int) {
            wall(x0, y0, x1, y0)
            wall(x1, y0, x1, y1)
            wall(x1, y1, x0, y1)
            wall(x0, y1, x0, y0)
        }
        ring(0, 0, 10600, 5400)
        for ((x, inner) in listOf(6200 to 200, 6400 to 10400)) {
            wall(inner, 200, x, 200)
            wall(inner, 5200, x, 5200)
            wall(inner, 200, inner, 5200)
            wall(x, 200, x, 2000)
            wall(x, 2900, x, 5200)
        }
        wall(6200, 2000, 6400, 2000)
        wall(6200, 2900, 6400, 2900)
        val rest = line("A-DOOR", 6200, 2000, 5300, 2000) + "0\nARC\n5\n${(next++).toString(16).uppercase()}\n100\nAcDbEntity\n8\nA-DOOR\n100\nAcDbCircle\n10\n6200\n20\n2000\n30\n0\n40\n900\n100\nAcDbArc\n50\n90\n51\n180\n" +
            line("AXES", 6300, -1000, 6300, 6400)
        return File(folder.root, "flat.dxf").apply {
            writeText(
                "0\nSECTION\n2\nHEADER\n9\n\$ACADVER\n1\nAC1015\n9\n\$INSUNITS\n70\n4\n9\n\$HANDSEED\n5\nFFFF\n0\nENDSEC\n" +
                    "0\nSECTION\n2\nENTITIES\n$walls${rest}0\nENDSEC\n0\nEOF\n",
            )
        }
    }

    /** The plan on paper at 1:50, as another program would print it. */
    private fun printed(): File = File(folder.root, "flat.pdf").also { pdf ->
        inside(house()) { DrawingEditor(it).savePdf(JSONObject("""{"scale":50,"paper":"A3"}"""), pdf.path).getOrThrow() }
    }

    private val MainActivity.words: List<String> get() = views(this).filterIsInstance<TextView>().map { it.text.toString() }

    private val dialog: AlertDialog get() = ShadowDialog.getLatestDialog() as AlertDialog

    private fun boxes(): List<EditText> = views(dialog.window!!.decorView).filterIsInstance<EditText>()

    @Test
    fun aPageOfAPdfBecomesADrawing() {
        val c = main(viewOf(printed()))
        val screen = c.get()
        until("the page is offered") { question() == screen.getString(R.string.pdf_has_lines) }
        answer(BUTTON_POSITIVE)
        until("its scale is asked") { boxes().size == 1 }
        // the page does not say its scale: a person types it
        boxes().single().setText("50")
        answer(BUTTON_POSITIVE)
        opened("flat.dxf")
        until("it says what was made; ${screen.words}") { screen.words.any { "1:50" in it } }
        // the layers of the plan are there again, and the walls are as long as they are
        val walls = RectBounds.fromEntities(OpenDrawing.document!!.entities.filter { it.layer == "A-WALL" })
        assertEquals(10600.0, walls.maxX - walls.minX, 1.0)
        assertEquals(5400.0, walls.maxY - walls.minY, 1.0)
        assertTrue("it lies among the drawings of the app", FileLibraryStore(app).ownFiles().any { it.name == "flat.dxf" })
    }

    /** A page that names no scale: a finger goes along a length that the person knows, and the same file has the right sizes. */
    @Test
    fun aKnownLengthPutsThePageToScale() {
        val pdf = File(folder.root, "bare.pdf")
        inside(house()) { DrawingEditor(it).savePdf(JSONObject("""{"scale":50,"paper":"A3","strip":false}"""), pdf.path).getOrThrow() }
        val screen = main(viewOf(pdf)).get()
        until("the page is offered") { question() == screen.getString(R.string.pdf_has_lines) }
        answer(BUTTON_POSITIVE)
        until("its scale is asked") { boxes().size == 1 }
        assertEquals("", boxes().single().text.toString())
        answer(BUTTON_POSITIVE)
        opened("bare.dxf")
        until("a finger is asked for") { screen.privately<DrawTool?>("drawing") != null }
        val tool: DrawTool = screen.privately("drawing")
        assertTrue("the ends of lines draw the finger to them", tool.snaps)
        fun walls() = RectBounds.fromEntities(OpenDrawing.document!!.entities.filter { it.layer == "A-WALL" })
        val wrong = walls()
        assertEquals("read at 1:100", 21200.0, wrong.maxX - wrong.minX, 2.0)
        tool.points += listOf(Point2(wrong.minX, wrong.minY), Point2(wrong.maxX, wrong.minY))
        press(screen, R.string.ul_scale_next)
        until("the length is asked") { boxes().size == 1 }
        boxes().single().setText("10600")
        answer(BUTTON_POSITIVE)
        until("it is made anew; ${screen.words}") { screen.words.any { "1:50" in it } }
        assertEquals(10600.0, walls().let { it.maxX - it.minX }, 1.0)
        worked()
        assertEquals("one file and not two", listOf("bare.dxf"), FileLibraryStore(app).ownFiles().map { it.name })
        assertEquals("the file holds the right sizes", 10600.0, inside(FileLibraryStore(app).ownFiles().single()) { s -> DrawingEditor(s).scene("x").getOrThrow() }.let { d -> RectBounds.fromEntities(d.entities.filter { it.layer == "A-WALL" }).let { it.maxX - it.minX } }, 1.0)
    }

    @Test
    fun aPageWithoutLinesGoesUnderASketch() {
        val scan = File(folder.root, "scan.pdf").apply { writeBytes(emptyPage()) }
        val screen = main(viewOf(scan)).get()
        until("the app has looked into it") { question() != null }
        assertEquals(screen.getString(R.string.pdf_scan), question())
        answer(BUTTON_NEGATIVE)
        assertNull(question())
    }

    /** One page with nothing on it. */
    private fun emptyPage(): ByteArray {
        val parts = listOf("<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]>>")
        val out = StringBuilder("%PDF-1.4\n")
        val at = parts.mapIndexed { i, p -> out.length.also { out.append("${i + 1} 0 obj\n$p\nendobj\n") } }
        val table = out.length
        out.append("xref\n0 4\n0000000000 65535 f \n")
        at.forEach { out.append(String.format(java.util.Locale.US, "%010d 00000 n \n", it)) }
        return out.append("trailer\n<</Size 4/Root 1 0 R>>\nstartxref\n$table\n%%EOF\n").toString().toByteArray(Charsets.US_ASCII)
    }

    @Test
    fun theWallsOfAPlanBecomeASketch() {
        val screen = mainWith(house()).get()
        press(screen, R.id.actionMeasure, R.string.tool_walls)
        until("the walls are found; ${screen.words}") { screen.words.any { "rooms 2" in it } }
        assertTrue("${screen.words}", screen.words.any { it == "Walls 5, rooms 2 (50.0 m²), doors 1, windows 0" })
        // a touch leaves the smaller room out, another one takes it back
        screen.canvas.finger(Point2(8400.0, 2700.0))
        until("one room is out; ${screen.words}") { screen.words.any { "rooms 1 (30.0 m²)" in it } }
        screen.canvas.finger(Point2(8400.0, 2700.0))
        until("it is back; ${screen.words}") { screen.words.any { "rooms 2" in it } }
        // other layers than the app has taken: nothing is a wall there, and it says so
        press(screen, "Walls on: A-WALL")
        val layers = views(dialog.window!!.decorView).filterIsInstance<android.widget.ListView>().single()
        assertEquals(listOf(0), (0 until layers.count).filter { layers.isItemChecked(it) })
        val axes = (0 until layers.count).single { layers.getItemAtPosition(it) == "AXES" }
        layers.setItemChecked(0, false)
        layers.setItemChecked(axes, true)
        answer(BUTTON_POSITIVE)
        until("it finds nothing; ${screen.words}") { screen.words.any { "no two parallel lines" in it } }
        // a touch of a wall takes its layer again
        screen.canvas.finger(Point2(3000.0, 0.0))
        until("the walls are back; ${screen.words}") { screen.words.any { "rooms 2" in it } }
        press(screen, "Make a house sketch")
        until("the sketch is open; ${question()} ${screen.words}") { screen.words.any { "The plan stayed as it was" in it || "The plan stays as it was" in it } }
        worked()
        val sketch = inside(FileLibraryStore(app).ownFiles().single { it.name.startsWith("flat - ") }) { DrawingEditor(it).sketch().getOrThrow() }
        val rooms = sketch.getJSONArray("rooms")
        assertEquals("rooms without a name on the plan get one", setOf("Room 1", "Room 2"), (0 until rooms.length()).map { rooms.getJSONObject(it).getJSONObject("label").getString("text") }.toSet())
        assertEquals(1, sketch.getJSONArray("openings").length())
        assertTrue("the tool is not for a sketch", screen.words.none { it == "Find walls and rooms" })
    }
}
