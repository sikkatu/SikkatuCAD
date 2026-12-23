// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.util.concurrent.CountDownLatch
import java.util.concurrent.ScheduledFuture
import java.util.concurrent.ScheduledThreadPoolExecutor
import java.util.concurrent.TimeUnit

/**
 * Writes drawings and models down while the person goes on with them: a large one takes seconds, and the next edit used to
 * wait for the file of the one before. One thread, one file at a time. Of several writes under the same key that wait
 * only the last is made: it holds all the edits of the others.
 *
 * Whoever reads such a file or closes the document waits with [finish] or comes behind the writers with [after].
 */
object Keeper {
    private class Job(val write: () -> Unit) {
        var at: ScheduledFuture<*>? = null
    }

    private val thread = ScheduledThreadPoolExecutor(1) { r -> Thread(r, "sikkatu-keeper").apply { isDaemon = true } }

    /** What has not begun yet, by its key. */
    private val waiting = LinkedHashMap<String, Job>()

    /** [write] is made after [quietMs] milliseconds without another one under the same [key]. */
    fun write(key: String, quietMs: Long = 0, write: () -> Unit) {
        val job = Job(write)
        synchronized(waiting) {
            waiting.put(key, job)?.at?.cancel(false)
            job.at = thread.schedule({ run(key, job) }, quietMs, TimeUnit.MILLISECONDS)
        }
    }

    private fun run(key: String, job: Job) {
        synchronized(waiting) {
            if (waiting[key] !== job) return // another one came, or it is not wanted any more
            waiting.remove(key)
        }
        runCatching(job.write)
    }

    /** What waits under [key] is not written. */
    fun drop(key: String) {
        synchronized(waiting) { waiting.remove(key)?.at?.cancel(false) }
    }

    /** Nobody knows how long the app has left: what waits for quiet is written now. */
    fun hurry() = synchronized(waiting) {
        for ((key, job) in waiting.toMap()) if (job.at?.cancel(false) == true) job.at = thread.schedule({ run(key, job) }, 0, TimeUnit.MILLISECONDS)
    }

    /** [what] is done behind everything that was asked for without quiet. */
    fun after(what: () -> Unit) {
        thread.schedule({ runCatching(what) }, 0, TimeUnit.MILLISECONDS)
    }

    /** Waits until everything that was asked for without quiet is written. Not for the UI thread. */
    fun finish() {
        val done = CountDownLatch(1)
        after { done.countDown() }
        done.await()
    }
}
