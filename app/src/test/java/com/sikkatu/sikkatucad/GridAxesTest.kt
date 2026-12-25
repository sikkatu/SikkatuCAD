// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class GridAxesTest {
    /** A from (0, 0) to (10, 0), 1 from (2, 0) to (2, 8), in the world; the middle of the mesh is at (5, 4, 1). */
    private val axes = GridAxes.parse(
        JSONObject(
            """{"axes": [
              {"tag": "A", "points": [[0, 0, 0], [10, 0, 0]], "drawn": [[-1, 0, 0], [11, 0, 0]]},
              {"tag": "1", "points": [[2, 0, 0], [2, 8, 0]], "drawn": [[2, -1, 0], [2, 9, 0]]}]}""",
        ),
        doubleArrayOf(5.0, 4.0, 1.0),
    )

    @Test
    fun theAxesLieOnTheHeightOfTheCutWithTheirTagsAtBothEnds() {
        val marks = GridAxes.marks(axes, 0.2)
        assertEquals(listOf("A", "A", "1", "1"), marks.filterIsInstance<OverlayItem.Label>().map { it.text })
        assertArrayEquals(doubleArrayOf(-6.0, -4.0, 0.2), marks.filterIsInstance<OverlayItem.Poly>()[0].points[0], 1e-9)
        assertEquals("without a cut an axis lies where the file has it", -1.0, (GridAxes.marks(axes, null)[0] as OverlayItem.Poly).points[0][2], 1e-9)
    }

    @Test
    fun aPointTakesHoldOfAnAxisAndOfACrossingAndKeepsItsHeight() {
        assertArrayEquals(doubleArrayOf(1.0, -4.0, 2.5), GridAxes.snap(axes, doubleArrayOf(1.0, -3.95, 2.5), 0.1)!!, 1e-9)
        assertArrayEquals(doubleArrayOf(-3.0, -4.0, 0.0), GridAxes.snap(axes, doubleArrayOf(-2.93, -4.06, 0.0), 0.1)!!, 1e-9)
        assertNull(GridAxes.snap(axes, doubleArrayOf(1.0, -3.0, 0.0), 0.1))
    }
}
