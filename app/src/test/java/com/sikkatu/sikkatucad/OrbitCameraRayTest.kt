// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class OrbitCameraRayTest {

    private fun camera(): OrbitCamera {
        val cam = OrbitCamera()
        cam.fitBox(floatArrayOf(-6f, -4f, 0f), floatArrayOf(6f, 4f, 5f))
        return cam
    }

    @Test
    fun aPointOnThePlaneIsFoundAgainFromItsPixel() {
        val cam = camera()
        for ((az, el) in listOf(30.0 to 25.0, 200.0 to 60.0, 90.0 to 10.0)) {
            cam.setAngles(az, el)
            for (p in listOf(doubleArrayOf(0.0, 0.0, 2.5), doubleArrayOf(3.0, -2.0, 2.5), doubleArrayOf(-4.5, 1.5, 2.5))) {
                val px = cam.project(p[0], p[1], p[2], 1200, 800)
                assertNotNull(px)
                val hit = cam.hitHorizontalPlane(px!![0].toFloat(), px[1].toFloat(), 1200, 800, p[2])
                assertNotNull("az=$az el=$el p=${p.toList()}", hit)
                assertEquals(p[0], hit!![0], 1e-2)
                assertEquals(p[1], hit[1], 1e-2)
            }
        }
    }

    @Test
    fun theDifferenceOfTwoHitsIsTheShiftOnThePlane() {
        val cam = camera()
        cam.setAngles(45.0, 40.0)
        val a = doubleArrayOf(1.0, 1.0, 2.0)
        val b = doubleArrayOf(2.5, -0.5, 2.0)
        val pa = cam.project(a[0], a[1], a[2], 1000, 700)!!
        val pb = cam.project(b[0], b[1], b[2], 1000, 700)!!
        val ha = cam.hitHorizontalPlane(pa[0].toFloat(), pa[1].toFloat(), 1000, 700, 2.0)!!
        val hb = cam.hitHorizontalPlane(pb[0].toFloat(), pb[1].toFloat(), 1000, 700, 2.0)!!
        assertEquals(1.5, hb[0] - ha[0], 1e-2)
        assertEquals(-1.5, hb[1] - ha[1], 1e-2)
    }

    @Test
    fun aPlaneBehindTheCameraOrLevelWithTheRayIsNotHit() {
        val cam = camera()
        cam.setAngles(0.0, 30.0)
        // far above the eye: the downward ray never reaches it
        assertNull(cam.hitHorizontalPlane(600f, 400f, 1200, 800, 1.0e6))
        assertNull(cam.hitHorizontalPlane(600f, 400f, 0, 800, 0.0))
    }
}
