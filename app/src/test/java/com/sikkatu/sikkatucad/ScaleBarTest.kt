// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ScaleBarTest {

    private fun label(value: Double, unit: ScaleBar.Unit) = ScaleBar.Label(value, unit)

    @Test
    fun niceNumbersAreOneTwoOrFiveTimesAPowerOfTen() {
        assertEquals(100.0, ScaleBar.nice(128.0)!!, 0.0)
        assertEquals(200.0, ScaleBar.nice(160.0)!!, 0.0)
        assertEquals(500.0, ScaleBar.nice(420.0)!!, 0.0)
        assertEquals(1000.0, ScaleBar.nice(800.0)!!, 0.0)
        assertEquals(0.005, ScaleBar.nice(0.0052)!!, 0.0)
        assertEquals(1.0, ScaleBar.nice(1.0)!!, 0.0)
        assertNull(ScaleBar.nice(0.0))
        assertNull(ScaleBar.nice(-3.0))
        assertNull(ScaleBar.nice(Double.NaN))
        assertNull(ScaleBar.nice(Double.POSITIVE_INFINITY))
    }

    @Test
    fun unitNamesOfTheCoreGiveMillimetresPerUnit() {
        assertEquals(1.0, ScaleBar.mmPerUnit("Millimeters")!!, 0.0)
        assertEquals(10.0, ScaleBar.mmPerUnit("Centimeters")!!, 0.0)
        assertEquals(1000.0, ScaleBar.mmPerUnit("Meters")!!, 0.0)
        assertEquals(25.4, ScaleBar.mmPerUnit("Inches")!!, 0.0)
        assertEquals(304.8, ScaleBar.mmPerUnit("Feet")!!, 0.0)
        assertNull(ScaleBar.mmPerUnit("Unspecified"))
        assertNull(ScaleBar.mmPerUnit("Unit code"))
        assertNull(ScaleBar.mmPerUnit(null))
    }

    @Test
    fun aDrawingInMillimetresGetsACellOfANiceMillimetreLength() {
        // 0.5 px per mm: a 64 px target is 128 mm, the nearest nice length is 100 mm = 10 cm = 50 px
        val c = ScaleBar.cell(0.5, 1.0)!!
        assertEquals(100.0, c.step, 0.0)
        assertEquals(50.0, c.stepPx, 1e-9)
        assertEquals(label(10.0, ScaleBar.Unit.CM), c.one)
        assertEquals(label(20.0, ScaleBar.Unit.CM), c.two)
    }

    @Test
    fun theUnitFollowsTheSize() {
        fun one(mm: Double) = ScaleBar.labelOf(mm, 1.0)
        assertEquals(label(5.0, ScaleBar.Unit.MM), one(5.0))
        assertEquals(label(0.5, ScaleBar.Unit.MM), one(0.5))
        assertEquals(label(1.0, ScaleBar.Unit.CM), one(10.0))
        assertEquals(label(50.0, ScaleBar.Unit.CM), one(500.0))
        assertEquals(label(1.0, ScaleBar.Unit.M), one(1000.0))
        assertEquals(label(2.0, ScaleBar.Unit.M), one(2000.0))
        assertEquals(label(1.0, ScaleBar.Unit.KM), one(1_000_000.0))
    }

    @Test
    fun aDrawingInMetresIsSaidInMetres() {
        // 32 px per metre: the 64 px target is exactly 2 m
        val c = ScaleBar.cell(32.0, 1000.0)!!
        assertEquals(2.0, c.step, 1e-12)
        assertEquals(64.0, c.stepPx, 1e-9)
        assertEquals(label(2.0, ScaleBar.Unit.M), c.one)
        assertEquals(label(4.0, ScaleBar.Unit.M), c.two)
    }

    @Test
    fun aDrawingWithoutUnitsCountsItsOwnUnits() {
        val c = ScaleBar.cell(0.25, null)!!
        assertEquals(200.0, c.step, 0.0)
        assertEquals(label(200.0, ScaleBar.Unit.UNITS), c.one)
        assertEquals(label(400.0, ScaleBar.Unit.UNITS), c.two)
    }

    @Test
    fun theCellStaysNearTheTargetWhateverTheZoom() {
        var px = 1e-6
        while (px < 1e6) {
            for (mm in listOf(1.0, 1000.0, 25.4, null)) {
                val c = ScaleBar.cell(px, mm)
                assertNotNull("px=$px", c)
                val r = c!!.stepPx / ScaleBar.DEFAULT_TARGET_PX
                assertTrue("px=$px mm=$mm ratio=$r", r > 0.6 && r < ScaleBar.MAX_RATIO)
            }
            px *= 1.37
        }
    }

    @Test
    fun unusableScalesGiveNoCell() {
        assertNull(ScaleBar.cell(0.0, 1.0))
        assertNull(ScaleBar.cell(-1.0, 1.0))
        assertNull(ScaleBar.cell(Double.NaN, 1.0))
        assertNull(ScaleBar.cell(Double.POSITIVE_INFINITY, 1.0))
        assertNull(ScaleBar.cell(1.0, 1.0, 0.0))
    }

    @Test
    fun numbersAreWrittenWithoutTrailingZerosOrALocale() {
        assertEquals("2", ScaleBar.format(2.0))
        assertEquals("0.5", ScaleBar.format(0.5))
        assertEquals("12.5", ScaleBar.format(12.5))
        assertEquals("0.005", ScaleBar.format(0.005))
        assertEquals("1000", ScaleBar.format(1000.0))
        assertEquals("0", ScaleBar.format(0.0))
    }
}
