// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class OrbitCameraTest {

    // The FZK-Haus: bounding box and centre as `mesh_buffers` reports them, and the eyes that the Rust
    // operation `view` with camera {azimuth, elevation 30, fov 50} puts around it (cadtool, phase 4A).
    private val centre = doubleArrayOf(6.0, 5.0, 2.6588457584381104)
    private val bboxLo = doubleArrayOf(-3.0, -3.0, -1.0)
    private val bboxHi = doubleArrayOf(15.0, 13.0, 6.317691516876221)

    private fun fzk(): OrbitCamera {
        val lo = FloatArray(3) { (bboxLo[it] - centre[it]).toFloat() }
        val hi = FloatArray(3) { (bboxHi[it] - centre[it]).toFloat() }
        return OrbitCamera().also { it.fitBox(lo, hi) }
    }

    private fun worldEye(c: OrbitCamera) = c.eye().let { doubleArrayOf(it[0] + centre[0], it[1] + centre[1], it[2] + centre[2]) }

    @Test
    fun startViewIsTheRustOrbitCamera() {
        val c = fzk()
        assertArrayEquals(doubleArrayOf(25.69477869838829, 24.694778698388298, 18.73956522780036), worldEye(c), 2e-5)
        c.setAngles(0.0, 30.0)
        assertArrayEquals(doubleArrayOf(6.0, 32.852623143197455, 18.73956522780036), worldEye(c), 2e-5)
        c.setAngles(200.0, 30.0)
        assertArrayEquals(doubleArrayOf(-3.5261581594322298, -21.172904437193463, 18.73956522780036), worldEye(c), 2e-5)
    }

    /** Every corner of a flat floor is seen, it touches two opposite sides of the free room, and nothing lies under a panel. */
    @Test
    fun aBoxFillsTheFreeRoomOfTheView() {
        val lo = floatArrayOf(-6f, -5f, 1f)
        val hi = floatArrayOf(6f, 5f, 1.2f)
        for ((w, h, room) in listOf(
            Triple(3392, 2400, floatArrayOf(40f, 150f, 2650f, 2150f)), Triple(1080, 2200, floatArrayOf(20f, 130f, 1060f, 1500f)), Triple(800, 600, floatArrayOf(0f, 0f, 800f, 600f)),
        )) for (azimuth in listOf(45.0, 200.0, 0.0)) for (elevation in listOf(30.0, 89.0, -10.0)) {
            val c = OrbitCamera()
            c.fitBox(lo, hi)
            c.setAngles(azimuth, elevation)
            c.frame(lo, hi, w, h, room)
            val at = List(8) { i -> c.project(if (i and 1 == 0) -6.0 else 6.0, if (i and 2 == 0) -5.0 else 5.0, if (i and 4 == 0) 1.0 else 1.2, w, h)!! }
            val (x0, x1) = at.minOf { it[0] } to at.maxOf { it[0] }
            val (y0, y1) = at.minOf { it[1] } to at.maxOf { it[1] }
            val what = "$w x $h, $azimuth, $elevation: $x0..$x1, $y0..$y1"
            assertTrue(what, x0 >= room[0] - 0.1 && x1 <= room[2] + 0.1 && y0 >= room[1] - 0.1 && y1 <= room[3] + 0.1)
            val across = (x1 - x0) / (room[2] - room[0])
            val upright = (y1 - y0) / (room[3] - room[1])
            assertEquals(what, 1.0, maxOf(across, upright), 1e-3)
            assertTrue(what, c.sees(lo, hi, w, h, FloatArray(4) { room[it] + if (it < 2) -1f else 1f }, 0.9))
            c.zoomBy(0.2f)
            assertFalse("small", c.sees(lo, hi, w, h, room, 0.4))
            c.zoomBy(15f)
            assertFalse("outside", c.sees(lo, hi, w, h, room, 0.4))
        }
    }

    @Test
    fun targetProjectsToTheMiddleOfTheView() {
        val c = fzk()
        val p = c.project(c.targetX, c.targetY, c.targetZ, 800, 600)!!
        assertEquals(400.0, p[0], 1e-6)
        assertEquals(300.0, p[1], 1e-6)
        assertEquals(c.distance, p[2], 1e-9)
    }

    @Test
    fun eastIsRightAndUpIsUpWhenLookingNorth() {
        val c = OrbitCamera()
        c.fitBox(floatArrayOf(-10f, -10f, -10f), floatArrayOf(10f, 10f, 10f))
        c.setAngles(180.0, 0.0) // the eye is south of the target, looking north
        val o = c.project(0.0, 0.0, 0.0, 100, 100)!!
        val east = c.project(1.0, 0.0, 0.0, 100, 100)!!
        val up = c.project(0.0, 0.0, 1.0, 100, 100)!!
        assertTrue(east[0] > o[0] && Math.abs(east[1] - o[1]) < 1e-6)
        assertTrue(up[1] < o[1] && Math.abs(up[0] - o[0]) < 1e-6)
        // and behind the camera there is nothing
        assertNull(c.project(0.0, -1000.0, 0.0, 100, 100))
    }

    @Test
    fun matricesAgreeWithThePixelMaths() {
        val c = fzk()
        c.setAngles(70.0, 25.0)
        val w = 1000
        val h = 700
        val v = c.viewMatrix()
        val p = c.projectionMatrix(w.toFloat() / h)
        for (pt in listOf(doubleArrayOf(0.0, 0.0, 0.0), doubleArrayOf(5.0, -3.0, 2.0), doubleArrayOf(-8.0, 7.0, -2.5))) {
            val expected = c.project(pt[0], pt[1], pt[2], w, h)!!
            val clip = mulMV(p, mulMV(v, floatArrayOf(pt[0].toFloat(), pt[1].toFloat(), pt[2].toFloat(), 1f)))
            val nx = clip[0] / clip[3]
            val ny = clip[1] / clip[3]
            assertEquals(expected[0], (nx * 0.5 + 0.5) * w, 0.02)
            assertEquals(expected[1], (0.5 - ny * 0.5) * h, 0.02)
            assertTrue("inside the depth range", clip[2] / clip[3] in -1f..1f)
        }
    }

    private fun mulMV(m: FloatArray, v: FloatArray) =
        FloatArray(4) { r -> m[r] * v[0] + m[4 + r] * v[1] + m[8 + r] * v[2] + m[12 + r] * v[3] }

    @Test
    fun draggingRightTurnsTheModelRight() {
        val c = fzk()
        c.setAngles(180.0, 20.0)
        val pt = doubleArrayOf(0.0, -3.0, 0.0) // on the side of the model that faces the eye
        val before = c.project(pt[0], pt[1], pt[2], 800, 600)!!
        c.orbitByPixels(100f, 0f)
        val after = c.project(pt[0], pt[1], pt[2], 800, 600)!!
        assertTrue("the near side follows the finger to the right", after[0] > before[0])
        assertEquals(180.0 + 100 * OrbitCamera.DEG_PER_PIXEL, c.azimuthDeg, 1e-9)
    }

    @Test
    fun draggingDownLooksFromHigherUpAndTheElevationIsLimited() {
        val c = fzk()
        c.setAngles(0.0, 20.0)
        c.orbitByPixels(0f, 40f)
        assertEquals(20.0 + 40 * OrbitCamera.DEG_PER_PIXEL, c.elevationDeg, 1e-9)
        c.orbitByPixels(0f, 100000f)
        assertEquals(OrbitCamera.MAX_ELEVATION, c.elevationDeg, 0.0)
        c.orbitByPixels(0f, -1000000f)
        assertEquals(-OrbitCamera.MAX_ELEVATION, c.elevationDeg, 0.0)
        c.setAngles(-90.0, 0.0)
        assertEquals(270.0, c.azimuthDeg, 1e-9)
    }

    @Test
    fun panKeepsThePointUnderTheFinger() {
        val c = fzk()
        c.setAngles(30.0, 35.0)
        val w = 900
        val h = 600
        val pt = doubleArrayOf(c.targetX, c.targetY, c.targetZ) // a point at the depth of the target
        val before = c.project(pt[0], pt[1], pt[2], w, h)!!
        c.panByPixels(60f, -25f, h)
        val after = c.project(pt[0], pt[1], pt[2], w, h)!!
        // a point in the target plane moves exactly as far as the fingers
        assertEquals(60.0, after[0] - before[0], 1e-6)
        assertEquals(-25.0, after[1] - before[1], 1e-6)
    }

    @Test
    fun panStaysNearTheModel() {
        val c = fzk()
        repeat(200) { c.panByPixels(500f, 500f, 600) }
        val d = Math.sqrt(c.targetX * c.targetX + c.targetY * c.targetY + c.targetZ * c.targetZ)
        assertTrue(d < 3.0 * c.sceneRadius)
    }

    @Test
    fun zoomIsClampedAndFitRestoresTheStartView() {
        val c = fzk()
        val d0 = c.distance
        c.zoomBy(2f)
        assertEquals(d0 / 2, c.distance, 1e-9)
        c.zoomBy(1e9f)
        assertEquals(c.sceneRadius * OrbitCamera.MIN_DISTANCE_RATIO, c.distance, 1e-9)
        c.zoomBy(1e-9f)
        assertEquals(c.sceneRadius * OrbitCamera.MAX_DISTANCE_RATIO, c.distance, 1e-9)
        c.zoomBy(Float.NaN)
        c.zoomBy(0f)
        c.orbitByPixels(300f, 100f)
        c.panByPixels(40f, 40f, 600)
        c.fit()
        assertEquals(d0, c.distance, 1e-9)
        assertEquals(OrbitCamera.DEFAULT_AZIMUTH, c.azimuthDeg, 0.0)
        assertEquals(OrbitCamera.DEFAULT_ELEVATION, c.elevationDeg, 0.0)
        assertEquals(0.0, c.targetX, 1e-9)
    }

    @Test
    fun nearAndFarEncloseTheModelAtEveryDistance() {
        val c = fzk()
        for (z in listOf(1e-3f, 0.5f, 1f, 2f, 40f)) {
            c.fit()
            c.zoomBy(z)
            assertTrue(c.near() > 0.0)
            assertTrue(c.far() > c.near())
            assertTrue("the far plane reaches the other side of the model", c.far() >= c.distance + c.sceneRadius)
            assertTrue("the near plane is not behind the model's front", c.near() <= Math.max(c.distance - c.sceneRadius, 0.002 * c.far()) + 1e-9)
        }
    }

    @Test
    fun degenerateBoxStillGivesAUsableCamera() {
        val c = OrbitCamera()
        c.fitBox(floatArrayOf(0f, 0f, 0f), floatArrayOf(0f, 0f, 0f))
        assertTrue(c.distance > 0.0 && c.near() > 0.0)
        assertNotNull(c.project(0.0, 0.0, 0.0, 100, 100))
    }

    @Test
    fun aPoseSurvivesAModelWithAnotherCentre() {
        val c = fzk()
        c.setAngles(120.0, 12.0)
        c.zoomBy(2f)
        c.panByPixels(30f, -20f, 800)
        val before = worldEye(c)
        val pose = c.pose(centre)

        // the model was edited: its centre moved by half a metre and the box grew a little
        val centre2 = doubleArrayOf(6.5, 5.0, 2.7)
        val lo = FloatArray(3) { (bboxLo[it] - centre2[it]).toFloat() }
        val hi = FloatArray(3) { (bboxHi[it] + 0.2 - centre2[it]).toFloat() }
        val c2 = OrbitCamera().also { it.fitBox(lo, hi); it.restore(pose, centre2) }
        val after = c2.eye().let { doubleArrayOf(it[0] + centre2[0], it[1] + centre2[1], it[2] + centre2[2]) }
        assertArrayEquals(before, after, 1e-6)
        assertEquals(120.0, c2.azimuthDeg, 1e-9)
        assertEquals(12.0, c2.elevationDeg, 1e-9)
    }

    @Test
    fun aPoseIsHeldInsideTheLimitsOfTheNewModel() {
        val far = CameraPose(1e6, -1e6, 5e5, 400.0, 120.0, 1e9)
        val c = fzk()
        c.restore(far, centre)
        assertTrue(c.distance <= c.sceneRadius * OrbitCamera.MAX_DISTANCE_RATIO + 1e-9)
        assertTrue(Math.abs(c.targetX) <= 1.5 * c.sceneRadius + 20.0)
        assertEquals(40.0, c.azimuthDeg, 1e-9) // 400 degrees wrap
        assertEquals(OrbitCamera.MAX_ELEVATION, c.elevationDeg, 1e-9)
    }
}
