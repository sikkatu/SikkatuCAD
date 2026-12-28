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

    /** Insulation and facing that another program has written as elements of their own. */
    @Test
    fun whatStandsInFrontOfAWallIsTold() {
        val ru = lines(
            """{"kind":"wall","length":6.0,"thickness":0.1,"in_front":[{"guid":"1","kind":"INSULATION","material":"Каменная вата","thickness":0.1},
               {"guid":"2","kind":"CLADDING","material":null,"thickness":0.12},{"guid":"3","kind":null,"material":null,"thickness":0.02}]}""",
            "values-ru", Locale("ru"),
        )
        assertEquals(listOf("Слои перед стеной:", "  Утеплитель: Каменная вата — 100 мм", "  Облицовка — 120 мм", "  Отделка, облицовка, утеплитель — 20 мм"), ru.takeLast(4))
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
    fun aBarShowsItsSizeItsMassAndItsConcrete() {
        val ru = lines(
            """{"kind":"rebar","count":1,"diameter":0.012,"steel":"A500C","bar_length":3.9,"length":3.9,"mass":3.462,"host":{"guid":"1","name":"Slab","kind":"slab"}}""",
            "values-ru", Locale("ru"),
        )
        assertEquals(listOf("Диаметр: 12 мм", "Сталь: A500C", "Длина стержня: 3,900 м", "Масса: 3,462 кг", "Лежит в: Slab"), ru)
        val mesh = lines(
            """{"kind":"rebar","count":55,"steel":null,"length":215.3,"mass":42.951,"host":null,"differs":true,
               "bars":[{"count":24,"diameter":0.0055,"length":144.0},{"count":31,"diameter":0.005,"length":71.3}]}""",
        )
        assertEquals(
            listOf(
                "24 bars of 5.5 mm, 144.000 m together", "31 bars of 5 mm, 71.300 m together", "Bars: 55", "Length together: 215.300 m", "Mass: 42.951 kg",
                "Drawn with another size than the model says",
            ),
            mesh,
        )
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
