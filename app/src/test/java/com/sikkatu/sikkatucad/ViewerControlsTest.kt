// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Test

class ViewerControlsTest {
    @Test
    fun aNewEmptyIfcModelCanBeEdited() {
        val c = ViewerControls.of(idle = true, hasGeometry = false, editable = true)
        assertEquals(ViewerControls(view = false, edit = true, texts = true), c)
    }

    @Test
    fun anIfcModelWithElementsHasEverything() {
        val c = ViewerControls.of(idle = true, hasGeometry = true, editable = true)
        assertEquals(ViewerControls(view = true, edit = true, texts = true), c)
    }

    @Test
    fun aMeshWithoutEditHasOnlyTheView() {
        val c = ViewerControls.of(idle = true, hasGeometry = true, editable = false)
        assertEquals(ViewerControls(view = true, edit = false, texts = true), c)
    }

    @Test
    fun anEmptyFileThatCannotBeEditedHasNothing() {
        val c = ViewerControls.of(idle = true, hasGeometry = false, editable = false)
        assertEquals(ViewerControls(view = false, edit = false, texts = false), c)
    }

    @Test
    fun nothingWorksWhileSomethingRuns() {
        for (geometry in listOf(false, true)) {
            for (editable in listOf(false, true)) {
                val c = ViewerControls.of(idle = false, hasGeometry = geometry, editable = editable)
                assertEquals(ViewerControls(view = false, edit = false, texts = false), c)
            }
        }
    }
}
