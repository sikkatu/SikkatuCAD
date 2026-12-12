// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The dialogs and panels are dark, so every list on them must draw its rows light itself: a list that takes the
 * colour of its rows from the theme came out as dark text on the dark drop-down of a choice box. The source is read
 * here: lists of dialogs and choice boxes go through CadUi (DarkList, dialogItems, dialogChoices, choiceBox).
 */
class DarkListsTest {

    private fun sources(): List<File> {
        val dir = listOf("src/main/java/com/sikkatu/sikkatucad", "app/src/main/java/com/sikkatu/sikkatucad")
            .map { File(it) }.first { it.isDirectory }
        return dir.listFiles { f -> f.name.endsWith(".kt") }!!.sortedBy { it.name }
    }

    /** `File.kt:line: text` of every line of the sources (CadUi.kt left out) that matches [re]. */
    private fun hits(re: Regex): List<String> = sources().filter { it.name != "CadUi.kt" }.flatMap { f ->
        f.readLines().mapIndexedNotNull { i, line -> if (re.containsMatchIn(line)) "${f.name}:${i + 1}: ${line.trim()}" else null }
    }

    @Test
    fun aDialogListIsAnAdapterThatDrawsItsRowsLight() {
        val found = hits(Regex("""\.setItems\(|\.setMultiChoiceItems\(""")) +
            hits(Regex("""\.setSingleChoiceItems\(""")).filter { !it.contains("CadUi.dialogChoices(") } +
            hits(Regex("""\.setAdapter\(""")).filter { !it.contains("CadUi.dialogItems(") && !it.contains("CadUi.dialogChoices(") }
        assertTrue("lists of dialogs that take the colour of their rows from the theme:\n" + found.joinToString("\n"), found.isEmpty())
    }

    @Test
    fun everyAdapterAndChoiceBoxGoesThroughCadUi() {
        val adapters = hits(Regex("""\bArrayAdapter\b|\bSimpleAdapter\b|\bBaseAdapter\b"""))
        assertTrue("adapters outside CadUi.DarkList:\n" + adapters.joinToString("\n"), adapters.isEmpty())
        val rows = hits(Regex("""android\.R\.layout\.""")).filter { !it.contains("CadUi.DarkList(") }
        assertTrue("rows of platform lists outside CadUi.DarkList:\n" + rows.joinToString("\n"), rows.isEmpty())
        for (f in sources().filter { it.name != "CadUi.kt" }) {
            val text = f.readText()
            if (Regex("""\bSpinner\(""").containsMatchIn(text)) {
                assertTrue("${f.name} makes a choice box without CadUi.choiceBox", text.contains("CadUi.choiceBox("))
            }
        }
    }
}
