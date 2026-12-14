// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MeasureStepsTest {

    private fun p(x: Double, y: Double, z: Double = 0.0) = doubleArrayOf(x, y, z)

    @Test
    fun aDistanceIsCompleteWithTwoPointsAndTheThirdStartsANewOne() {
        val m = MeasureSteps()
        m.start(MeasureMode.DISTANCE)
        assertNull(m.result())
        m.add(p(0.0, 0.0))
        assertNull(m.result())
        m.add(p(3.0, 4.0, 12.0))
        val plan = m.result()!!
        assertEquals("distance", plan.kind)
        assertEquals(2, plan.points.size)
        m.add(p(9.0, 9.0))
        assertNull(m.result())
        assertEquals(1, m.points.size)
        assertEquals(9.0, m.points[0][0], 0.0)
    }

    @Test
    fun anAngleNeedsThreePointsTheVertexSecond() {
        val m = MeasureSteps()
        m.start(MeasureMode.ANGLE)
        m.add(p(1.0, 0.0))
        m.add(p(0.0, 0.0))
        assertNull(m.result())
        m.add(p(0.0, 1.0, 1.0))
        assertEquals("angle", m.result()!!.kind)
        assertEquals(0.0, m.result()!!.points[1][0], 0.0)
        m.add(p(5.0, 5.0))
        assertEquals(1, m.points.size)
    }

    @Test
    fun anAreaClosesItselfFromTheThirdPointOrOnTheButton() {
        val m = MeasureSteps()
        m.start(MeasureMode.AREA)
        m.add(p(0.0, 0.0))
        m.add(p(1.0, 0.0))
        assertNull(m.result())
        m.add(p(1.0, 1.0))
        assertEquals("area", m.result()!!.kind)

        m.autoClose = false
        assertNull(m.result())
        assertTrue(m.finishArea())
        assertEquals(3, m.result()!!.points.size)
        // the next point after a finished area starts another one
        m.add(p(7.0, 7.0))
        assertEquals(1, m.points.size)
        assertNull(m.result())
    }

    @Test
    fun finishingNeedsThreePointsAndAnAreaTool() {
        val m = MeasureSteps()
        m.start(MeasureMode.AREA)
        m.add(p(0.0, 0.0))
        m.add(p(1.0, 0.0))
        assertFalse(m.finishArea())
        m.start(MeasureMode.DISTANCE)
        m.add(p(0.0, 0.0)); m.add(p(1.0, 0.0)); m.add(p(2.0, 0.0))
        assertFalse(m.finishArea())
    }

    @Test
    fun undoTakesTheLastPointBackAndReopensAFinishedArea() {
        val m = MeasureSteps()
        m.autoClose = false
        m.start(MeasureMode.AREA)
        m.add(p(0.0, 0.0)); m.add(p(1.0, 0.0)); m.add(p(1.0, 1.0))
        assertTrue(m.finishArea())
        assertNotNull(m.result())
        assertTrue(m.undo())
        assertEquals(2, m.points.size)
        assertNull(m.result())
        m.clear()
        assertFalse(m.undo())
    }

    @Test
    fun theLiveNumbersAskForTheMeasurementThatTheAimWouldGive() {
        val m = MeasureSteps()
        m.start(MeasureMode.ANGLE)
        assertNull(m.live(p(1.0, 1.0)))
        m.add(p(0.0, 0.0))
        assertEquals("distance", m.live(p(1.0, 1.0))!!.kind)
        m.add(p(1.0, 0.0))
        val angle = m.live(p(1.0, 1.0))!!
        assertEquals("angle", angle.kind)
        assertEquals(3, angle.points.size)
        m.add(p(1.0, 1.0))
        assertNull(m.live(p(2.0, 2.0))) // complete: the window shows where the point is

        m.start(MeasureMode.AREA)
        m.add(p(0.0, 0.0))
        assertEquals("distance", m.live(p(1.0, 0.0))!!.kind)
        m.add(p(1.0, 0.0))
        val area = m.live(p(1.0, 1.0))!!
        assertEquals("area", area.kind)
        assertEquals(3, area.points.size)
        assertEquals(2, m.points.size) // the aim is not a point yet

        m.start(MeasureMode.DISTANCE)
        m.add(p(0.0, 0.0))
        assertEquals("distance", m.live(p(0.0, 0.0, 5.0))!!.kind)
        m.add(p(1.0, 0.0))
        assertNull(m.live(p(2.0, 0.0)))
    }

    @Test
    fun theOverlayHasThePointsTheLinesTheDashedLegTheAimAndTheTag() {
        val m = MeasureSteps()
        m.start(MeasureMode.DISTANCE)
        assertTrue(m.overlay(null, null).isEmpty())
        m.add(p(0.0, 0.0))
        val aimOnly = m.overlay(p(1.0, 0.0), null)
        // one point, the dashed leg to the aim, the aim
        assertEquals(1, aimOnly.count { it is OverlayItem.Dot && it.style == OverlayStyle.MEASURE })
        assertEquals(1, aimOnly.count { it is OverlayItem.Poly && it.style == OverlayStyle.AIM })
        assertEquals(1, aimOnly.count { it is OverlayItem.Dot && it.style == OverlayStyle.AIM })
        m.add(p(1.0, 0.0))
        val done = m.overlay(p(5.0, 5.0), OverlayItem.Tag("x", 1f, 2f))
        assertEquals(1, done.count { it is OverlayItem.Poly && it.style == OverlayStyle.MEASURE })
        assertEquals(0, done.count { it is OverlayItem.Poly && it.style == OverlayStyle.AIM }) // a complete distance has no open leg
        assertEquals(1, done.count { it is OverlayItem.Tag })
    }

    @Test
    fun anAreaIsOutlinedAndTintedOnceClosedAndItsOpenLegsReturnToTheFirstPoint() {
        val m = MeasureSteps()
        m.start(MeasureMode.AREA)
        m.add(p(0.0, 0.0)); m.add(p(2.0, 0.0))
        val open = m.overlay(p(2.0, 2.0), null)
        val outline = open.filterIsInstance<OverlayItem.Poly>().first { it.style == OverlayStyle.MEASURE }
        assertFalse(outline.closed)
        assertEquals(2, open.count { it is OverlayItem.Poly && it.style == OverlayStyle.AIM }) // last->aim and aim->first
        m.add(p(2.0, 2.0))
        val closed = m.overlay(null, null).filterIsInstance<OverlayItem.Poly>().single()
        assertTrue(closed.closed && closed.fill)
    }
}
