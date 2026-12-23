// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.widget.TextView
import java.io.File
import kotlin.math.cos
import kotlin.math.sin
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A circle or an arc that the file holds as lines: a touch on one of them chooses the whole curve, a button makes it a real one. */
class LineCircleScreenTest : ScreenTest() {

    private fun line(h: Int, a: Point2, b: Point2) =
        "0\nLINE\n5\n${h.toString(16).uppercase()}\n100\nAcDbEntity\n8\nPIPES\n62\n52\n100\nAcDbLine\n10\n${a.x}\n20\n${a.y}\n30\n0\n11\n${b.x}\n21\n${b.y}\n31\n0\n"

    /** The first [n] of the 36 lines of a circle. */
    private fun ring(from: Int, x: Double, r: Double, n: Int = 36) = (0 until n).joinToString("") { i ->
        fun at(k: Int) = Math.toRadians(k % 36 * 10.0).let { Point2(x + r * cos(it), r * sin(it)) }
        line(from + i, at(i), at(i + 1))
    }

    private fun file(lines: String, blocks: String = "") = File(folder.root, "circles.dxf").apply {
        writeText(
            "0\nSECTION\n2\nHEADER\n9\n\$ACADVER\n1\nAC1015\n9\n\$INSUNITS\n70\n4\n0\nENDSEC\n" +
                "0\nSECTION\n2\nBLOCKS\n${blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n${lines}0\nENDSEC\n0\nEOF\n",
        )
    }

    /** Two circles of 36 lines each, of 250 and 100 mm, and a line across the first. */
    private fun drawing(): File = file(ring(0x100, 0.0, 250.0) + ring(0x200, 1000.0, 100.0) + line(0x300, Point2(-250.0, 0.0), Point2(250.0, 0.0)))

    private fun MainActivity.touch(x: Double, y: Double) {
        onCanvasTap(x, y, 5.0)
        worked()
        pass(200)
    }

    private val MainActivity.words: List<String> get() = views(this).filterIsInstance<TextView>().map { it.text.toString() }

    private val MainActivity.outlined: Picked get() = canvas.privately("selected")

    @Test
    fun aTouchOnOneLineChoosesTheWholeCircle() {
        val screen = mainWith(drawing()).get()
        assertEquals(73, shown)
        screen.touch(0.0, 249.5)
        val words = screen.words
        for (w in listOf("Circle of 36 lines", "PIPES", "Diameter", "500 mm", "0; 0", "Make a circle", "All such circles and arcs (2)")) assertTrue("$w in $words", w in words)
        val circle = screen.outlined.shapes.single() as PickShape.Circle
        assertEquals(250.0, circle.r, 0.01)

        // the one line can be had too
        press(screen, "This line only")
        assertTrue(screen.words.toString(), "Line" in screen.words && "Make a circle" !in screen.words)
        assertTrue(screen.outlined.shapes.single() is PickShape.Line)

        // the line across the circle is a line
        screen.touch(100.0, 0.0)
        assertTrue(screen.words.toString(), "Line" in screen.words && "Make a circle" !in screen.words)
    }

    @Test
    fun aButtonMakesItACircleAndUndoTakesItBack() {
        val screen = mainWith(drawing()).get()
        screen.touch(0.0, 249.5)
        press(screen, "Make a circle")
        until("the circle is there") { shown == 73 - 36 + 1 }
        until("its panel; ${screen.words}") { "Circle" in screen.words && "PIPES" in screen.words }
        screen.edit { it.undo() }
        assertEquals("the lines are back", 73, shown)

        screen.touch(0.0, 249.5)
        press(screen, "All such circles and arcs (2)")
        until("both circles are there") { shown == 3 }
        assertEquals(2, OpenDrawing.document!!.entities.count { it is DxfCircle })
        screen.edit { it.undo() }
        assertEquals("one step back", 73, shown)
    }

    /** A bend of a pipe: nine lines of a circle, and a straight one goes on from its end. */
    @Test
    fun aBendIsAnArc() {
        val screen = mainWith(file(ring(0x100, 0.0, 300.0, 9) + line(0x200, Point2(0.0, 300.0), Point2(-1000.0, 300.0)))).get()
        screen.touch(300 * cos(0.785), 300 * sin(0.785))
        val words = screen.words
        for (w in listOf("Arc of 9 lines", "Radius", "300 mm", "Angle", "90°", "Length", "471.239 mm", "Make an arc")) assertTrue("$w in $words", w in words)
        assertTrue("it is the only one: $words", words.none { "All such" in it })
        val arc = screen.outlined.shapes.single() as PickShape.Arc
        assertEquals(90.0, arc.a1 - arc.a0, 0.01)
        press(screen, "Make an arc")
        until("the arc is there") { shown == 2 }
        until("its panel; ${screen.words}") { "Arc" in screen.words && "Radius" in screen.words }
        screen.edit { it.undo() }
        assertEquals(10, shown)
    }

    /** What a block holds is made in the block, from the panel of any place where it stands. */
    @Test
    fun theCirclesOfABlockAreMadeInTheBlock() {
        val block = "0\nBLOCK\n8\n0\n2\nVALVE\n70\n0\n10\n0\n20\n0\n30\n0\n${ring(0x100, 0.0, 250.0)}${ring(0x200, 1000.0, 300.0, 9)}0\nENDBLK\n8\n0\n"
        fun place(h: Int, y: Int) = "0\nINSERT\n5\n$h\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockReference\n2\nVALVE\n10\n0\n20\n$y\n30\n0\n"
        val screen = mainWith(file(place(300, 0) + place(301, 2000), block)).get()
        screen.touch(0.0, 2249.5)
        val words = screen.words
        for (w in listOf("Block", "VALVE", "Make circles and arcs (2)")) assertTrue("$w in $words", w in words)
        press(screen, "Make circles and arcs (2)")
        until("nothing is left to make; ${screen.words}") { "VALVE" in screen.words && "Make circles and arcs (2)" !in screen.words }
        assertEquals(0, DrawingEditor(OpenDrawing.session!!).lineCirclesOf("VALVE").getOrThrow())
        screen.edit { it.undo() }
        assertEquals(2, DrawingEditor(OpenDrawing.session!!).lineCirclesOf("VALVE").getOrThrow())
    }
}
