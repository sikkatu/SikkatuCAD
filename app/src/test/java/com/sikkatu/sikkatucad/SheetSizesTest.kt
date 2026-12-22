// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The sizes along the lines of a drawing: each one can be read, whatever is drawn and however near one looks. */
class SheetSizesTest {

    private fun rect(x0: Double, y0: Double, x1: Double, y1: Double) =
        DxfPolyline(listOf(Point2(x0, y0), Point2(x1, y0), Point2(x1, y1), Point2(x0, y1)), true, "0")

    private fun line(x0: Double, y0: Double, x1: Double, y1: Double) = DxfLine(Point2(x0, y0), Point2(x1, y1), "0")

    private val middle = Point2(5000.0, 4000.0)

    /** Two rooms with a wall of 120 between them and one above, doors and windows in the walls, 10 x 8 m. */
    private val house = listOf(
        rect(0.0, 0.0, 5400.0, 5000.0), rect(5520.0, 10.0, 10000.0, 4990.0), rect(0.0, 5120.0, 10000.0, 8000.0),
        line(1500.0, 0.0, 3000.0, 0.0), line(7000.0, 0.0, 8200.0, 0.0), line(5460.0, 1000.0, 5460.0, 1900.0), line(2000.0, 5060.0, 2900.0, 5060.0),
        line(0.0, 6000.0, 0.0, 7200.0), line(3000.0, 8000.0, 4500.0, 8000.0),
    )

    private fun sizes(all: List<DxfEntity>, rounds: List<SheetSizes.Round> = emptyList(), whole: List<SheetSizes.Side> = emptyList()) =
        SheetSizes(SheetSizes.sidesOf(all, middle), rounds, whole, { DrawingUnits.along(it, "Millimeters").filter { c -> c.isDigit() } })

    private fun screen(k: Double, origin: Point2 = Point2(-1500.0, -1500.0)) = SketchNumbersTest.screen(k, 1280, 800, origin)

    private val ZOOMS = listOf(0.01, 0.02, 0.04, 0.06, 0.08, 0.1, 0.15, 0.3, 0.8)

    @Test
    fun noNumberIsWrittenOverAnotherOneAtAnyZoom() {
        for (k in ZOOMS) {
            val s = screen(k)
            val all = sizes(house).on(s, emptyList())
            val boxes = all.map { MarkBox.of(it.mark, s) }
            for (i in boxes.indices) {
                for (j in 0 until i) assertFalse("at $k: ${all[i].mark.text} over ${all[j].mark.text}", boxes[i].meets(boxes[j]))
                for (j in all.indices) if (i != j) assertFalse("at $k: the line of ${all[j].mark.text} through ${all[i].mark.text}", all[j].line.crosses(boxes[i]))
                assertTrue("at $k: ${all[i].mark.text} is on the screen and not under its buttons", boxes[i].left >= 0f && boxes[i].right <= 1280f && boxes[i].top >= SheetScreen.BUTTONS && boxes[i].bottom <= 800f)
            }
        }
    }

    @Test
    fun aNameIsNotWrittenOver() {
        for (k in ZOOMS) {
            val s = screen(k)
            // names in the middle of the rooms, and one that stands close to a wall
            val names = listOf(Point2(2700.0, 2500.0), Point2(7700.0, 400.0), Point2(5000.0, 6500.0)).map { p -> s.at(p).let { (x, y) -> MarkBox(x - 40, y - 14, x + 40, y + 14) } }
            for (z in sizes(house).on(s, names)) for (n in names) {
                assertFalse("at $k: ${z.mark.text}", MarkBox.of(z.mark, s).meets(n))
                assertFalse("at $k: the line of ${z.mark.text}", z.line.crosses(n))
                assertFalse("at $k: a foot of ${z.mark.text}", z.feet.any { it.crosses(n) })
            }
        }
    }

    /** Hand-drawn: no two sides of it are equal. */
    private fun drawn(x0: Double, y0: Double, x1: Double, y1: Double) =
        DxfPolyline(listOf(Point2(x0, y0), Point2(x1 + 20, y0), Point2(x1, y1), Point2(x0 + 30, y1 - 40)), true, "0")

    private fun uprights(all: List<SheetSize>) = all.count { abs(it.mark.angle) > 80f }

    @Test
    fun theFacesOfAWallAreMeasuredOnceUntilTheyAreSeenApart() {
        val rooms = listOf(drawn(0.0, 0.0, 5400.0, 5000.0), drawn(5520.0, 0.0, 10000.0, 5000.0))
        // the wall between them is 6 px thick, then 24
        assertEquals("the outer walls and the one between", 3, uprights(sizes(rooms).on(screen(0.05), emptyList())))
        assertEquals("each face", 4, uprights(sizes(rooms).on(SketchNumbersTest.screen(0.2, 2400, 1400, Point2(-1000.0, -1000.0)), emptyList())))
    }

    @Test
    fun aRectangleHasTwoSizes() {
        assertEquals(listOf("5000", "5400"), sizes(house.take(1)).on(screen(0.08), emptyList()).map { it.mark.text })
        assertEquals("one that was drawn by hand has four", 4, sizes(listOf(drawn(0.0, 0.0, 5400.0, 5000.0))).on(screen(0.08), emptyList()).size)
        val again = DxfPolyline(house[0].let { (it as DxfPolyline).points + it.points[0] }, true, "0")
        assertEquals("the first corner is written again at the end", listOf("5000", "5400"), sizes(listOf(again)).on(screen(0.08), emptyList()).map { it.mark.text })
        // only the upper right corner of it is on the screen: its sizes are written there
        val corner = SketchNumbersTest.screen(0.2, 1280, 800, Point2(2000.0, 2500.0))
        assertEquals(listOf("5000", "5400"), sizes(house.take(1)).on(corner, emptyList()).map { it.mark.text })
    }

    @Test
    fun aSideThatIsOneWithTheWallOfTheNextRoomLeavesItsSizeToItsTwin() {
        // the right side of the first room lies on the wall of the second one, which is 20 longer
        val rooms = listOf(rect(0.0, 0.0, 5000.0, 4000.0), drawn(5020.0, 0.0, 10000.0, 4060.0))
        val all = sizes(rooms).on(screen(0.06), emptyList())
        assertTrue("${all.map { it.mark.text }}", all.any { it.mark.text == "4000" })
    }

    @Test
    fun equalLinesSideBySideAreMeasuredOnce() {
        val stair = (0..15).map { line(1000.0 + it * 300, 1000.0, 1000.0 + it * 300, 1900.0) }
        val all = sizes(stair).on(screen(0.08), emptyList())
        assertTrue("sixteen steps, 24 px from one to the next: ${all.size}", all.size in 1..6 && all.all { it.mark.text == "900" })
        val windows = listOf(line(0.0, 0.0, 1500.0, 0.0), line(4000.0, 0.0, 5500.0, 0.0))
        assertEquals("two windows of one wall are two", 2, sizes(windows).on(screen(0.08), emptyList()).size)
    }

    @Test
    fun theSizeOfAWallBetweenTwoRoomsIsInItsOwnRoom() {
        val s = screen(0.08)
        val rooms = listOf(drawn(0.0, 0.0, 5400.0, 5000.0), drawn(5520.0, 0.0, 10000.0, 6000.0))
        // around both of them goes the outline of the plot, which is no neighbour
        val all = sizes(rooms + rect(-1000.0, -1000.0, 11000.0, 7000.0)).on(s, emptyList())
        val left = all.filter { abs(it.mark.angle) > 80f && it.mark.text in listOf("4960", "5000") }.map { it.mark.x }
        val wall = s.at(Point2(5400.0, 0.0)).first
        assertTrue("the right wall of the left room, inside of it: $left, the wall is at $wall", left.any { it > wall - 40 && it < wall })
        assertTrue("its outer wall outside", left.any { it < s.at(Point2(0.0, 0.0)).first })
    }

    @Test
    fun aShortSizeStandsNearerThanALongOneAndBothOutside() {
        val s = screen(0.08)
        val all = sizes(listOf(house[0], house[3])).on(s, emptyList())
        val wall = s.at(Point2(0.0, 0.0)).second
        val window = all.single { it.mark.text == "1500" }
        val room = all.filter { it.mark.text == "5400" }.maxByOrNull { it.line.y0 }!!
        assertTrue("under the wall: ${window.line.y0}", window.line.y0 > wall + 8f)
        assertTrue("and farther: ${room.line.y0}", room.line.y0 > window.line.y0 + 8f)
        assertTrue("the others are outside too", all.all { it.line.y0 > wall || it.line.y0 < s.at(Point2(0.0, 5000.0)).second || it.line.x0 < s.at(Point2(0.0, 0.0)).first || it.line.x0 > s.at(Point2(5400.0, 0.0)).first })
    }

    @Test
    fun aSizeIsReadFromLeftToRightOrFromTheBottomUp() {
        val turned = sizes(listOf(rect(0.0, 0.0, 5000.0, 5000.0), rect(8000.0, 5000.0, 5500.0, 1000.0))).on(screen(0.08), emptyList())
        assertTrue(turned.isNotEmpty())
        assertTrue("${turned.map { it.mark.angle }}", turned.all { it.mark.angle == 0f || it.mark.angle == -90f })
    }

    @Test
    fun aLineThatGoesOffTheScreenHasItsNumberWhereItIsSeen() {
        // the screen shows the last 3 m of a wall of 100 m
        val s = SketchNumbersTest.screen(0.2, 1280, 800, Point2(97_000.0, -2000.0))
        val size = sizes(listOf(line(0.0, 0.0, 100_000.0, 0.0))).on(s, emptyList()).single()
        assertEquals("100000", size.mark.text)
        assertTrue("in the middle of the part that is seen: ${size.mark.x}", abs(size.mark.x - 300f) < 2f)
    }

    @Test
    fun theWholeIsMeasuredFirstAndItsSidesNotAgain() {
        val plot = rect(0.0, 0.0, 10000.0, 8000.0)
        val b = RectBounds(0.0, 0.0, 10000.0, 8000.0)
        val all = sizes(listOf(plot), whole = SheetSizes.wholeOf(b, "Width 10000", "Height 8000")).on(screen(0.06), emptyList())
        assertEquals("the sides of the plot are said by them", listOf("Height 8000", "Width 10000"), all.map { it.mark.text }.sorted())
        val s = screen(0.06)
        assertTrue("the width is under it", all.first { it.mark.text.startsWith("Width") }.line.y0 > s.at(Point2(0.0, 0.0)).second)
        assertTrue("the height to the right of it", all.first { it.mark.text.startsWith("Height") }.line.x0 > s.at(Point2(10000.0, 0.0)).first)
    }

    @Test
    fun aRoundHasItsWordsOutsideAndADotHasNone() {
        val s = screen(0.08)
        val door = SheetSizes.Round(Point2(2000.0, 2000.0), 900.0, 0.0, 90.0)
        val dot = SheetSizes.Round(Point2(6000.0, 2000.0), 50.0, 0.0, 360.0)
        val all = sizes(emptyList(), listOf(door, dot)).on(s, emptyList())
        assertEquals(listOf("900"), all.map { it.mark.text })
        val (cx, cy) = s.at(door.centre)
        assertTrue("up and to the right, where the arc is", all[0].mark.x > cx + 50 && all[0].mark.y < cy - 50)
        val taken = MarkBox.of(all[0].mark, s)
        assertTrue("another place when that one is taken", sizes(emptyList(), listOf(door)).on(s, listOf(taken)).single().mark.let { !MarkBox.of(it, s).meets(taken) })
    }

    @Test
    fun aBigDrawingIsMeasuredWhereItIsLookedAt() {
        // 200 x 200 rooms of 4 m: the first ones took all the numbers there were
        val town = (0 until 200).flatMap { x -> (0 until 200).map { y -> rect(x * 5000.0, y * 5000.0, x * 5000.0 + 4000, y * 5000.0 + 4000) } }
        val s = SketchNumbersTest.screen(0.05, 1280, 800, Point2(900_000.0, 900_000.0))
        val all = SheetSizes(SheetSizes.sidesOf(town, Point2(500_000.0, 500_000.0)), number = { "4000" })
        val shown = all.on(s, emptyList()).size
        assertTrue("about five rooms by three, two sizes each: $shown", shown >= 25)
        val t0 = System.nanoTime()
        repeat(20) { all.on(s, emptyList()) }
        assertTrue("a frame has 16 ms", (System.nanoTime() - t0) / 20 / 1e6 < 200)
        val far = SketchNumbersTest.screen(0.001, 1280, 800)
        assertTrue("from afar the rooms have no place for a number", all.on(far, emptyList()).isEmpty())
    }

    @Test
    fun aStrokeKnowsWhatPartOfItIsInABox() {
        val b = MarkBox(10f, 10f, 20f, 20f)
        assertEquals(Pair(0.25f, 0.5f), Stroke(0f, 15f, 40f, 15f).within(b))
        assertNull(Stroke(0f, 0f, 40f, 5f).within(b))
        assertNull(Stroke(0f, 25f, 40f, 25f).within(b))
        assertTrue(Stroke(12f, 12f, 13f, 13f).crosses(b))
        assertFalse("past the corner", Stroke(0f, 25f, 12f, 40f).crosses(b))
    }

    @Test
    fun aSizeIsAsExactAsItsDrawing() {
        AppLanguage.formatNumber(1.0, 1) // the language of the test is English
        assertEquals("900", DrawingUnits.along(900.06, "Millimeters"))
        assertEquals("5,440", DrawingUnits.along(5440.08, "Millimeters"))
        assertEquals("a part of a machine is measured finer", "2.55", DrawingUnits.along(2.55, "Millimeters"))
        assertEquals("3.875", DrawingUnits.along(3.8751, "Meters"))
        assertEquals("12.5", DrawingUnits.along(12.5, null))
    }

    @Test
    fun theArrowToTheNorthHasNoSize() {
        assertTrue(listOf("SKT_ROOM", "SKT_DOOR-2", "SKT_PLOT", "A-WALL", null).all { HouseSketch.isMeasured(it) })
        assertTrue(listOf("SKT_NORTH", "SKT_ENTRY").none { HouseSketch.isMeasured(it) })
    }
}
