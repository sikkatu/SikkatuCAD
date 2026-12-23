// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.SkmbBuilder.Companion.CUBE_IDX
import com.sikkatu.sikkatucad.SkmbBuilder.Companion.CUBE_POS
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.sqrt
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CutPlaneTest {

    private val lo = floatArrayOf(0f, 0f, 0f)
    private val hi = floatArrayOf(4f, 2f, 3f)

    @Test
    fun aPlaneKeepsOneSideAndTurnedOverTheOther() {
        val p = CutPlane(doubleArrayOf(0.6, 0.8, 0.0), 1.0)
        assertTrue(p.depth(0.0, 0.0, 9.0) > 0 && p.depth(2.0, 2.0, 0.0) < 0)
        assertEquals(-p.depth(2.0, 2.0, 0.0), p.turnedOver().depth(2.0, 2.0, 0.0), 1e-12)
        assertFalse(p.removes(lo, hi))
        assertTrue(CutPlane(doubleArrayOf(1.0, 0.0, 0.0), -0.1).removes(lo, hi))
        assertTrue(CutPlane(doubleArrayOf(-1.0, 0.0, 0.0), -4.1).removes(lo, hi))
        assertFalse(CutPlane(doubleArrayOf(-1.0, 0.0, 0.0), -3.9).removes(lo, hi))
    }

    @Test
    fun aPlaneIsTheSameInTheWorldAndInTheMesh() {
        val centre = doubleArrayOf(100.0, -50.0, 7.0)
        val p = CutPlane(doubleArrayOf(0.6, 0.0, 0.8), 2.0)
        val world = p.moved(centre, 1)
        assertEquals(p.depth(1.0, 2.0, 3.0), world.depth(101.0, -48.0, 10.0), 1e-9)
        assertEquals(p.at, world.moved(centre, -1).at, 1e-9)
        val back = CutPlane.decode(world.encode())!!
        assertArrayEquals(world.normal, back.normal, 0.0)
        assertEquals(world.at, back.at, 0.0)
        for (wrong in listOf("", "1 0 0", "1 1 0 5", "a b c d", "NaN 0 0 1")) assertNull(wrong, CutPlane.decode(wrong))
    }

    /** The outline of the cut that is shown while it is moved: its corners lie on the plane and on the box, in their order. */
    @Test
    fun theOutlineIsTheFigureOfTheCutThroughTheBox() {
        val level = CutPlane.level(1.0).outline(lo, hi)
        assertEquals(4, level.size)
        assertEquals(8.0, area(level), 1e-6)
        val third = 1 / sqrt(3.0)
        val slanted = CutPlane(doubleArrayOf(third, third, third), 4.5 * third).outline(lo, hi)
        assertTrue(slanted.size in 5..6)
        assertTrue(slanted.all { p -> (0..2).all { p[it] in lo[it] - 1e-6..hi[it] + 1e-6 } && kotlin.math.abs(p.sum() - 4.5) < 1e-6 })
        assertEquals(emptyList<DoubleArray>(), CutPlane.level(3.5).outline(lo, hi))
    }

    private fun area(p: List<DoubleArray>): Double {
        val sum = DoubleArray(3)
        for (i in p.indices) CutPlane.cross(p[i], p[(i + 1) % p.size]).forEachIndexed { k, x -> sum[k] += x }
        return sqrt(CutPlane.dot(sum, sum)) / 2
    }

    /** A house that is turned on its plot is cut along its own walls. */
    @Test
    fun theWallsTellWhichWayTheHouseStands() {
        for (deg in listOf(0.0, 1.0, 17.0, 45.0, 60.0, 89.0)) {
            val a = Math.toRadians(deg)
            val m = floatArrayOf(cos(a).toFloat() * 9, sin(a).toFloat() * 9, 0f, 0f, -sin(a).toFloat(), cos(a).toFloat(), 0f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 0f, 1f)
            val mesh = MeshModel.parse(SkmbBuilder().add(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1, matrix = m)).build(), listOf("", "g"))
            assertEquals("$deg", deg, Math.toDegrees(CutPlane.runOf(mesh)), 0.05)
        }
        val flat = MeshModel.parse(SkmbBuilder().add(SkmbBuilder.El(1, floatArrayOf(0f, 0f, 0f, 1f, 0f, 0f, 0f, 1f, 0f), intArrayOf(0, 1, 2))).build(), listOf("", "g"))
        assertEquals("nothing upright", 0.0, CutPlane.runOf(flat), 0.0)
    }
}
