// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SectionBandsTest {
    private val reply = JSONObject(
        """{"bands":[{"guid":"W1","normal":[0,1,0],"edges":[-0.1,0.0,0.15,0.3],"rgb":[[217,207,191],[242,211,91],[154,156,160]]},
            {"guid":"gone","normal":[1,0,0],"edges":[0,1],"rgb":[[1,2,3]]}]}"""
    )

    @Test
    fun aWallIsPackedInItsSlotRelativeToTheCentre() {
        val p = SectionBands.pack(reply, doubleArrayOf(5.0, 2.0, 0.0)) { if (it == "W1") 300 else null }!!
        assertEquals(1, p.walls)
        assertEquals(2, p.rows)
        val at = ((300 / SectionBands.PER_ROW) * p.width + (300 % SectionBands.PER_ROW) * SectionBands.SLOT) * 4
        assertEquals(1f, p.data[at + 1], 1e-6f)
        // the centre is 2 m along the normal: every edge 2 m less
        assertEquals(-2.1f, p.data[at + 2], 1e-6f)
        assertEquals(3f, p.data[at + 3], 0f)
        assertEquals(-1.85f, p.data[at + 8], 1e-6f)
        assertEquals(211 / 255f, p.data[at + 10], 1e-6f)
    }

    @Test
    fun nothingWhenNoWallIsOnTheScreen() {
        assertNull(SectionBands.pack(reply, doubleArrayOf(0.0, 0.0, 0.0)) { null })
    }
}
