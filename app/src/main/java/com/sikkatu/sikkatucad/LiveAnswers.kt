// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.os.Handler
import android.os.Looper
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger

/**
 * What a finger on the sheet asks the core: the point that it is drawn to, the numbers of a measurement. The core may be at
 * work for somebody else, so the screen never waits for it: a thread of its own does, and the answers come to the screen in
 * the order of the questions. While a finger moves only its last place matters, and the questions about the places before
 * are dropped.
 */
class LiveAnswers {
    /** One touch, from the finger down to the finger up. */
    class Stroke {
        /** The touch came to nothing (a second finger came, the tool was put away): its answers are not wanted any more. */
        @Volatile var over = false
    }

    private val main = Handler(Looper.getMainLooper())
    private val newest = AtomicInteger()

    /**
     * [what] is asked on the thread, [then] gets the answer on the screen, unless the [stroke] is over by then. A
     * [passing] question gives way to the next one of its kind.
     */
    fun <T> ask(stroke: Stroke, passing: Boolean, what: () -> T, then: (T) -> Unit) {
        val number = if (passing) newest.incrementAndGet() else 0
        THREAD.execute {
            if (stroke.over || (passing && number != newest.get())) return@execute
            val answer = what()
            main.post { if (!stroke.over) then(answer) }
        }
    }

    private companion object {
        val THREAD: ExecutorService = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-touch").apply { isDaemon = true } }
    }
}
