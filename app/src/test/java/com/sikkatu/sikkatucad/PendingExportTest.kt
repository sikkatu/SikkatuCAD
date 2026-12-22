// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** What a screen writes down about a file that waits for its place, and what the next screen reads. */
class PendingExportTest {
    @get:Rule
    val folder = TemporaryFolder()

    @Test
    fun theNextScreenReadsWhatTheLastOneWroteDown() {
        val file = folder.newFile("drawing|1:2.dxf") // the signs of the note itself, in a name
        for (holds in listOf(null, PendingExport.Revision(7, 0), PendingExport.Revision(12, 345))) {
            val read = PendingExport.decode(PendingExport(file, holds).encode())!!
            assertEquals(file, read.file)
            assertEquals(holds, read.holds)
        }
    }

    @Test
    fun aFileThatIsGoneIsNotWaiting() {
        val file = folder.newFile("drawing.dxf")
        val note = PendingExport(file, PendingExport.Revision(7, 1)).encode()
        file.delete()
        for (text in listOf(note, null, "", "7:1", "|")) assertNull(text, PendingExport.decode(text))
    }
}
