// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

/**
 * The little part of Markdown that the texts of the app use (the Readme): `#`/`##`/`###` headings,
 * `- ` bullets, paragraphs (a line break inside a paragraph stays), `**bold**` and `` `code` ``.
 */
object MiniMarkdown {

    sealed class Block {
        data class Heading(val level: Int, val text: String) : Block()
        data class Para(val text: String) : Block()
        data class Bullet(val text: String) : Block()
    }

    data class Run(val text: String, val bold: Boolean = false, val code: Boolean = false)

    fun parse(source: String): List<Block> {
        val out = ArrayList<Block>()
        val para = StringBuilder()
        fun flush() {
            if (para.isNotEmpty()) {
                out.add(Block.Para(para.toString()))
                para.setLength(0)
            }
        }
        for (raw in source.lines()) {
            val t = raw.trim()
            when {
                t.isEmpty() -> flush()
                t.startsWith("#") -> {
                    flush()
                    val marks = t.takeWhile { it == '#' }.length
                    out.add(Block.Heading(marks.coerceAtMost(3), t.substring(marks).trim()))
                }
                t.startsWith("- ") || t.startsWith("* ") -> {
                    flush()
                    out.add(Block.Bullet(t.substring(2).trim()))
                }
                else -> {
                    if (para.isNotEmpty()) para.append('\n')
                    para.append(t)
                }
            }
        }
        flush()
        return out
    }

    fun runs(text: String): List<Run> {
        val out = ArrayList<Run>()
        val plain = StringBuilder()
        fun flush() {
            if (plain.isNotEmpty()) {
                out.add(Run(plain.toString()))
                plain.setLength(0)
            }
        }
        var i = 0
        while (i < text.length) {
            if (text.startsWith("**", i)) {
                val end = text.indexOf("**", i + 2)
                if (end > i + 2) {
                    flush()
                    out.add(Run(text.substring(i + 2, end), bold = true))
                    i = end + 2
                    continue
                }
            }
            if (text[i] == '`') {
                val end = text.indexOf('`', i + 1)
                if (end > i + 1) {
                    flush()
                    out.add(Run(text.substring(i + 1, end), code = true))
                    i = end + 1
                    continue
                }
            }
            plain.append(text[i])
            i++
        }
        flush()
        return out
    }
}
