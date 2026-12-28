// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

class AppLanguageTest {
    private val system = Locale("de")

    @Test
    fun aSavedChoiceWinsOverTheSystem() {
        assertEquals("ru", AppLanguage.localeFor("ru", system).language)
        assertEquals("zh", AppLanguage.localeFor("zh", system).language)
        assertEquals("en", AppLanguage.localeFor("en", system).language)
        assertEquals("th", AppLanguage.localeFor("th", system).language)
    }

    @Test
    fun spanishIsTheSpanishOfMexico() {
        // С31: the choice "es" and a Spanish system in any region are es-MX
        assertEquals(Locale("es", "MX"), AppLanguage.localeFor("es", system))
        assertEquals(Locale("es", "MX"), AppLanguage.localeFor("", Locale("es", "ES")))
        assertEquals(Locale("es", "MX"), AppLanguage.localeFor("", Locale("es", "US")))
        // its numbers: a decimal point and a comma between thousands (CLDR es-MX), not the comma of Spain
        assertEquals("1,234.5", AppLanguage.formatNumber(1234.5, 1, AppLanguage.localeFor("es", system)))
        assertEquals("1.234,5", AppLanguage.formatNumber(1234.5, 1, Locale("es", "ES")))
        assertEquals("1234.5", String.format(AppLanguage.MEXICO, "%.1f", 1234.5))
        // its dates: DD/MM/YYYY
        val utc = java.util.TimeZone.getTimeZone("UTC")
        val ms = 1_765_800_000_000L // 2025-12-15 12:00 UTC
        assertEquals("15/12/2025 12:00", AppLanguage.formatHistoryTime(ms, AppLanguage.MEXICO, utc))
        assertEquals("12-15 12:00", AppLanguage.formatHistoryTime(ms, Locale.ENGLISH, utc))
    }

    @Test
    fun thaiWritesItsNumbersWithADecimalPointAndTheDayFirst() {
        val th = AppLanguage.localeFor("th", system)
        assertEquals("1,234.5", AppLanguage.formatNumber(1234.5, 1, th))
        assertEquals("15/12/2025 12:00", AppLanguage.formatHistoryTime(1_765_800_000_000L, th, java.util.TimeZone.getTimeZone("UTC")))
    }

    @Test
    fun noChoiceMeansTheSystemLanguage() {
        assertEquals("de", AppLanguage.localeFor("", system).language)
        assertEquals("de", AppLanguage.localeFor("xx", system).language)
    }

    @Test
    fun theCoreMessagesFollowTheLanguageOfTheLastScreen() {
        val raw = "code=bad_args msg=the element is already on this storey"
        AppLanguage.remember(Locale("ru"))
        assertEquals("ru", AppLanguage.current)
        val ru = CoreMessages.text(raw, AppLanguage.current)
        AppLanguage.remember(Locale("en"))
        assertEquals("en", AppLanguage.current)
        val en = CoreMessages.text(raw, AppLanguage.current)
        assertEquals("the element is already on this storey", en)
        assertNotEquals(en, ru)
    }
}
