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

    private fun parked(uri: String, session: Long = 7L, filter: ViewFilter = ViewFilter()) =
        ViewerMemory.Parked(uri, session, "/cache/v.ifc", 3L, true, ViewerMemory.ViewState(null, "guid-1", 40, filter))

    private val a = "content://docs/1"
    private val b = "content://docs/2"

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
    fun aViewerThatTheSystemClosedLeavesItsSessionForTheOneThatComesBack() {
        ViewerMemory.opened(a, "house.ifc")
        val old = ViewerMemory.newOwner()
        val p = parked(a)
        ViewerMemory.publish(old, p)
        assertTrue(ViewerMemory.leave(a, old, 7L, keep = true)) // destroyed first: the session stays open
        assertNull(ViewerMemory.claim(b, ViewerMemory.newOwner())) // another file takes nothing
        val back = ViewerMemory.claim(a, ViewerMemory.newOwner())
        assertSame(p, back)
        assertEquals("guid-1", back!!.state.selectedGuid)
    }

    @Test
    fun theNewViewerMayStartBeforeTheOldOneIsDestroyed() {
        // The order that the system does not promise: the new viewer asks first, the old one is destroyed afterwards.
        ViewerMemory.opened(a, "house.ifc")
        val old = ViewerMemory.newOwner()
        val fresh = ViewerMemory.newOwner()
        ViewerMemory.publish(old, parked(a))
        val got = ViewerMemory.claim(a, fresh)
        assertEquals(7L, got!!.session)
        assertTrue("the old viewer must leave the session to its successor", ViewerMemory.leave(a, old, 7L, keep = true))
        // the successor goes out of sight and is destroyed: now it is parked for the next one
        ViewerMemory.publish(fresh, parked(a))
        assertTrue(ViewerMemory.leave(a, fresh, 7L, keep = true))
        assertEquals(7L, ViewerMemory.claim(a, ViewerMemory.newOwner())!!.session)
    }

    @Test
    fun aLateWordOfTheOldViewerDoesNotUndoWhatTheNewOneHolds() {
        ViewerMemory.opened(a, "house.ifc")
        val old = ViewerMemory.newOwner()
        val fresh = ViewerMemory.newOwner()
        ViewerMemory.publish(old, parked(a))
        ViewerMemory.claim(a, fresh)
        ViewerMemory.publish(fresh, parked(a, filter = ViewFilter(highlight = listOf("w1"))))
        ViewerMemory.publish(old, parked(a)) // the old viewer, late
        val after = ViewerMemory.claim(a, ViewerMemory.newOwner())!!
        assertEquals(listOf("w1"), after.state.filter.highlight)
    }

    @Test
    fun theHighlightComesBackWithTheView() {
        ViewerMemory.opened(a, "house.ifc")
        val o = ViewerMemory.newOwner()
        ViewerMemory.publish(o, parked(a, filter = ViewFilter(highlight = listOf("w1", "w2"), isolate = listOf("w3"))))
        ViewerMemory.leave(a, o, 7L, keep = true)
        val f = ViewerMemory.claim(a, ViewerMemory.newOwner())!!.state.filter
        assertEquals(listOf("w1", "w2"), f.highlight)
        assertEquals(listOf("w3"), f.isolate)
        assertFalse(f.isEmpty)
    }

    @Test
    fun aViewerTheUserLeftKeepsNothing() {
        ViewerMemory.opened(a, "house.ifc")
        val o = ViewerMemory.newOwner()
        ViewerMemory.publish(o, parked(a))
        ViewerMemory.closedByUser() // "Back": the viewer closes its own session when it is destroyed
        assertFalse(ViewerMemory.leave(a, o, 7L, keep = false))
        assertNull(ViewerMemory.claim(a, ViewerMemory.newOwner()))
    }

    @Test
    fun noOneIsComingWhenTheViewerIsLeftForAnotherFile() {
        ViewerMemory.opened(a, "a.ifc")
        val o = ViewerMemory.newOwner()
        ViewerMemory.publish(o, parked(a))
        ViewerMemory.opened(b, "b.ifc")
        assertFalse(ViewerMemory.leave(a, o, 7L, keep = true))
        assertNull(ViewerMemory.claim(a, ViewerMemory.newOwner()))
    }

    @Test
    fun aViewerThatWasNotToldOfKeepsNothingEither() {
        ViewerMemory.opened(a, "a.ifc")
        val o = ViewerMemory.newOwner()
        ViewerMemory.publish(o, parked(a))
        assertFalse(ViewerMemory.leave(a, o, 99L, keep = true)) // another session: not this one to keep
        ViewerMemory.opened(a, "a.ifc")
        assertFalse(ViewerMemory.leave(a, o, 7L, keep = false)) // the user left: nobody is coming
        assertNull(ViewerMemory.claim(a, ViewerMemory.newOwner()))
    }

    @Test
    fun aViewerOfAnotherFileTellsNothing() {
        ViewerMemory.opened(b, "b.ifc")
        ViewerMemory.publish(ViewerMemory.newOwner(), parked(a))
        assertNull(ViewerMemory.claim(a, ViewerMemory.newOwner()))
    }

    @Test
    fun aSessionNobodyClaimsIsReleased() {
        val released = ArrayList<Long>()
        ViewerMemory.releaser = { released.add(it.session) }
        ViewerMemory.opened(a, "a.ifc")
        val o = ViewerMemory.newOwner()
        ViewerMemory.publish(o, parked(a, 7L))
        ViewerMemory.leave(a, o, 7L, keep = true) // parked
        ViewerMemory.opened(b, "b.ifc") // another file is opened: the parked one is let go
        assertEquals(listOf(7L), released)
        assertNull(ViewerMemory.claim(a, ViewerMemory.newOwner()))

        val o2 = ViewerMemory.newOwner()
        ViewerMemory.publish(o2, parked(b, 9L))
        ViewerMemory.leave(b, o2, 9L, keep = true)
        ViewerMemory.closedByUser() // the user opens a file on the main screen
        assertEquals(listOf(7L, 9L), released)
    }

    @Test
    fun aSessionThatAViewerStillOwnsIsNotReleasedFromUnderIt() {
        val released = ArrayList<Long>()
        ViewerMemory.releaser = { released.add(it.session) }
        ViewerMemory.opened(a, "a.ifc")
        val o = ViewerMemory.newOwner()
        ViewerMemory.publish(o, parked(a, 7L))
        ViewerMemory.closedByUser() // the viewer is alive and closes its own session
        assertTrue(released.isEmpty())
    }

    @Test
    fun aRecordOfTheSameFileSurvivesAnotherStart() {
        val released = ArrayList<Long>()
        ViewerMemory.releaser = { released.add(it.session) }
        ViewerMemory.opened(a, "a.ifc")
        val o = ViewerMemory.newOwner()
        ViewerMemory.publish(o, parked(a, 7L))
        ViewerMemory.leave(a, o, 7L, keep = true)
        ViewerMemory.opened(a, "a.ifc") // the launcher start brings the same viewer back
        assertTrue(released.isEmpty())
        assertEquals(7L, ViewerMemory.claim(a, ViewerMemory.newOwner())!!.session)
    }
}
