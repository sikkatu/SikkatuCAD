// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ViewerMemoryTest {

    @After
    fun reset() = ViewerMemory.closedByUser()

    @Test
    fun nothingToBringBackByDefault() {
        assertNull(ViewerMemory.toReopen(true))
        assertNull(ViewerMemory.toReopen(false))
    }

    @Test
    fun openViewerComesBackOnlyForALauncherStart() {
        ViewerMemory.opened("content://docs/1", "house.ifc")
        assertNull(ViewerMemory.toReopen(false)) // a "view this file" intent from another app
        val e = ViewerMemory.toReopen(true)!!
        assertEquals("content://docs/1", e.uri)
        assertEquals("house.ifc", e.title)
        // asking does not consume it: the viewer can be closed by the system twice in a row
        assertEquals("house.ifc", ViewerMemory.toReopen(true)!!.title)
    }

    @Test
    fun theUsersOwnExitForgetsIt() {
        ViewerMemory.opened("content://docs/1", "house.ifc")
        ViewerMemory.closedByUser()
        assertNull(ViewerMemory.toReopen(true))
    }

    @Test
    fun anotherFileReplacesTheFirst() {
        ViewerMemory.opened("content://docs/1", "a.ifc")
        ViewerMemory.opened("content://docs/2", "b.ifc")
        assertEquals("b.ifc", ViewerMemory.toReopen(true)!!.title)
    }
}
