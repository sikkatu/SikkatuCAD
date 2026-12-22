// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A canvas of 1000 x 600 pixels; the place of the drawing is counted as [DxfCanvasView] draws it. */
class SheetPanTest {
    private val width = 1000
    private val height = 600

    /** The left and the right edge of a drawing [content] pixels wide, moved by [pan], in pixels from the left of the canvas. */
    private fun across(content: Double, pan: Double): Pair<Double, Double> =
        SheetPan.offset(width, content).let { (it + pan) to (it + pan + content) }

    /** The top and the bottom edge of a drawing [content] pixels high, moved by [pan], in pixels from the top of the canvas. */
    private fun down(content: Double, pan: Double): Pair<Double, Double> =
        SheetPan.offset(height, content).let { (height - it - content + pan) to (height - it + pan) }

    private val sizes = listOf(5.0, 100.0, 536.0, 800.0, 936.0, 3_000.0, 90_000.0)

    @Test
    fun everyPlaceOfTheDrawingComesToTheMiddle() {
        for (size in sizes) {
            val x = SheetPan.limitsX(width, size)
            assertTrue("$size: the left edge", across(size, x.endInclusive).first >= width / 2.0)
            assertTrue("$size: the right edge", across(size, x.start).second <= width / 2.0)
            val y = SheetPan.limitsY(height, size)
            assertTrue("$size: the top edge", down(size, y.endInclusive).first >= height / 2.0)
            assertTrue("$size: the bottom edge", down(size, y.start).second <= height / 2.0)
        }
    }

    @Test
    fun theDrawingIsNeverLost() {
        for (size in sizes) {
            val x = SheetPan.limitsX(width, size)
            val kept = minOf(size, width / 4.0)
            assertEquals("$size: carried to the right", kept, width - across(size, x.endInclusive).first, 1e-6)
            assertEquals("$size: carried to the left", kept, across(size, x.start).second, 1e-6)
            val y = SheetPan.limitsY(height, size)
            val keptUp = minOf(size, height / 4.0)
            assertEquals("$size: carried down", keptUp, height - down(size, y.endInclusive).first, 1e-6)
            assertEquals("$size: carried up", keptUp, down(size, y.start).second, 1e-6)
        }
    }

    @Test
    fun aDrawingThatIsNotMovedIsAllowedWhereItStands() {
        for (size in sizes) {
            assertTrue("$size", 0.0 in SheetPan.limitsX(width, size))
            assertTrue("$size", 0.0 in SheetPan.limitsY(height, size))
        }
    }
}
