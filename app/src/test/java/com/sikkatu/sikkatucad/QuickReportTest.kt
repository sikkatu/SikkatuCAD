// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** C14.6: the lines of "Сведения" from a reply of quick_report. */
class QuickReportTest {
    private val say: (Int, Array<Any>) -> String = { id, args -> if (args.isEmpty()) "#$id" else "#$id ${args.joinToString(" ")}" }

    @Test
    fun aWallShowsItsNumbersAndLayers() {
        val q = JSONObject(
            """{"kind":"wall","length":6.0,"thickness":0.28,"height":3.0,"area_gross":18.0,"area_net":16.11,"volume":5.04,"openings":1,
               "layers":[{"material":"Plaster","thickness":0.015},{"material":"Concrete block","thickness":0.2}]}"""
        )
        val l = QuickReport.lines(q, say)
        assertEquals("#${R.string.q_length}: 6.000 m", l[0])
        assertEquals("#${R.string.q_area_net}: 16.11 m²", l[4])
        assertTrue(l.contains("  Concrete block — 200 mm"))
    }

    @Test
    fun aRunShowsItsSizeAndTheRun() {
        val q = JSONObject("""{"kind":"run","length":2.0,"diameter":0.11,"systems":["Sewer"],"run":{"elements":7,"length":9.456}}""")
        val l = QuickReport.lines(q, say)
        assertEquals(listOf("#${R.string.q_length}: 2.000 m", "#${R.string.q_diameter}: 110 mm", "#${R.string.q_systems}: Sewer", "#${R.string.q_run} 7 9.46"), l)
    }
}
