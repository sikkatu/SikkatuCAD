// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * The state of a text translation: the texts of a file, the languages to translate them into and what was typed or
 * loaded for each. The screens only draw it. A text is named by an id that stays the same for the same place of the
 * file (the handle of a drawing entity, `<GlobalId>#<Attribute>` in an IFC model), so a translation file made
 * earlier fits again.
 */
class TextTranslations(languages: Collection<String> = listOf("en", "th")) {

    /** One text of the file: where it is ([id]), what kind it is ([type]), its words and its class or layer. */
    data class Entry(val id: String, val type: String, val text: String, val layer: String)

    enum class Added { ADDED, EMPTY, DUPLICATE }

    var entries: List<Entry> = emptyList()
        private set

    /** The languages shown as fields, in the order they were added. */
    val languages: MutableSet<String> = linkedSetOf<String>().apply { addAll(languages) }

    private val byId = linkedMapOf<String, MutableMap<String, String>>()

    /** The texts that the file has now. What was typed stays: the ids tell which text it belongs to. */
    fun setEntries(list: List<Entry>) {
        entries = list
    }

    /** Forget the texts and the translations (another file is open). */
    fun clear() {
        entries = emptyList()
        byId.clear()
    }

    /** The translations of one text, by language; the map is the one the screen edits. */
    fun of(id: String): MutableMap<String, String> = byId.getOrPut(id) { linkedMapOf() }

    /** Take the translations of a loaded file (id -> language -> words); new languages are added. Returns the count. */
    fun merge(rows: Map<String, Map<String, String>>): Int {
        var count = 0
        for ((id, byLang) in rows) {
            val store = of(id)
            for ((lang, value) in byLang) {
                store[lang] = value
                languages.add(lang)
                count++
            }
        }
        return count
    }

    /** A language code as people type it: trimmed, lower case, `_` as `-`. */
    fun addLanguage(raw: String): Added {
        val code = raw.trim().lowercase().replace("_", "-")
        if (code.isEmpty()) return Added.EMPTY
        return if (languages.add(code)) Added.ADDED else Added.DUPLICATE
    }

    /** The words to write for [lang]: the translation, or the original where there is none (blank means "keep"). */
    fun edits(lang: String): Map<String, String> =
        entries.associate { e -> e.id to (byId[e.id]?.get(lang).orEmpty().ifBlank { e.text }) }

    /** How many texts have a translation for [lang]. */
    fun translatedCount(lang: String): Int = entries.count { !byId[it.id]?.get(lang).isNullOrBlank() }

    /** The translations of one text, as they are written to a translation file. */
    fun translationsOf(id: String): Map<String, String> = byId[id].orEmpty().toMap()
}
