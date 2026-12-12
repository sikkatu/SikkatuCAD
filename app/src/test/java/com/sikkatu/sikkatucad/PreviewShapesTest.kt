// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The ghost of what is not in the model yet: a box where an element will stand, the pieces of a run. */
class PreviewShapesTest {

    /** min x, min y, min z, max x, max y, max z of the vertices. */
    private fun bounds(xyz: FloatArray): DoubleArray {
        val b = doubleArrayOf(1e9, 1e9, 1e9, -1e9, -1e9, -1e9)
        for (i in xyz.indices step 3) for (k in 0..2) {
            b[k] = minOf(b[k], xyz[i + k].toDouble())
            b[k + 3] = maxOf(b[k + 3], xyz[i + k].toDouble())
        }
        return b
    }

    private fun near(e: DoubleArray, a: DoubleArray) =
        assertTrue("${e.toList()} != ${a.toList()}", e.indices.all { kotlin.math.abs(e[it] - a[it]) < 1e-5 })

    @Test
    fun aBoxStandsOnItsPlaneAroundItsMiddle() {
        val s = PreviewShapes().box(2.0, 3.0, 0.5, 0.4, 0.2, 1.0)
        assertEquals(36 * 3, s.triangles.size) // 12 triangles
        assertEquals(24 * 3, s.edges.size) // 12 edges
        near(doubleArrayOf(1.8, 2.9, 0.5, 2.2, 3.1, 1.5), bounds(s.triangles))
    }

    @Test
    fun aTurnedBoxTurnsAboutItsMiddle() {
        val s = PreviewShapes().box(0.0, 0.0, 0.0, 0.4, 0.2, 1.0, deg = 90.0)
        near(doubleArrayOf(-0.1, -0.2, 0.0, 0.1, 0.2, 1.0), bounds(s.triangles))
    }

    @Test
    fun aPieceOfARunGoesFromEndToEnd() {
        val s = PreviewShapes().piece(doubleArrayOf(0.0, 0.0, 1.0), doubleArrayOf(3.0, 0.0, 1.0), 0.1, 0.1)
        near(doubleArrayOf(0.0, -0.05, 0.95, 3.0, 0.05, 1.05), bounds(s.triangles))
        // a thin pipe still shows: at least MIN_SIDE across
        val thin = PreviewShapes().piece(doubleArrayOf(0.0, 0.0, 0.0), doubleArrayOf(0.0, 2.0, 0.0), 0.01, 0.01)
        val b = bounds(thin.triangles)
        assertEquals(PreviewShapes.MIN_SIDE, b[3] - b[0], 1e-5)
        // a vertical piece and one of no length
        val up = PreviewShapes().piece(doubleArrayOf(0.0, 0.0, 0.0), doubleArrayOf(0.0, 0.0, 2.0), 0.2, 0.2)
        near(doubleArrayOf(-0.1, -0.1, 0.0, 0.1, 0.1, 2.0), bounds(up.triangles))
        assertTrue(PreviewShapes().piece(doubleArrayOf(1.0, 1.0, 1.0), doubleArrayOf(1.0, 1.0, 1.0), 0.1, 0.1).isEmpty)
    }

    @Test
    fun theMarkIsThreeLines() {
        val s = PreviewShapes().mark(1.0, 2.0, 3.0, 0.25)
        assertEquals(6 * 3, s.edges.size)
        near(doubleArrayOf(0.75, 1.75, 3.0, 1.25, 2.25, 3.5), bounds(s.edges))
    }
}
