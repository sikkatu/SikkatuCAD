// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class OverlayTest {

    private fun camera(): OrbitCamera {
        val cam = OrbitCamera()
        cam.fitBox(floatArrayOf(-3f, -3f, 0f), floatArrayOf(3f, 3f, 3f))
        cam.setAngles(35.0, 30.0)
        return cam
    }

    @Test
    fun aDotAndALineAreProjectedLikeThePointsOfTheModel() {
        val cam = camera()
        val a = doubleArrayOf(0.0, 0.0, 0.0)
        val b = doubleArrayOf(1.0, 1.0, 1.0)
        val out = OverlayProjector.project(
            listOf(OverlayItem.Dot(a, OverlayStyle.MEASURE), OverlayItem.Poly(listOf(a, b), OverlayStyle.MEASURE)),
            cam, 1000, 700,
        )
        assertEquals(2, out.shapes.size)
        val pa = cam.project(0.0, 0.0, 0.0, 1000, 700)!!
        val pb = cam.project(1.0, 1.0, 1.0, 1000, 700)!!
        assertTrue(out.shapes[0].dot)
        assertEquals(pa[0].toFloat(), out.shapes[0].xy[0], 1e-3f)
        assertEquals(pb[1].toFloat(), out.shapes[1].xy[3], 1e-3f)
        assertFalse(out.shapes[1].closed)
    }

    @Test
    fun aTagStaysWhereTheFingerIs() {
        val out = OverlayProjector.project(listOf(OverlayItem.Tag("3.20 m", 120f, 340f)), camera(), 1000, 700)
        assertEquals(1, out.tags.size)
        assertEquals("3.20 m", out.tags[0].text)
        assertEquals(120f, out.tags[0].x, 0f)
        assertTrue(out.shapes.isEmpty())
    }

    @Test
    fun aPointBehindTheCameraCutsALineAndLeavesWhatIsInFront() {
        val cam = camera()
        val e = cam.eye()
        // from a point in front of the camera to one far behind it
        val front = doubleArrayOf(0.0, 0.0, 0.0)
        val behind = doubleArrayOf(e[0] * 3.0, e[1] * 3.0, e[2] * 3.0)
        assertTrue(cam.project(behind[0], behind[1], behind[2], 1000, 700) == null)
        val out = OverlayProjector.project(listOf(OverlayItem.Poly(listOf(front, behind), OverlayStyle.GUIDE)), cam, 1000, 700)
        assertTrue("a single visible point is not a line", out.shapes.isEmpty())
        val three = OverlayProjector.project(
            listOf(OverlayItem.Poly(listOf(front, doubleArrayOf(1.0, 0.0, 0.0), behind), OverlayStyle.GUIDE, closed = true)), cam, 1000, 700,
        )
        assertEquals(1, three.shapes.size)
        assertFalse("an outline with a hidden corner is not closed", three.shapes[0].closed)
    }

    @Test
    fun anOutlineThatIsWhollyInViewStaysClosed() {
        val pts = listOf(doubleArrayOf(0.0, 0.0, 0.0), doubleArrayOf(2.0, 0.0, 0.0), doubleArrayOf(2.0, 2.0, 0.0))
        val out = OverlayProjector.project(listOf(OverlayItem.Poly(pts, OverlayStyle.MEASURE, closed = true, fill = true)), camera(), 1000, 700)
        assertEquals(1, out.shapes.size)
        assertTrue(out.shapes[0].closed && out.shapes[0].fill)
    }

    @Test
    fun theGhostOfABoxIsTwelveEdgesMovedByTheShift() {
        val lo = floatArrayOf(0f, 0f, 0f)
        val hi = floatArrayOf(2f, 1f, 3f)
        val edges = OverlayProjector.boxEdges(lo, hi, 5.0, -1.0, 0.5, OverlayStyle.GHOST)
        // the bottom and the top outlines (4 edges each) and four posts: 2 + 4 items, 12 edges
        assertEquals(6, edges.size)
        val bottom = edges[0] as OverlayItem.Poly
        assertTrue(bottom.closed)
        assertEquals(5.0, bottom.points[0][0], 0.0)
        assertEquals(-1.0, bottom.points[0][1], 0.0)
        assertEquals(0.5, bottom.points[0][2], 0.0)
        val top = edges[1] as OverlayItem.Poly
        assertEquals(3.5, top.points[0][2], 0.0)
        assertEquals(7.0, top.points[1][0], 0.0)
    }

    @Test
    fun aLabelIsWrittenBesideItsPointOfTheModelAndGoesWhenThePointIsBehind() {
        val cam = camera()
        val top = doubleArrayOf(0.5, -0.5, 2.5)
        val out = OverlayProjector.project(listOf(OverlayItem.Label(top, "Z", OverlayStyle.AIM)), cam, 1000, 700)
        assertEquals(1, out.tags.size)
        val t = out.tags[0]
        val p = cam.project(top[0], top[1], top[2], 1000, 700)!!
        assertTrue(t.plain)
        assertEquals("Z", t.text)
        assertEquals(OverlayStyle.AIM, t.style)
        assertEquals(p[0].toFloat(), t.x, 1e-3f)
        assertEquals(p[1].toFloat(), t.y, 1e-3f)
        // a window at the finger is no plain label
        assertFalse(OverlayProjector.project(listOf(OverlayItem.Tag("1", 1f, 2f)), cam, 1000, 700).tags[0].plain)
        // the pin of a note stands with its tip there
        val pin = OverlayProjector.project(listOf(OverlayItem.Pin(top, 12, "g")), cam, 1000, 700).tags.single()
        assertEquals("12" to OverlayStyle.PIN, pin.text to pin.style)
        assertEquals(out.tags[0].x, pin.x, 0f)
        val e = cam.eye()
        val behind = OverlayProjector.project(listOf(OverlayItem.Label(doubleArrayOf(e[0] * 3.0, e[1] * 3.0, e[2] * 3.0), "Z", OverlayStyle.GUIDE)), cam, 1000, 700)
        assertTrue(behind.isEmpty)
    }

    @Test
    fun nothingToDrawIsTheEmptyOverlay() {
        assertTrue(OverlayProjector.project(emptyList(), camera(), 1000, 700).isEmpty)
    }
}
