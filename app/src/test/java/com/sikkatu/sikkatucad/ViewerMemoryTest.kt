// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class ViewerMemoryTest {

    @After
    fun reset() {
        ViewerMemory.closedByUser()
        ViewerMemory.releaser = {}
    }

    private fun parked(uri: String, session: Long = 7L) =
        ViewerMemory.Parked(uri, session, "/cache/v.ifc", 3L, true, ViewerMemory.ViewState(null, "guid-1", 40))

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

    @Test
    fun aSessionParkedByTheSystemClosingTheViewerComesBackWithItsState() {
        ViewerMemory.opened("content://docs/1", "house.ifc")
        val p = parked("content://docs/1")
        assertTrue(ViewerMemory.park(p))
        assertNull(ViewerMemory.takeParked("content://docs/2")) // another file takes nothing
        val back = ViewerMemory.takeParked("content://docs/1")
        assertSame(p, back)
        assertEquals("guid-1", back!!.state.selectedGuid)
        assertNull(ViewerMemory.takeParked("content://docs/1")) // taken once
    }

    @Test
    fun aViewerTheUserLeftParksNothing() {
        ViewerMemory.opened("content://docs/1", "house.ifc")
        ViewerMemory.closedByUser()
        assertFalse(ViewerMemory.park(parked("content://docs/1"))) // the caller closes the session itself
        assertNull(ViewerMemory.takeParked("content://docs/1"))
    }

    @Test
    fun aViewerOfAnotherFileParksNothing() {
        ViewerMemory.opened("content://docs/2", "b.ifc")
        assertFalse(ViewerMemory.park(parked("content://docs/1")))
    }

    @Test
    fun onlyOneSessionIsParkedAtATime() {
        ViewerMemory.opened("content://docs/1", "a.ifc")
        assertTrue(ViewerMemory.park(parked("content://docs/1", 7L)))
        assertFalse(ViewerMemory.park(parked("content://docs/1", 8L)))
        assertEquals(7L, ViewerMemory.takeParked("content://docs/1")!!.session)
    }

    @Test
    fun aParkedSessionNobodyTakesIsReleased() {
        val released = ArrayList<Long>()
        ViewerMemory.releaser = { released.add(it.session) }
        ViewerMemory.opened("content://docs/1", "a.ifc")
        ViewerMemory.park(parked("content://docs/1", 7L))
        ViewerMemory.opened("content://docs/2", "b.ifc") // another file is opened: the parked one is let go
        assertEquals(listOf(7L), released)
        assertNull(ViewerMemory.takeParked("content://docs/1"))

        ViewerMemory.park(parked("content://docs/2", 9L))
        ViewerMemory.closedByUser() // the user opens a file on the main screen
        assertEquals(listOf(7L, 9L), released)
    }

    @Test
    fun aParkedSessionOfTheSameFileSurvivesAnotherStart() {
        val released = ArrayList<Long>()
        ViewerMemory.releaser = { released.add(it.session) }
        ViewerMemory.opened("content://docs/1", "a.ifc")
        ViewerMemory.park(parked("content://docs/1", 7L))
        ViewerMemory.opened("content://docs/1", "a.ifc") // the launcher start brings the same viewer back
        assertTrue(released.isEmpty())
        assertEquals(7L, ViewerMemory.takeParked("content://docs/1")!!.session)
    }
}
