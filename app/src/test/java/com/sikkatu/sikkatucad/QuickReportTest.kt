// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.util.Locale
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** C14.6: the lines of "Сведения" from a reply of quick_report. */
class QuickReportTest {
    private val before = AppLanguage.currentLocale

    @After
    fun asBefore() = AppLanguage.remember(before)

    private fun lines(json: String, folder: String = "values", locale: Locale = Locale.ENGLISH): List<String> {
        AppLanguage.remember(locale)
        return QuickReport.lines(JSONObject(json), Words(folder).say)
    }

    private val wall =
        """{"kind":"wall","length":6.0,"thickness":0.28,"height":3.0,"area_gross":18.0,"area_net":16.11,"volume":5.04,"openings":1,
           "layers":[{"material":"Plaster","thickness":0.015},{"material":"Concrete block","thickness":0.2}]}"""

    @Test
    fun aWallShowsItsNumbersAndLayers() {
        val l = lines(wall)
        val word = Words("values").say
        assertEquals("${word.word(R.string.q_length)}: 6.000 m", l[0])
        assertEquals("${word.word(R.string.q_area_net)}: 16.11 m²", l[4])
        assertTrue(l.contains("  Concrete block — 200 mm"))
    }

    @Test
    fun theUnitsAreInTheLanguageOfTheApp() {
        val ru = lines(wall, "values-ru", Locale("ru"))
        assertTrue(ru[0], ru[0].endsWith(": 6,000 м"))
        assertTrue(ru[4], ru[4].endsWith(": 16,11 м²"))
        assertTrue(ru[5], ru[5].endsWith(": 5,040 м³"))
        assertTrue(ru.contains("  Concrete block — 200 мм"))
        val zh = lines(wall, "values-zh", Locale("zh"))
        assertTrue(zh[4], zh[4].endsWith(": 16.11 平方米"))
    }

    @Test
    fun aRunShowsItsSizeAndTheRun() {
        val l = lines("""{"kind":"run","length":2.0,"diameter":0.11,"systems":["Sewer"],"run":{"elements":7,"length":9.456}}""")
        val say = Words("values").say
        assertEquals(
            listOf(
                "${say.word(R.string.q_length)}: 2.000 m", "${say.word(R.string.q_diameter)}: 110 mm",
                "${say.word(R.string.q_systems)}: Sewer", say(R.string.q_run, arrayOf(7, "9.46")),
            ),
            l,
        )
    }

    @Test
    fun aRoofShowsItsAreaInPlanToo() {
        val l = lines("""{"kind":"slab","area":82.561,"area_plan":71.5,"perimeter":38.702,"thickness":0.2,"volume":16.512}""")
        val say = Words("values").say
        assertEquals(listOf("${say.word(R.string.q_area)}: 82.56 m²", "${say.word(R.string.q_area_plan)}: 71.50 m²"), l.take(2))
    }

    @Test
    fun aWallWhoseOpeningsAreStillInItSaysSo() {
        val said = Words("values").say.word(R.string.q_not_cut)
        assertTrue(said in lines("""{"kind":"wall","volume":5.78,"openings":1,"not_cut":true}"""))
        assertTrue(said !in lines("""{"kind":"wall","volume":5.544,"openings":1,"not_cut":false}"""))
    }
}
