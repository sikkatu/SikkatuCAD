// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The writer of files, and the two small helpers of the screens that go with it. */
class KeeperTest {
    private val done: MutableList<String> = Collections.synchronizedList(ArrayList())

    /** Something large is being written until this goes. */
    private val large = CountDownLatch(1)

    private fun writeLarge() {
        val began = CountDownLatch(1)
        Keeper.write("large") {
            began.countDown()
            large.await(10, TimeUnit.SECONDS)
            done += "large"
        }
        assertTrue(began.await(10, TimeUnit.SECONDS))
    }

    @Test
    fun ofTheWritesThatWaitOnlyTheLastIsMade() {
        writeLarge()
        for (i in 1..5) Keeper.write("house") { done += "house $i" }
        Keeper.write("garage") { done += "garage" }
        large.countDown()
        Keeper.finish()
        assertEquals(listOf("large", "house 5", "garage"), done.toList())
    }

    @Test
    fun aDocumentIsClosedBehindItsFile() {
        writeLarge()
        Keeper.write("house") { done += "house" }
        Keeper.after { done += "closed" }
        large.countDown()
        Keeper.finish()
        assertEquals(listOf("large", "house", "closed"), done.toList())
    }

    @Test
    fun whatWaitsForQuietIsWrittenWhenTheAppHurries() {
        Keeper.write("copy", 60_000) { done += "copy 1" }
        Keeper.write("copy", 60_000) { done += "copy 2" }
        Keeper.finish()
        assertEquals("the person goes on: nothing yet", emptyList<String>(), done.toList())
        Keeper.hurry()
        Keeper.after { done += "closed" }
        Keeper.finish()
        assertEquals(listOf("copy 2", "closed"), done.toList())
    }

    @Test
    fun whatNobodyWantsIsNotWritten() {
        Keeper.write("copy", 60_000) { done += "copy" }
        Keeper.drop("copy")
        Keeper.hurry()
        Keeper.finish()
        assertEquals(emptyList<String>(), done.toList())
    }

    @Test
    fun aWriteThatFailsStopsNothing() {
        Keeper.write("house") { error("no room") }
        Keeper.write("garage") { done += "garage" }
        Keeper.finish()
        assertEquals(listOf("garage"), done.toList())
    }

    @Test
    fun aReadingThatFailsIsTriedAgainLessAndLessOften() {
        val tries = Tries()
        val looks = StringBuilder()
        repeat(20) {
            val now = tries.now()
            looks.append(if (now) '!' else '.')
            if (now) tries.done(false)
        }
        assertEquals("!.!..!....!........!", looks.toString())
        tries.anew()
        assertTrue("there is something new to read", tries.now())
        tries.done(true)
        assertTrue(tries.now())
        repeat(100) { tries.done(false) }
        repeat(Tries.LONGEST) { assertFalse(tries.now()) }
        assertTrue(tries.now())
    }

    @Test
    fun aFileHoldsTheDocumentThatCameBackFromItsCopy() {
        fun state(session: Long, rev: Long) = PendingExport.Revision(session, rev)
        val written = Written()
        assertFalse(written.any)
        assertFalse(written.holds(state(1, 5)))
        written.to(state(1, 5))
        assertTrue(written.holds(state(1, 5)))
        assertFalse("changed since", written.holds(state(1, 6)))
        assertFalse("another document", written.holds(state(2, 5)))
        assertFalse(written.holds(null))

        // the process went away, the document came back as session 2
        written.cameBack(before = state(1, 5), now = state(2, 5))
        assertTrue(written.holds(state(2, 5)))
        assertFalse("changed since", written.holds(state(2, 6)))
        val late = Written()
        late.cameBack(before = state(1, 4), now = state(2, 4))
        late.to(state(1, 5))
        assertFalse("the copy was older than the file", late.holds(state(2, 4)))
    }
}
