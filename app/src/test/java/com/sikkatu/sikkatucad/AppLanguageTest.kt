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
