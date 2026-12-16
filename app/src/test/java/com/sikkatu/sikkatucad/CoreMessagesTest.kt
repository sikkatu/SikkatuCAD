// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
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
    fun everyRuleIsCompleteAndReadsItsOwnEnglishBack() {
        for ((i, r) in CoreMessages.RULES.withIndex()) {
            assertTrue("empty words in ${r.rust}", r.ru.isNotBlank() && r.zh.isNotBlank() && r.es.isNotBlank())
            assertTrue("dots in ${r.rust}", listOf(r.ru, r.zh, r.es).none { it.contains("…") || it.contains("...") })
            val example = r.rust.replace(hole, "X")
            val hit = r.regex.matchEntire(example)
            assertNotNull("the rule does not match its own text: ${r.rust}", hit)
            assertEquals("placeholders of ${r.rust}", r.groups, hit!!.groupValues.size - 1)
            for (t in listOf(r.ru, r.zh, r.es)) {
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
            assertTrue(code, words.ru.isNotBlank() && words.zh.isNotBlank() && words.es.isNotBlank())
        }
        for (code in listOf("bad_args", "not_supported_for_format", "edit_failed", "not_found", "io", "internal")) {
            assertTrue("no words for $code", CoreMessages.LEADS.containsKey(code))
        }
    }
}
