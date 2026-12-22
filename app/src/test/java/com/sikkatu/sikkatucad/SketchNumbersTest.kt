// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The areas and the sides of a sketch over its rooms: read at any zoom, and nothing over anything else. */
class SketchNumbersTest {

    private fun room(handle: String, name: String, x: Double, y: Double, w: Double, h: Double, label: Boolean = true): SketchNumbers.Room {
        val pts = listOf(Point2(x, y), Point2(x + w, y), Point2(x + w, y + h), Point2(x, y + h))
        val (cx, cy) = Pair(x + w / 2, y + h / 2)
        val wide = name.length * 150.0
        return SketchNumbers.Room(
            handle, name, "${w * h / 1e6} m²", pts, Point2(cx, cy), if (label) SketchNumbers.Label("L$handle", RectBounds(cx - wide / 2, cy - 125, cx + wide / 2, cy + 125)) else null,
            listOf(w, h, w, h).map { "${it / 1000} m" },
        )
    }

    /** A flat of six rooms, 12 x 9 m, one of them narrow. */
    private val rooms = listOf(
        room("1", "Living room", 0.0, 0.0, 6000.0, 5000.0),
        room("2", "Kitchen", 6000.0, 0.0, 4000.0, 5000.0),
        room("3", "Bathroom", 10000.0, 0.0, 2000.0, 2500.0),
        room("4", "WC", 10000.0, 2500.0, 2000.0, 2500.0),
        room("5", "Corridor", 0.0, 5000.0, 12000.0, 1200.0),
        room("6", "Bedroom", 0.0, 6200.0, 5000.0, 2800.0),
    )
    private val plot = SketchNumbers.Plot("600 m² · house 18 %", listOf(Point2(-4000.0, -4000.0), Point2(16000.0, -4000.0), Point2(16000.0, 12000.0), Point2(-4000.0, 12000.0)))

    private fun marks(pxPerUnit: Double, picked: String? = null): Pair<List<SheetMark>, SheetScreen> {
        val screen = screen(pxPerUnit, 1280, 800, Point2(-4000.0, -4000.0))
        return SketchNumbers(rooms, plot, picked).on(screen) to screen
    }

    @Test
    fun nothingIsWrittenOverAnythingElseAtAnyZoom() {
        for (k in listOf(0.01, 0.02, 0.03, 0.04, 0.05, 0.08, 0.12, 0.2, 0.4)) {
            val (all, screen) = marks(k, picked = "2")
            val said = all.filter { it.text.isNotEmpty() }
            val boxes = said.map { MarkBox.of(it, screen) }
            for (i in boxes.indices) for (j in 0 until i) assertFalse("at $k: ${said[i].text} over ${said[j].text}", boxes[i].meets(boxes[j]))
        }
    }

    /** The room [r] on the screen. */
    private fun walls(r: SketchNumbers.Room, screen: SheetScreen): MarkBox {
        val (x0, y1) = screen.at(r.pts[0])
        val (x1, y0) = screen.at(r.pts[2])
        return MarkBox(x0, y0, x1, y1)
    }

    @Test
    fun aNameStaysInsideOfItsRoomAtAnyZoom() {
        // the name begins at the left third of the room and runs over the wall into the next one
        val guest = room("8", "Guest bedroom", 0.0, 0.0, 3600.0, 4000.0).let { it.copy(label = SketchNumbers.Label("L8", RectBounds(1100.0, 1900.0, 3900.0, 2150.0))) }
        for (k in listOf(0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0)) {
            val screen = screen(k, 1280, 800)
            val all = SketchNumbers(listOf(guest), null).on(screen)
            assertEquals("at $k the name of the drawing gives way", listOf("L8"), all.mapNotNull { it.instead })
            val room = walls(guest, screen)
            for (m in all.filter { it.text.isNotEmpty() }) {
                val b = MarkBox.of(m, screen)
                assertTrue("at $k: ${m.text}", b.left >= room.left && b.right <= room.right && b.top >= room.top && b.bottom <= room.bottom)
            }
        }
    }

    @Test
    fun aNameIsReadWithTheAreaAtAnyZoom() {
        for (k in listOf(0.03, 0.08, 0.3)) {
            val (all, _) = marks(k)
            val kitchen = all.singleOrNull { it.text == "Kitchen\n20.0 m²" }
            assertEquals("at $k the one in the drawing is not drawn: ${all.map { it.text }}", "L2", kitchen?.instead)
            assertTrue("letters that can be read and cover no room: ${kitchen?.size}", kitchen!!.size in 9f..15f)
        }
    }

    @Test
    fun aTinyNameThatFitsItsRoomIsLeftInTheDrawing() {
        val k = 0.008
        val (all, _) = marks(k)
        assertTrue("the bathroom is 16 px wide, its name is inside of it", all.none { it.instead == "L3" })
    }

    @Test
    fun theSidesAreNotSaidTwiceWhenTheSizesAreOn() {
        val screen = screen(0.08, 1280, 800, Point2(-4000.0, -4000.0), sized = true)
        val all = SketchNumbers(rooms, plot, picked = "2").on(screen)
        assertTrue("the areas are there", all.any { it.tone == SheetMark.Tone.AREA })
        assertTrue("the sides are the sizes' to say", all.none { it.tone == SheetMark.Tone.SIDE })
    }

    @Test
    fun aRoomOfFourSidesSaysItsSizeOnceAndThePickedOneAllOfThem() {
        val sides = { picked: String? -> marks(0.1, picked).first.filter { it.tone == SheetMark.Tone.SIDE && it.text in listOf("4.0 m", "5.0 m") } }
        // 4 x 5 m is the kitchen, 5 m are a side of the living room and of the bedroom too
        assertEquals(1, sides(null).count { it.text == "4.0 m" })
        assertEquals(2, sides("2").count { it.text == "4.0 m" })
        assertTrue("a side that goes up is read from the bottom", sides(null).filter { it.text == "5.0 m" }.any { it.angle == -90f })
    }

    @Test
    fun aRoomWithNoPlaceForItsNumberGoesWithout() {
        val (all, _) = marks(0.01)
        assertTrue("the bathroom is 20 px wide", all.none { "Bathroom" in it.text })
    }

    @Test
    fun aNameThatIsTooLongForItsRoomGoesIntoTwoRows() {
        val narrow = room("8", "Guest bedroom", 0.0, 0.0, 3000.0, 4000.0)
        val area = SketchNumbers(listOf(narrow), null).on(screen(0.025, 800, 600)).first { it.tone == SheetMark.Tone.AREA }
        assertEquals("Guest\nbedroom\n12.0 m²", area.text)
    }

    @Test
    fun aNameOfAnotherProgramIsAsWideAsItIsSeen() {
        val r = room("9", "Kitchen", 0.0, 0.0, 6000.0, 5000.0)
        val loose = r.copy(label = SketchNumbers.Label("L9", RectBounds(2000.0, 2400.0, 2001.0, 2650.0), loose = true))
        val screen = screen(0.1, 1000, 800)
        val area = SketchNumbers(listOf(loose), null).on(screen).first { it.tone == SheetMark.Tone.AREA }
        val wide = screen.measure("Kitchen", DrawingText.textSize(25.0, DrawingText.DEFAULT_CAP_RATIO))
        assertEquals("at the middle of the name", screen.at(Point2(2000.0, 0.0)).first + wide / 2, area.x, 0.5f)
    }

    @Test
    fun thePlotIsWrittenWhereNoButtonsAre() {
        val area = plot.pts
        for (top in listOf(100f, 30f)) {
            val screen = SheetScreen(1280, 800, 0.04, 1f, at = { p -> Pair(((p.x + 8000) * 0.04).toFloat(), (top + (12000.0 - p.y) * 0.04).toFloat()) }, measure = { t, s -> t.length * s * 0.6f })
            val mark = SketchNumbers(emptyList(), SketchNumbers.Plot("600 m²", area)).on(screen).single()
            assertTrue("the plot begins at $top: ${mark.y}", if (top > 90f) mark.y < top else mark.y > top + 640f)
        }
    }

    @Test
    fun aRoomWithoutANameHasItsAreaInTheMiddle() {
        val lone = room("7", "", 0.0, 0.0, 4000.0, 3000.0, label = false)
        val screen = screen(0.1, 800, 600)
        val area = SketchNumbers(listOf(lone), null).on(screen).single { it.tone == SheetMark.Tone.AREA }
        assertEquals("12.0 m²", area.text)
        assertEquals(screen.at(Point2(2000.0, 1500.0)), Pair(area.x, area.y))
    }

    companion object {
        /** A sheet with [origin] in its lower left corner; a letter is 0.6 of its height wide. */
        fun screen(pxPerUnit: Double, width: Int, height: Int, origin: Point2 = Point2(0.0, 0.0), sized: Boolean = false) = SheetScreen(
            width, height, pxPerUnit, 1f,
            at = { p -> Pair(((p.x - origin.x) * pxPerUnit).toFloat(), (height - (p.y - origin.y) * pxPerUnit).toFloat()) },
            measure = { text, size -> text.length * size * 0.6f },
            sized = sized,
        )
    }
}
