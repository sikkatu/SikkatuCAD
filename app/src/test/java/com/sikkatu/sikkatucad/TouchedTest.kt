// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Test
import java.nio.ByteBuffer

class TouchedTest {

    /** 97 x 97 pixels of numbers round a finger in the middle, [things]: x, y and the number that stands there. */
    private fun touch(vararg things: Triple<Int, Int, Int>, reach: Int = 48): Touched {
        val b = ByteBuffer.allocateDirect(97 * 97 * 4)
        for ((x, y, id) in things) b.putInt((y * 97 + x) * 4, Integer.reverseBytes(id))
        return Touched.inPicture(b, 97, 97, 48, 48, reach)
    }

    @Test
    fun theNearestThingInReachIsTouched() {
        assertEquals(0, touch().id)
        val beside = touch(Triple(48, 88, 7), Triple(10, 48, 70000))
        assertEquals("38 pixels to the left and not 40 below", 70000, beside.id)
        assertEquals(38.0, beside.off, 1e-9)
        assertEquals("what lies under the finger goes first", 3, touch(Triple(48, 49, 3), Triple(50, 50, 4)).id)
        assertEquals("a corner of the picture is out of reach", 0, touch(Triple(0, 0, 9)).id)
        assertEquals(0, touch(Triple(48, 88, 7), reach = 30).id)
    }

    @Test
    fun aShadowIsTouchedOnlyWhereNothingInColoursIs() {
        fun of(seen: Double?, shadow: Double?) = Touched.of(seen?.let { Touched(1, it) } ?: touch(), shadow?.let { Touched(2, it) } ?: touch(), 6.0).id
        assertEquals("a finger goes through the shadow to the bar behind it", 1, of(5.0, 0.0))
        assertEquals("the bar is beside the finger, the pale wall under it", 2, of(20.0, 0.0))
        assertEquals("both beside it", 1, of(20.0, 10.0))
        assertEquals(2, of(null, 40.0))
        assertEquals(0, of(null, null))
    }
}
