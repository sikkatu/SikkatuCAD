// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.SkmbBuilder.Companion.CUBE_IDX
import com.sikkatu.sikkatucad.SkmbBuilder.Companion.CUBE_POS
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MeshRayTest {

    private fun ids(n: Int) = List(n + 1) { if (it == 0) "" else "guid-$it" }

    private fun model(vararg els: SkmbBuilder.El): MeshModel {
        val b = SkmbBuilder()
        els.forEach { b.add(it) }
        return MeshModel.parse(b.build(), ids(els.size))
    }

    private val down = doubleArrayOf(0.0, 0.0, -1.0)

    @Test
    fun aRayFromAboveHitsTheTopOfACube() {
        val m = model(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1))
        val hit = MeshRay.cast(m, doubleArrayOf(0.4, 0.6, 5.0), down)!!
        assertEquals(4.0, hit.t, 1e-9)
        assertArrayEquals(doubleArrayOf(0.4, 0.6, 1.0), hit.point, 1e-6)
        assertFalse(hit.translucent)
        assertNull(MeshRay.cast(m, doubleArrayOf(3.0, 3.0, 5.0), down))
    }

    @Test
    fun aRayAlongAnAxisHitsTheFaceItMeets() {
        val m = model(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1))
        val hit = MeshRay.cast(m, doubleArrayOf(-2.0, 0.5, 0.5), doubleArrayOf(1.0, 0.0, 0.0))!!
        assertEquals(2.0, hit.t, 1e-9)
        assertEquals(0.0, hit.point[0], 1e-6)
        assertNull(MeshRay.cast(m, doubleArrayOf(-2.0, 2.5, 0.5), doubleArrayOf(1.0, 0.0, 0.0)))
    }

    @Test
    fun theNearestOfTwoElementsWins() {
        val m = model(
            SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1),
            SkmbBuilder.El(2, CUBE_POS, CUBE_IDX, flags = 1, matrix = SkmbBuilder.translation(0f, 0f, 2f)),
        )
        val hit = MeshRay.cast(m, doubleArrayOf(0.5, 0.5, 9.0), down)!!
        assertEquals(3.0, hit.point[2], 1e-6)
    }

    @Test
    fun aFingerMeansWhatIsBehindAndCloseBesideToo() {
        val at = { id: Int, x: Float, z: Float -> SkmbBuilder.El(id, CUBE_POS, CUBE_IDX, flags = 1, matrix = SkmbBuilder.translation(x, 0f, z)) }
        val m = model(at(1, 0f, 0f), at(2, 0f, 2f), at(3, 1.1f, 2f), at(4, 5f, 0f), at(5, 0f, 4f))
        val rays = listOf(0.95, 1.2, 0.7).map { doubleArrayOf(it, 0.5, 9.0, 0.0, 0.0, -1.0) }
        // from the eye on, then what only the ray beside meets, each once; what is hidden is not there
        assertEquals(listOf(2, 1, 3), MeshRay.along(m, rays) { it != 5 })
        assertEquals(listOf(5, 2, 1, 3), MeshRay.along(m, rays))
        assertEquals(emptyList<Int>(), MeshRay.along(m, listOf(doubleArrayOf(3.0, 0.5, 9.0, 0.0, 0.0, -1.0))))
    }

    @Test
    fun whatTheSectionCutsAwayCannotBeHit() {
        val m = model(
            SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1),
            SkmbBuilder.El(2, CUBE_POS, CUBE_IDX, flags = 1, matrix = SkmbBuilder.translation(0f, 0f, 2f)),
        )
        // the upper cube lies wholly above the cut
        assertEquals(1.0, MeshRay.cast(m, doubleArrayOf(0.5, 0.5, 9.0), down, listOf(CutPlane.level(1.5)))!!.point[2], 1e-6)
        // the cut goes through the upper cube: its top is gone, so the first thing that the ray meets is lower
        val inside = MeshRay.cast(m, doubleArrayOf(0.5, 0.5, 9.0), down, listOf(CutPlane.level(2.5)))!!
        assertTrue(inside.point[2] <= 2.5)
        // an upright cut takes the ray's side away: it goes on to what is left
        val left = CutPlane(doubleArrayOf(-1.0, 0.0, 0.0), -0.6)
        assertEquals(1.0, MeshRay.cast(m, doubleArrayOf(-2.0, 0.5, 0.5), doubleArrayOf(1.0, 0.0, 0.0), listOf(left))!!.point[0], 1e-6)
        assertNull(MeshRay.cast(m, doubleArrayOf(0.5, 0.5, 9.0), down, listOf(left)))
    }

    @Test
    fun whatIsHiddenCannotBeHitAndASurfaceLooksToTheEye() {
        val m = model(
            SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1),
            SkmbBuilder.El(2, CUBE_POS, CUBE_IDX, flags = 1, matrix = SkmbBuilder.translation(0f, 0f, 2f)),
        )
        val hit = MeshRay.cast(m, doubleArrayOf(0.5, 0.5, 9.0), down) { it != 2 }!!
        assertEquals(1.0, hit.point[2], 1e-6)
        assertArrayEquals(doubleArrayOf(0.0, 0.0, 1.0), MeshRay.normal(m, hit, down), 1e-6)
        val up = doubleArrayOf(0.0, 0.0, 1.0)
        assertArrayEquals(doubleArrayOf(0.0, 0.0, -1.0), MeshRay.normal(m, MeshRay.cast(m, doubleArrayOf(0.5, 0.5, -3.0), up)!!, up), 1e-6)
    }

    @Test
    fun glassCountsOnlyWhenNothingSolidIsOnTheRay() {
        val glass = floatArrayOf(0.5f, 0.5f, 0.5f, 0.3f)
        val front = SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1, rgba = glass, matrix = SkmbBuilder.translation(0f, 0f, 3f))
        val wall = SkmbBuilder.El(2, CUBE_POS, CUBE_IDX, flags = 1)
        val both = model(front, wall)
        val hit = MeshRay.cast(both, doubleArrayOf(0.5, 0.5, 9.0), down)!!
        assertFalse("the wall behind the glass", hit.translucent)
        assertEquals(1.0, hit.point[2], 1e-6)
        val only = model(front)
        val g = MeshRay.cast(only, doubleArrayOf(0.5, 0.5, 9.0), down)!!
        assertTrue(g.translucent)
        assertEquals(4.0, g.point[2], 1e-6)
    }

    @Test
    fun aHitNearACornerSnapsToIt() {
        val m = model(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1))
        val hit = MeshRay.cast(m, doubleArrayOf(0.97, 0.98, 5.0), down)!!
        val snapped = MeshRay.snap(m, hit, 0.1)
        assertArrayEquals(doubleArrayOf(1.0, 1.0, 1.0), snapped, 1e-6)
        assertTrue(MeshRay.isCorner(hit, snapped))
        val free = MeshRay.snap(m, hit, 0.01)
        assertTrue("too far from any corner: the hit itself", free === hit.point)
        assertFalse(MeshRay.isCorner(hit, free))
    }

    @Test
    fun theRayOfACameraPixelFindsWhatTheCameraSees() {
        val m = model(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1))
        val cam = OrbitCamera()
        cam.fitBox(floatArrayOf(0f, 0f, 0f), floatArrayOf(1f, 1f, 1f))
        cam.setAngles(30.0, 35.0)
        val px = cam.project(0.5, 0.5, 1.0, 1000, 700)!! // the middle of the top face
        val r = cam.ray(px[0].toFloat(), px[1].toFloat(), 1000, 700)!!
        val hit = MeshRay.cast(m, doubleArrayOf(r[0], r[1], r[2]), doubleArrayOf(r[3], r[4], r[5]))
        assertNotNull(hit)
        assertEquals(1.0, hit!!.point[2], 1e-3)
        assertEquals(0.5, hit.point[0], 1e-2)
        assertEquals(0.5, hit.point[1], 1e-2)
    }
}
