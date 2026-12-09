// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class ColorAndLinePatternTest {
    @Test
    fun theTableIsTheStandardColourIndex() {
        assertEquals(256, AciPalette.RGB.size)
        assertEquals(0xFF0000, AciPalette.rgb(1))
        assertEquals(0xFFFF00, AciPalette.rgb(2))
        assertEquals(0x0000FF, AciPalette.rgb(5))
        assertEquals(0xFFFFFF, AciPalette.rgb(7))
        assertEquals(0x808080, AciPalette.rgb(8))
        assertEquals(0x333333, AciPalette.rgb(250))
        assertEquals(0xFFFFFF, AciPalette.rgb(255))
        assertEquals(0xFFFFFF, AciPalette.rgb(256))
        assertEquals("#00C832", AciPalette.hex(0x00C832))
    }

    @Test
    fun theGridCoversIndexesTenToTwoFortyNineOnce() {
        val seen = HashSet<Int>()
        for (h in 0 until AciPalette.HUES) for (t in 0 until AciPalette.TONES) seen += AciPalette.gridIndex(h, t)
        assertEquals(240, seen.size)
        assertEquals(10, seen.min())
        assertEquals(249, seen.max())
    }

    @Test
    fun whiteAndMissingColoursKeepTheUsualLineColour() {
        assertNull(EntityColors.display(null))
        assertNull(EntityColors.display(0xFFFFFF))
    }

    @Test
    fun aColourThatShowsOnTheBackgroundIsKept() {
        val red = EntityColors.display(0xFF0000)
        assertNotNull(red)
        assertEquals(0xFF0000, red!! and 0xFFFFFF)
        assertEquals(0x00C832, EntityColors.display(0x00C832)!! and 0xFFFFFF)
    }

    @Test
    fun aDarkColourIsLightenedUntilItCanBeSeen() {
        for (dark in intArrayOf(0x000000, 0x0000FF, 0x333333)) {
            val shown = EntityColors.display(dark)!! and 0xFFFFFF
            assertTrue("$dark -> $shown", EntityColors.contrast(shown, EntityColors.BACKGROUND) >= EntityColors.MIN_CONTRAST)
        }
        // blue stays blue-ish: the blue channel is the largest
        val blue = EntityColors.display(0x0000FF)!! and 0xFFFFFF
        assertTrue((blue and 0xFF) >= ((blue shr 16) and 0xFF))
    }

    @Test
    fun aSolidLineHasNoIntervals() {
        assertNull(LinePattern.intervals(null, 1.0))
        assertNull(LinePattern.intervals(emptyList(), 1.0))
        assertNull(LinePattern.intervals(listOf(5.0), 1.0))
        assertNull(LinePattern.intervals(listOf(0.0, 0.0), 1.0))
        assertNull(LinePattern.intervals(listOf(12.7, -6.35), 0.0))
    }

    @Test
    fun aPatternBiggerThanTheMinimumKeepsItsTrueSize() {
        // 10 on, 5 off, at 4 px per unit: 40 and 20 px
        assertArrayEquals(floatArrayOf(40f, 20f), LinePattern.intervals(listOf(10.0, -5.0), 4.0)!!, 1e-4f)
    }

    @Test
    fun aTinyPatternIsEnlargedSoThatItShowsAsDashes() {
        // 0.0127 + 0.00635 units at 1 px per unit is far below a pixel: the period becomes the minimum
        val v = LinePattern.intervals(listOf(0.0127, -0.00635), 1.0)!!
        assertEquals(2, v.size)
        assertEquals(LinePattern.MIN_PERIOD_PX, (v[0] + v[1]).toDouble(), 1e-3)
        assertEquals(2.0, (v[0] / v[1]).toDouble(), 1e-3)
    }

    @Test
    fun aDotIsAShortDashAndTheListIsInPairs() {
        // dash dot: 12.7 -6.35 0 -6.35 -> on, off, on(dot), off
        val v = LinePattern.intervals(listOf(12.7, -6.35, 0.0, -6.35), 10.0, dotPx = 2.0)!!
        assertEquals(4, v.size)
        assertEquals(2f, v[2], 0f)
        assertEquals(0, v.size % 2)
    }

    @Test
    fun aPatternThatStartsWithAGapStartsWithAnEmptyDash() {
        val v = LinePattern.intervals(listOf(-3.0, 3.0), 10.0)!!
        assertEquals(4, v.size)
        assertTrue(v[0] < 0.1f)
    }

    @Test
    fun theInternerKeepsOneCopyOfAPattern() {
        val i = LinePattern.Interner()
        val a = i.of(listOf(1.0, -1.0))
        val b = i.of(listOf(1.0, -1.0))
        assertSame(a, b)
    }
}
