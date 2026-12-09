// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TextTranslationsTest {
    private fun sample(): TextTranslations {
        val t = TextTranslations(listOf("en"))
        t.setEntries(
            listOf(
                TextTranslations.Entry("A#Name", "NAME", "Wand", "IfcWall"),
                TextTranslations.Entry("B#Name", "NAME", "Tür", "IfcDoor"),
                TextTranslations.Entry("B#prop:Pset_X::Note", "PROP", "Notiz", "IfcDoor"),
            )
        )
        return t
    }

    @Test
    fun aBlankTranslationKeepsTheOriginal() {
        val t = sample()
        t.of("A#Name")["ru"] = "Стена"
        t.of("B#Name")["ru"] = "  "
        val edits = t.edits("ru")
        assertEquals("Стена", edits["A#Name"])
        assertEquals("Tür", edits["B#Name"])
        assertEquals("Notiz", edits["B#prop:Pset_X::Note"])
        assertEquals(3, edits.size)
        assertEquals(1, t.translatedCount("ru"))
    }

    @Test
    fun aLoadedFileAddsItsLanguagesAndKeepsWhatWasTyped() {
        val t = sample()
        t.of("A#Name")["en"] = "Wall"
        val n = t.merge(mapOf("B#Name" to mapOf("en" to "Door", "fr" to "Porte"), "A#Name" to mapOf("fr" to "Mur")))
        assertEquals(3, n)
        assertTrue(t.languages.containsAll(listOf("en", "fr")))
        assertEquals("Wall", t.translationsOf("A#Name")["en"])
        assertEquals("Mur", t.translationsOf("A#Name")["fr"])
        assertEquals("Porte", t.translationsOf("B#Name")["fr"])
    }

    @Test
    fun aLanguageCodeIsNormalizedAndNotAddedTwice() {
        val t = TextTranslations(listOf("en"))
        assertEquals(TextTranslations.Added.EMPTY, t.addLanguage("   "))
        assertEquals(TextTranslations.Added.DUPLICATE, t.addLanguage(" EN "))
        assertEquals(TextTranslations.Added.ADDED, t.addLanguage("pt_BR"))
        assertEquals(TextTranslations.Added.DUPLICATE, t.addLanguage("pt-br"))
        assertEquals(listOf("en", "pt-br"), t.languages.toList())
    }

    @Test
    fun newTextsKeepTheTranslationsOfTheSamePlaces() {
        val t = sample()
        t.of("A#Name")["ru"] = "Стена"
        t.setEntries(listOf(TextTranslations.Entry("A#Name", "NAME", "Wand", "IfcWall")))
        assertEquals("Стена", t.edits("ru")["A#Name"])
        t.clear()
        assertTrue(t.entries.isEmpty())
        assertTrue(t.translationsOf("A#Name").isEmpty())
    }
}
