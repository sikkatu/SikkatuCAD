// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.OutputStream
import java.math.BigDecimal
import java.math.RoundingMode

/**
 * Tables on their way to a file: words, numbers that stay numbers and formulas that the program there counts on. [Ods]
 * writes them in the open format, [Xlsx] in the one of Excel, both without a library. Only what a table of quantities
 * needs; plain Kotlin, so a JVM test runs it.
 */
object Table {

    /** How a cell looks; [INPUT] is a number that the person is meant to change. */
    enum class Look { PLAIN, TITLE, NOTE, HEAD, SECTION, INPUT }

    sealed class Cell {
        abstract val look: Look
    }

    class Text(val text: String, override val look: Look = Look.PLAIN) : Cell()

    /**
     * A number with so many [decimals], or as it is ([AS_IT_IS]). [formula] is counted by the program that opens the file,
     * [value] is what it comes to.
     */
    class Number(val value: Double, val decimals: Int, override val look: Look = Look.PLAIN, val formula: ((Dialect) -> String)? = null) : Cell()

    /** A formula is the same in every format but for the way it names a cell. */
    interface Dialect {
        /** The separator of the arguments of a function. */
        val comma: String

        fun cell(at: String): String

        /** A cell of the sheet with this number. */
        fun cell(sheet: Int, at: String): String

        fun range(from: String, to: String): String
    }

    /**
     * [widths] of the columns in characters; the rows down to and with [head] stay in sight; with [filter] the head has
     * the buttons that choose rows. A cell that is null is empty; [Look.SECTION] rows are filled through.
     */
    class Sheet(val name: String, val widths: List<Int>, val rows: List<List<Cell?>>, val head: Int, val filter: Boolean = false)

    /** The formats of a table, the open one first. */
    enum class Format(val extension: String, val write: (List<Sheet>, OutputStream) -> Unit) {
        ODS("ods", Ods::write),
        XLSX("xlsx", Xlsx::write),
    }

    const val AS_IT_IS = -1

    /** What [Number.decimals] can be; the place in this list is that of its style. */
    val DIGITS = listOf(AS_IT_IS, 0, 2, 3, 1)

    /** The letters of a column: 0 is A, 26 is AA. */
    fun column(index: Int): String {
        var n = index + 1
        val out = StringBuilder()
        while (n > 0) {
            out.insert(0, 'A' + (n - 1) % 26)
            n = (n - 1) / 26
        }
        return out.toString()
    }

    /** Names that both formats take: 31 characters, none of the signs they use themselves, no name twice. */
    fun names(sheets: List<Sheet>): List<String> {
        val out = ArrayList<String>()
        for ((i, name) in sheets.map { it.name }.withIndex()) {
            val clean = name.map { if (it in "[]:*?/\\") ' ' else it }.joinToString("").trim().trim('\'').take(31).ifEmpty { "Sheet${i + 1}" }
            out += if (out.any { it.equals(clean, ignoreCase = true) }) "${clean.take(28)} ${i + 1}" else clean
        }
        return out
    }

    /** The look of a cell that is empty: the one of its row, so that a table has no holes. */
    fun lookOfEmpty(row: List<Cell?>): Look? = when (row.firstOrNull { it != null }?.look) {
        Look.SECTION -> Look.SECTION
        Look.PLAIN -> Look.PLAIN
        else -> null
    }

    fun digits(value: Double): String = BigDecimal.valueOf(value).toPlainString()

    /** A number as it is read, for programs that only show a table. */
    fun shown(n: Number): String =
        if (n.decimals == AS_IT_IS) BigDecimal.valueOf(n.value).stripTrailingZeros().toPlainString() else BigDecimal.valueOf(n.value).setScale(n.decimals, RoundingMode.HALF_UP).toPlainString()

    /** Text as XML takes it; signs that XML has no place for are left out. */
    fun escape(text: String): String = buildString {
        var i = 0
        while (i < text.length) {
            val code = text.codePointAt(i)
            i += Character.charCount(code)
            when {
                code == '&'.code -> append("&amp;")
                code == '<'.code -> append("&lt;")
                code == '>'.code -> append("&gt;")
                code == '"'.code -> append("&quot;")
                code == 0x9 || code == 0xA || code in 0x20..0xD7FF || code in 0xE000..0xFFFD || code > 0xFFFF -> appendCodePoint(code)
            }
        }
    }
}
