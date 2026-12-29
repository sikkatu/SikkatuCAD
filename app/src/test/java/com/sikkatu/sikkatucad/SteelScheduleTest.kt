// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.util.zip.ZipInputStream
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SteelScheduleTest {
    private val reply = JSONObject(
        """{"count":44,"mass":77.0,"stock":11.7,"spare":5,"numbered":false,
        "positions":[
          {"mark":"1","diameter":0.016,"steel":"Steel А500С","grade":"A500C","form":"straight","length":6.34,"count":4,"mass":40.026,"mass_each":10.007,"sides":[6340],"angles":[],"guids":["a"]},
          {"mark":"2","diameter":0.008,"steel":"A500C","grade":"A500C","form":"stirrup","length":1.377,"count":40,"mass":21.734,"mass_each":0.543,"sides":[344,344,344,344],"angles":[90,90,90],"guids":["b","c"]}],
        "steel":[{"steel":"A500C","standard":"ГОСТ 34028-2016","diameter":0.008,"count":40,"length":55.08,"mass":21.734},{"steel":"A500C","standard":"ГОСТ 34028-2016","diameter":0.016,"count":4,"length":25.36,"mass":40.026}],
        "elements":[{"names":["К1","К2"],"class":"IfcColumn","count":2,"guids":["h","k"],"bars":["b","c"],"mass":30.88,"storeys":["Этаж 1"],"positions":[{"mark":"1","count":2},{"mark":"2","count":20}],
          "by":[{"steel":"A500C","diameter":0.008,"mass":10.867},{"steel":"A500C","diameter":0.016,"mass":20.013}]}],
        "cutting":[{"steel":"A500C","diameter":0.008,"bars":5,"least":5,"waste":5.8,"plans":[{"times":5,"rest":684,"pieces":[{"mark":"2","length":1377,"count":8}]}],"too_long":[]},
          {"steel":"A500C","diameter":0.016,"bars":0,"least":0,"waste":0,"plans":[],"too_long":[{"mark":"1","length":12500,"count":4}]}],
        "buy":{"bars":[{"steel":"A500C","diameter":0.008,"standard":"ГОСТ 34028-2016","count":6,"length":70.2,"mass":27.7}],"wire":{"knots":160,"length":48,"mass":0.426},"chairs":20,"spacers":77},
        "changes":{"positions":[{"change":"count","mark":"2","was":{"diameter":0.008,"steel":"A500C","length":1.377,"count":38},"now":{"diameter":0.008,"steel":"A500C","length":1.377,"count":40}}],
          "steel":[{"steel":"A500C","diameter":0.008,"was":20.6,"now":21.7}]}}""",
    )
    private val ru = SteelSchedule(reply, Words("values-ru").say)

    @Test
    fun theLinesSayWhatToCutAndWhatToBuy() {
        val lines = ru.lines()
        assertTrue(lines[0].heading && lines[0].text.startsWith("Позиций: 2, стержней: 44"))
        assertEquals(listOf("b", "c"), lines.first { it.text.startsWith("2 · Ø8 A500C · хомут · 344 × 344") }.guids)
        for (t in listOf("прутков: 5, обрезки 5", "Позиция 1 длиннее прутка: 4 шт.", "Вязальная проволока 1,2 мм", "Подставки под верхние стержни: 20", "Фиксаторы защитного слоя: 77")) assertTrue(t, lines.any { t in it.text })
        assertEquals(listOf("b", "c"), lines.first { it.text.startsWith("К1, К2 (2)") }.guids)
        assertEquals(2, ru.changes().size)
        assertTrue(ru.changes()[0].text, "× 38 → Ø8 A500C" in ru.changes()[0].text)
    }

    @Test
    fun theTableHasTheFormsAndCountsByItself() {
        val sheets = ru.sheets("Дом")
        assertEquals(listOf("Ведомость деталей", "Расход стали", "Спецификация", "Раскрой", "Купить"), sheets.map { it.name })
        for (format in Table.Format.values()) {
            val bytes = ByteArrayOutputStream().also { format.write(sheets, it) }.toByteArray()
            val all = ZipInputStream(ByteArrayInputStream(bytes)).use { z -> generateSequence { z.nextEntry }.joinToString("") { z.readBytes().toString(Charsets.UTF_8) } }
            for (t in listOf("ГОСТ 34028-2016", "Ø16 A500C, L=6340", "8 × 1", "SUMPRODUCT", "PI()")) assertTrue("${format.extension}: $t", t in all)
        }
    }

    @Test
    fun barsOfSeveralLengthsAreToldApart() {
        assertEquals(listOf(11.7), SteelScreen.lengths("11,7"))
        assertEquals(listOf(10.0, 12.0), SteelScreen.lengths(" 12; 10 ;12"))
        for (wrong in listOf("", "0.5", "ten", "10; x")) assertEquals(wrong, null, SteelScreen.lengths(wrong))
        val two = JSONObject(reply.toString()).put("stock", org.json.JSONArray(listOf(10, 12)))
        two.getJSONObject("buy").put("bars", org.json.JSONArray("""[{"steel":"A500C","diameter":0.008,"stock":10,"count":3,"length":30,"mass":11.8},{"steel":"A500C","diameter":0.008,"stock":12,"count":2,"length":24,"mass":9.5}]"""))
        val s = SteelSchedule(two, Words("values-ru").say)
        val lines = s.lines().map { it.text }
        assertTrue("$lines", lines.any { "10 / 12 м" in it } && lines.any { it.startsWith("Ø8 A500C, 12 м: прутков: 2") || it.startsWith("Ø8 A500C, 12 м: ") })
        val bytes = ByteArrayOutputStream().also { Table.Format.values()[0].write(s.sheets("Дом"), it) }.toByteArray()
        val all = ZipInputStream(ByteArrayInputStream(bytes)).use { z -> generateSequence { z.nextEntry }.joinToString("") { z.readBytes().toString(Charsets.UTF_8) } }
        assertTrue("Ø8 A500C, L=12000" in all && "*12" in all && "*10" in all)
        // where the lengths are from, and what the file has not
        assertTrue(lines.none { "расчёта дома" in it })
        val told = SteelSchedule(JSONObject(two.toString()).put("stock_from", "results").put("without", JSONObject().put("what", "stirrups")), Words("values-ru").say).lines().map { it.text }
        assertTrue("$told", told.first().startsWith("\u26A0 В файле нет хомутов") && "Эти длины взяты из расчёта дома" in told)
    }

    @Test
    fun theWordsAreThereInEveryLanguage() {
        for (folder in listOf("values", "values-ru", "values-zh", "values-es", "values-th")) {
            val s = SteelSchedule(reply, Words(folder).say)
            val all = s.lines().joinToString("\n") { it.text } + s.changes().joinToString("\n") { it.text } + s.sheets("x").joinToString { it.name }
            assertFalse(folder, "null" in all || Regex("%[0-9]").containsMatchIn(all))
        }
        assertTrue(SteelSchedule(JSONObject("""{"steel":[]}"""), Words("values").say).isEmpty)
    }
}
