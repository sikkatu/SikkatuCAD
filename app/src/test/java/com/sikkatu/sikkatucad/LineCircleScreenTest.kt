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

/** A circle that the file holds as lines: a touch on one of them chooses the whole circle, a button makes it a real one. */
class LineCircleScreenTest : ScreenTest() {

    /** Two circles of 36 lines each, of 250 and 100 mm, and a line across the first. */
    private fun drawing(): File {
        fun line(h: Int, a: Point2, b: Point2) =
            "0\nLINE\n5\n${h.toString(16).uppercase()}\n100\nAcDbEntity\n8\nPIPES\n62\n52\n100\nAcDbLine\n10\n${a.x}\n20\n${a.y}\n30\n0\n11\n${b.x}\n21\n${b.y}\n31\n0\n"
        fun ring(from: Int, x: Double, r: Double) = (0 until 36).joinToString("") { i ->
            fun at(k: Int) = Math.toRadians(k % 36 * 10.0).let { Point2(x + r * cos(it), r * sin(it)) }
            line(from + i, at(i), at(i + 1))
        }
        val lines = ring(0x100, 0.0, 250.0) + ring(0x200, 1000.0, 100.0) + line(0x300, Point2(-250.0, 0.0), Point2(250.0, 0.0))
        return File(folder.root, "circles.dxf").apply {
            writeText("0\nSECTION\n2\nHEADER\n9\n\$ACADVER\n1\nAC1015\n9\n\$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n${lines}0\nENDSEC\n0\nEOF\n")
        }
    }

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
        for (w in listOf("Circle of 36 lines", "PIPES", "Diameter", "500 mm", "0; 0", "Make a circle", "All such circles (2)")) assertTrue("$w in $words", w in words)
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
        press(screen, "All such circles (2)")
        until("both circles are there") { shown == 3 }
        assertEquals(2, OpenDrawing.document!!.entities.count { it is DxfCircle })
        screen.edit { it.undo() }
        assertEquals("one step back", 73, shown)
    }
}
