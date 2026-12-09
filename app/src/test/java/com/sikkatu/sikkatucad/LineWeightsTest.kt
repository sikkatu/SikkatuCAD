// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LineWeightsTest {
    @Test
    fun theDefaultWeightIsTheStrokeTheCanvasAlwaysHad() {
        assertEquals(LineWeights.BASE_PX, LineWeights.strokePx(LineWeights.DEFAULT), 0f)
        assertEquals(LineWeights.BASE_PX, LineWeights.strokePx(-1), 0f)
        assertEquals(LineWeights.BASE_PX, LineWeights.strokePx(-3), 0f)
    }

    @Test
    fun aHeavierWeightIsThickerAndALighterOneNeverVanishes() {
        assertEquals(4f, LineWeights.strokePx(50), 0.001f)
        assertEquals(8f, LineWeights.strokePx(100), 0.001f)
        assertEquals(1f, LineWeights.strokePx(0), 0f)
        assertEquals(1f, LineWeights.strokePx(5), 0f)
        assertEquals(LineWeights.MAX_PX, LineWeights.strokePx(211), 0f)
        assertTrue(LineWeights.strokePx(30) > LineWeights.strokePx(25))
    }

    @Test
    fun aPolylineIsAsWideAsItsGeometricWidthWhenThatIsMoreOnTheScreen() {
        // 0.5 units wide at 10 px per unit = 5 px, more than the plain 2 px
        assertEquals(5f, LineWeights.polylinePx(25, 0.5, 10.0), 0.001f)
        // zoomed out it is thinner than the weight: the weight stays
        assertEquals(2f, LineWeights.polylinePx(25, 0.01, 10.0), 0f)
        assertEquals(2f, LineWeights.polylinePx(25, 0.0, 10.0), 0f)
        // nonsense does not break the stroke
        assertEquals(2f, LineWeights.polylinePx(25, Double.NaN, 10.0), 0f)
        assertEquals(2f, LineWeights.polylinePx(25, 1.0, Double.POSITIVE_INFINITY), 0f)
        assertEquals(LineWeights.MAX_PX * 3, LineWeights.polylinePx(25, 1e9, 10.0), 0f)
    }

    @Test
    fun onlyAPlainLineUsesTheSharedPaint() {
        assertTrue(LineWeights.isPlain(25, 0.0))
        assertTrue(LineWeights.isPlain(-1, 0.0))
        assertFalse(LineWeights.isPlain(50, 0.0))
        assertFalse(LineWeights.isPlain(25, 0.3))
    }
}
