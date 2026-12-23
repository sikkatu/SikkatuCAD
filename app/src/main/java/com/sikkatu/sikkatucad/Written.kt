// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * Whether a file of the person's has the open document as it is, so that nobody has to be asked about unsaved edits. This
 * outlives the process: the person chose a place for the file, Android took the app away under that question, and the
 * document came back from its copy ([Backups]) as another session, before the file was written or after it.
 */
class Written {
    private var state: PendingExport.Revision? = null
    private var before: PendingExport.Revision? = null
    private var now: PendingExport.Revision? = null

    /** The document that was in the state [before] when its copy was made is open again, in the state [now]. */
    fun cameBack(before: PendingExport.Revision, now: PendingExport.Revision) {
        this.before = before
        this.now = now
    }

    /** A file holds the document in this state. */
    fun to(state: PendingExport.Revision) {
        this.state = state
    }

    /** Whether any state of the document is in a file. */
    val any: Boolean get() = state != null

    /** Whether the state [shown], the one on the screen, is in a file. */
    fun holds(shown: PendingExport.Revision?): Boolean = shown != null && state.let { it != null && (it == shown || it == before && shown == now) }
}
