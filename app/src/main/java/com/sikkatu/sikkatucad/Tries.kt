// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * When to read a document once more that could not be read: there was no memory for it, say. A screen looks every second, and
 * a large file is read for seconds, so the tries come after one look, then two, four, up to [LONGEST]: the person works in between.
 */
class Tries {
    private var failed = 0
    private var rest = 0

    /** Whether this look tries. */
    fun now(): Boolean = if (rest > 0) { rest--; false } else true

    fun done(ok: Boolean) {
        if (ok) failed = 0 else rest = minOf(1 shl minOf(failed++, 30), LONGEST)
    }

    /** There is something new to read: it need not fail as the last one did. */
    fun anew() {
        rest = 0
    }

    companion object {
        const val LONGEST = 64
    }
}
