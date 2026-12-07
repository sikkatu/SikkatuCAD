// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.MiniMarkdown.Block
import com.sikkatu.sikkatucad.MiniMarkdown.Run
import org.junit.Assert.assertEquals
import org.junit.Test

class MiniMarkdownTest {

    @Test
    fun headingsBulletsAndParagraphs() {
        val blocks = MiniMarkdown.parse(
            """
            Intro line.

            ## Features
            - one;
            - two

            ## Links
            GitHub: https://example.org
            Chat: https://example.org/c
            """.trimIndent()
        )
        assertEquals(
            listOf(
                Block.Para("Intro line."),
                Block.Heading(2, "Features"),
                Block.Bullet("one;"),
                Block.Bullet("two"),
                Block.Heading(2, "Links"),
                Block.Para("GitHub: https://example.org\nChat: https://example.org/c")
            ),
            blocks
        )
    }

    @Test
    fun headingLevelsStopAtThree() {
        assertEquals(Block.Heading(1, "A"), MiniMarkdown.parse("# A").single())
        assertEquals(Block.Heading(3, "C"), MiniMarkdown.parse("##### C").single())
    }

    @Test
    fun inlineBoldAndCode() {
        assertEquals(
            listOf(Run("Open "), Run("DXF", bold = true), Run(" with "), Run("docs/API.md", code = true), Run(".")),
            MiniMarkdown.runs("Open **DXF** with `docs/API.md`.")
        )
    }

    @Test
    fun unclosedMarksStayPlain() {
        assertEquals(listOf(Run("a ** b ` c")), MiniMarkdown.runs("a ** b ` c"))
    }

    @Test
    fun emptyTextHasNoBlocks() {
        assertEquals(emptyList<Block>(), MiniMarkdown.parse(" \n\n"))
    }
}
