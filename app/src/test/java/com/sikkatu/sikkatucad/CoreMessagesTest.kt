// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CoreMessagesTest {
    private fun raw(code: String, msg: String) = "code=$code msg=$msg"

    private val hole = Regex("""\{[^{}]*\}""")

    @Test
    fun englishIsLeftAsTheCoreWroteIt() {
        val m = raw("bad_args", "the element is already on this storey")
        assertEquals("the element is already on this storey", CoreMessages.text(m, "en"))
        assertEquals("the element is already on this storey", CoreMessages.text(m, "de"))
    }

    @Test
    fun aTextThatIsNotAnErrorOfTheCoreIsNotTouched() {
        assertEquals("boom", CoreMessages.text("boom", "ru"))
        assertEquals("?", CoreMessages.text("?", "zh"))
    }

    @Test
    fun theValuesOfTheCoreGoIntoTheWordsOfTheApp() {
        val wall = raw("bad_args", "the target of an opening must be a wall (IfcWall), not IFCSLAB")
        val ru = CoreMessages.text(wall, "ru")
        assertTrue(ru, ru.startsWith("Дверь, окно или проём можно добавить только в стену") && ru.endsWith("IFCSLAB"))
        val zh = CoreMessages.text(wall, "zh")
        assertTrue(zh, zh.contains("IfcWall") && zh.endsWith("IFCSLAB"))
        assertEquals(
            "Значение «width» должно быть больше нуля",
            CoreMessages.text(raw("bad_args", "\"width\" must be greater than zero"), "ru")
        )
        assertEquals(
            "«Pset_X» принимает одно из значений: A, B",
            CoreMessages.text(raw("bad_args", "Pset_X takes one of: A, B"), "ru")
        )
    }

    @Test
    fun spanishSaysEveryRuleAndEveryCode() {
        // С31: every rule has its Spanish, with the values of the core in their places
        for (r in CoreMessages.RULES) assertTrue(r.rust, r.es.isNotBlank() && r.es != r.rust)
        val wall = raw("bad_args", "the target of an opening must be a wall (IfcWall), not IFCSLAB")
        assertEquals("El destino de un vano debe ser un muro (IfcWall), no IFCSLAB", CoreMessages.text(wall, "es"))
        assertEquals("No se aceptó la solicitud: something new", CoreMessages.text(raw("bad_args", "something new"), "es"))
        assertEquals("ช่องเปิดต้องอยู่บนผนัง (IfcWall) ไม่ใช่ IFCSLAB", CoreMessages.text(wall, "th"))
        assertEquals("ไม่รับคำขอ: something new", CoreMessages.text(raw("bad_args", "something new"), "th"))
    }

    @Test
    fun theSpecificRuleWinsOverTheGeneralOne() {
        assertEquals(
            "Высота и ширина должны быть больше нуля",
            CoreMessages.text(raw("bad_args", "\"height\" and \"width\" must be greater than zero"), "ru")
        )
    }

    @Test
    fun aMessageWithoutARuleGetsItsCodeInTheLanguageOfTheApp() {
        assertEquals(
            "Запрос не принят: something new",
            CoreMessages.text(raw("bad_args", "something new"), "ru")
        )
        assertEquals(
            "请求未被接受：something new",
            CoreMessages.text(raw("bad_args", "something new"), "zh")
        )
        // a code that is not listed: the English text, nothing invented
        assertEquals("x", CoreMessages.text(raw("unauthorized", "x"), "ru"))
    }

    @Test
    fun aDrawingThatDidNotOpenSaysWhyInTheLanguageOfTheApp() {
        val damaged = "the file is damaged or was not downloaded completely"
        assertEquals("The file is damaged or was not downloaded completely.", CoreMessages.whyNotOpened(damaged, "en"))
        assertEquals("Файл повреждён или скачан не до конца.", CoreMessages.whyNotOpened(damaged, "ru"))
        assertEquals("文件已损坏或未下载完整。", CoreMessages.whyNotOpened(damaged, "zh"))
        assertEquals("El archivo está dañado o no se descargó completo.", CoreMessages.whyNotOpened(damaged, "es"))
        assertEquals("ไฟล์เสียหายหรือดาวน์โหลดไม่ครบ", CoreMessages.whyNotOpened(damaged, "th"))
        val old = "a DWG of version AC1.50 is not supported: save it as a newer DWG or as DXF"
        assertEquals(
            "DWG версии AC1.50 не поддерживается: сохраните его в более новом DWG или в DXF.",
            CoreMessages.whyNotOpened(old, "ru")
        )
        // the same words where the API gives the message with its code
        assertEquals("Файл повреждён или скачан не до конца", CoreMessages.text(raw("model_broken", damaged), "ru"))
        // a reason that says nothing to a person stays with the text of the screen
        assertNull(CoreMessages.whyNotOpened("dxf: Parse error: bad group code", "ru"))
    }

    @Test
    fun everyRuleIsCompleteAndReadsItsOwnEnglishBack() {
        for ((i, r) in CoreMessages.RULES.withIndex()) {
            assertTrue("empty words in ${r.rust}", r.ru.isNotBlank() && r.zh.isNotBlank() && r.es.isNotBlank() && r.th.any { it in '\u0E01'..'\u0E5B' || it == '}' })
            assertTrue("dots in ${r.rust}", listOf(r.ru, r.zh, r.es, r.th).none { it.contains("…") || it.contains("...") })
            val example = r.rust.replace(hole, "X")
            val hit = r.regex.matchEntire(example)
            assertNotNull("the rule does not match its own text: ${r.rust}", hit)
            assertEquals("placeholders of ${r.rust}", r.groups, hit!!.groupValues.size - 1)
            for (t in listOf(r.ru, r.zh, r.es, r.th)) {
                val used = Regex("""\{(\d+)\}""").findAll(t).map { it.groupValues[1].toInt() }.toSet()
                assertEquals("placeholders used by the words of ${r.rust}", (1..r.groups).toSet(), used)
            }
            // an earlier rule must not take this text: the first rule that fits wins
            for (j in 0 until i) {
                assertTrue(
                    "rule ${CoreMessages.RULES[j].rust} takes the text of ${r.rust}",
                    CoreMessages.RULES[j].regex.matchEntire(example) == null
                )
            }
        }
    }

    @Test
    fun everyCodeIsSaidInEveryLanguage() {
        assertTrue(CoreMessages.LEADS.size >= 10)
        for ((code, words) in CoreMessages.LEADS) {
            assertTrue(code, words.ru.isNotBlank() && words.zh.isNotBlank() && words.es.isNotBlank() && words.th.isNotBlank())
        }
        for (code in listOf("bad_args", "not_supported_for_format", "edit_failed", "not_found", "io", "internal")) {
            assertTrue("no words for $code", CoreMessages.LEADS.containsKey(code))
        }
    }
}
