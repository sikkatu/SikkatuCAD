// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Test

class KindWordsTest {
    private val russian = listOf("wall" to "Стены", "slab" to "Плиты и перекрытия", "column" to "Колонны", "stair" to "Лестницы и пандусы", "pile" to "Сваи", "beam" to "Балки")

    private fun of(text: String, kinds: List<Pair<String, String>>) = KindWords.of(text, kinds).mapValues { it.value.single() }

    @Test
    fun aWordNamesAKindInAnyEnding() {
        assertEquals(mapOf("колонна" to "column"), of("Колонна 12", russian))
        assertEquals(mapOf("перекрытие" to "slab"), of("перекрытие", russian))
        assertEquals(mapOf("свая" to "pile", "лест" to "stair"), of("свая лест", russian))
        assertEquals(emptyMap<String, String>(), of("ст к1 плинтус балкон-7", russian))
        assertEquals(mapOf("column" to "column"), of("column level 1", listOf("column" to "Columns", "wall" to "Walls")))
        assertEquals(mapOf("viga" to "beam"), of("viga", listOf("beam" to "Vigas", "column" to "Columnas")))
    }

    @Test
    fun aWordOfOneSignIsEnoughWhereAWordIsOneSign() {
        assertEquals(mapOf("柱" to "column"), of("柱", listOf("column" to "柱", "beam" to "梁")))
        assertEquals(mapOf("墙体" to "wall"), of("墙体", listOf("wall" to "墙", "beam" to "梁")))
        assertEquals(mapOf("เสา" to "column"), of("เสา", listOf("column" to "เสา", "beam" to "คาน")))
    }
}
