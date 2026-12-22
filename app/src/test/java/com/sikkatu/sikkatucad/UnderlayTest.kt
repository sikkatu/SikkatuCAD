// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** A picture under the drawing: where it lies, and what is kept of it. */
class UnderlayTest {

    @get:Rule
    val folder = TemporaryFolder()

    /** 2000 x 1000 pixels, 10 mm each, with the upper left corner at (1000, 9000). */
    private val scan = Underlay(1, "1.jpg", 2000, 1000, Point2(1000.0, 9000.0), 10.0)

    private fun same(a: Point2, b: Point2) {
        assertEquals("$a is $b", a.x, b.x, 1e-6)
        assertEquals("$a is $b", a.y, b.y, 1e-6)
    }

    @Test
    fun aNewPictureFillsMostOfWhatIsSeenAndKeepsItsShape() {
        val u = Underlay.placed(1, "1.jpg", 2000, 1000, RectBounds(0.0, 0.0, 40_000.0, 28_000.0), negative = true)
        assertEquals(36_000.0, u.bounds.width, 1e-6)
        assertEquals(18_000.0, u.bounds.height, 1e-6)
        same(Point2(20_000.0, 14_000.0), u.toSheet(1000.0, 500.0))
        assertFalse(u.scaled)
    }

    @Test
    fun aLineOfKnownLengthPutsThePictureToScale() {
        // the wall from pixel (100, 200) to (500, 200) is 4000 mm as it lies; it is 8 m long
        val (a, b) = scan.toSheet(100.0, 200.0) to scan.toSheet(500.0, 200.0)
        val u = scan.scaledBy(a, b, 8000.0)!!
        assertTrue(u.scaled)
        assertEquals(20.0, u.unit, 1e-9)
        same(a, u.toSheet(100.0, 200.0)) // the end that was touched first stays
        same(Point2(a.x + 8000.0, a.y), u.toSheet(500.0, 200.0))
        assertNull("a line without length", scan.scaledBy(a, a, 8000.0))
        assertNull(scan.scaledBy(a, b, 0.0))
        assertNull(scan.scaledBy(a, b, Double.NaN))
    }

    @Test
    fun aSlantingPhotoIsStraightenedByTheSameLine() {
        val slanting = scan.turnedBy(7.0)
        val (a, b) = slanting.toSheet(100.0, 200.0) to slanting.toSheet(500.0, 200.0)
        assertTrue(Underlay.nearlyLevel(a, b))
        val level = slanting.scaledBy(a, b, 4000.0, level = true)!!
        assertEquals(0.0, level.angle, 1e-9)
        same(Point2(a.x + 4000.0, a.y), level.toSheet(500.0, 200.0))
        val kept = slanting.scaledBy(a, b, 4000.0)!!
        assertEquals("not when it is not asked for", 7.0, kept.angle, 1e-9)
        // a wall that goes up is made upright, one at 45 degrees was meant to be so
        assertEquals(3.0, Underlay.slope(Point2(0.0, 0.0), Point2(-Math.sin(Math.toRadians(3.0)), Math.cos(Math.toRadians(3.0)))), 1e-9)
        assertFalse(Underlay.nearlyLevel(Point2(0.0, 0.0), Point2(1.0, 1.0)))
        assertFalse("it is level already", Underlay.nearlyLevel(Point2(0.0, 0.0), Point2(1000.0, 0.0)))
    }

    @Test
    fun aTurnIsAboutTheMiddle() {
        val turned = scan.turnedBy(90.0)
        same(scan.toSheet(1000.0, 500.0), turned.toSheet(1000.0, 500.0))
        assertEquals(scan.bounds.width, turned.bounds.height, 1e-6)
    }

    @Test
    fun thePlansOfOnePdfShareTheirScale() {
        val first = scan.copy(source = "pdf:abc").scaledBy(Point2(0.0, 0.0), Point2(100.0, 0.0), 250.0)!!
        val next = Underlay.placed(2, "2.jpg", 2000, 1000, RectBounds(0.0, 0.0, 100.0, 100.0), true).copy(source = "pdf:abc")
        val placed = first.placeFor(next)!!
        assertEquals(2, placed.storey)
        assertEquals("2.jpg", placed.image)
        assertEquals(first.unit, placed.unit, 0.0)
        assertEquals(first.corner, placed.corner)
        assertTrue(placed.scaled)
        assertNull("another file", first.placeFor(next.copy(source = "pdf:def")))
        assertNull("a page of another size", first.placeFor(next.copy(width = 1000)))
        assertNull("two photos have nothing in common", first.copy(source = "").placeFor(next.copy(source = "")))
        assertNull("no scale yet", scan.copy(source = "pdf:abc").placeFor(next))
    }

    // ---- what is kept

    private val drawing = "file:///drawings/house.dxf"

    @Test
    fun aDrawingHasAPictureForEachStoreyAndKeepsThem() {
        val store = UnderlayStore(folder.root)
        assertEquals(emptyList<Underlay>(), store.of(drawing))
        val names = (1..2).map { n -> store.newImage(drawing, "jpg") { it.writeText("picture $n") }.also { store.put(drawing, scan.copy(storey = n, image = it, angle = 3.5, source = "pdf:x")) } }
        val kept = UnderlayStore(folder.root).of(drawing)
        assertEquals(listOf(1, 2), kept.map { it.storey })
        assertEquals(scan.copy(storey = 2, image = names[1], angle = 3.5, source = "pdf:x"), kept[1])
        assertEquals("picture 2", store.image(drawing, kept[1]).readText())
        assertEquals("another drawing has none", emptyList<Underlay>(), store.of("file:///drawings/other.dxf"))
    }

    @Test
    fun aPictureThatIsReplacedOrTakenAwayLeavesNothingBehind() {
        val store = UnderlayStore(folder.root)
        fun add(): Underlay = scan.copy(image = store.newImage(drawing, "jpg") { it.writeText("x") }).also { store.put(drawing, it) }
        val first = add()
        val second = add()
        assertFalse(store.image(drawing, first).exists())
        store.put(drawing, second.copy(opacity = 30)) // the same picture, paler
        assertTrue(store.image(drawing, second).exists())
        assertEquals(30, store.of(drawing).single().opacity)
        store.remove(drawing, 1)
        assertEquals(emptyList<File>(), folder.root.walkTopDown().filter { it.isFile }.toList())
    }

    @Test
    fun aPictureThatWasNotWrittenIsNotThere() {
        val store = UnderlayStore(folder.root)
        val failed = runCatching { store.newImage(drawing, "jpg") { it.writeText("half"); error("no space") } }
        assertNotNull(failed.exceptionOrNull())
        assertEquals(emptyList<File>(), folder.root.walkTopDown().filter { it.isFile }.toList())
        // a list that names a file which is gone, or that is no list at all, is an empty one
        store.put(drawing, scan)
        assertEquals(emptyList<Underlay>(), store.of(drawing))
        folder.root.walkTopDown().first { it.isFile }.writeText("{")
        assertEquals(emptyList<Underlay>(), store.of(drawing))
    }

    @Test
    fun thePicturesOfADrawingThatIsGoneAreTakenAway() {
        val store = UnderlayStore(folder.root)
        for (d in listOf("file:///a.dxf", "file:///b.dxf")) store.put(d, scan.copy(image = store.newImage(d, "jpg") { it.writeText("x") }))
        store.clean { it == "file:///a.dxf" }
        assertEquals(1, store.of("file:///a.dxf").size)
        assertEquals(1, folder.root.listFiles()!!.size)
    }

    @Test
    fun aPhotoIsThinnedOutNoMoreThanItMay() {
        assertEquals(1, UnderlayPictures.sample(4000, 3000, 3000))
        assertEquals(2, UnderlayPictures.sample(8000, 6000, 3000))
        assertEquals(4, UnderlayPictures.sample(9000, 12_000, 3000))
        assertTrue(UnderlayPictures.isPicture("Plan 1.PDF") && UnderlayPictures.isPicture("photo.jpeg"))
        assertFalse(UnderlayPictures.isPicture("house.dxf"))
        assertFalse("some apps say this of a DWG", UnderlayPictures.isPictureType("image/vnd.dwg"))
    }
}
