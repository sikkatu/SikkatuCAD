// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * Which file the user has open in the 3D viewer, for as long as he has not left it himself.
 *
 * Why: [MainActivity] is `singleTask`. When the launcher (the tablet taskbar included) starts it again, the
 * system closes every activity above it, the viewer too, and the user finds the empty main screen. The
 * viewer cannot tell that from the user pressing "Back", so the user's own exits call [closedByUser] and
 * [MainActivity.onNewIntent] asks [toReopen] whether the viewer has to come back.
 *
 * The viewer that the system closes this way does not close its session: it [park]s it, with the camera, the
 * selection and the section, and the viewer that comes back [takeParked]s all of it again, so the edits that were
 * not saved yet, the selected element and the view are still there. A parked session that nobody takes (the user
 * opens another file, or leaves) is handed to [releaser].
 *
 * Lives in the process only (a plain object): after the system kills the process there is nothing to bring
 * back, and the system restores the viewer by itself with its own intent, so a crash can never loop.
 * Pure Kotlin (the Uri is kept as text), unit-tested on the JVM.
 */
object ViewerMemory {

    class Entry(val uri: String, val title: String)

    /** What the viewer shows apart from the model: the camera (null: the start view), the selected element and the section. */
    class ViewState(val pose: CameraPose?, val selectedGuid: String?, val sectionProgress: Int)

    /** A session that outlives its viewer: the model with its edits stays open in the core. */
    class Parked(
        val uri: String,
        val session: Long,
        val tempPath: String?,
        /** The last revision of the session this viewer has seen (a change by an agent shows when it moves). */
        val rev: Long,
        /** The model has changes that were not written to a file the user chose. */
        val dirty: Boolean,
        val state: ViewState,
    )

    private var current: Entry? = null
    private var parked: Parked? = null

    /** What closes a session nobody takes any more; set by the viewer (the core is Android code). */
    @Volatile
    var releaser: (Parked) -> Unit = {}

    /** The viewer was started for this file. A session parked for another file is let go. */
    fun opened(uri: String, title: String) {
        val drop: Parked?
        synchronized(this) {
            current = Entry(uri, title)
            drop = parked?.takeIf { it.uri != uri }
            if (drop != null) parked = null
        }
        drop?.let(releaser)
    }

    /** The user left the viewer ("Back", the arrow of the viewer), or opened another file. */
    fun closedByUser() {
        val drop: Parked?
        synchronized(this) {
            current = null
            drop = parked
            parked = null
        }
        drop?.let(releaser)
    }

    /** What to bring back for a start of the main screen: only a start by the launcher qualifies. */
    @Synchronized
    fun toReopen(launcherStart: Boolean): Entry? = if (launcherStart) current else null

    /**
     * The viewer of [p] was closed by the system, not by the user: keep its session for the viewer that comes back.
     * `false`: nobody will come back for it (the user left, or this is another file), the caller closes the session.
     */
    @Synchronized
    fun park(p: Parked): Boolean {
        if (current?.uri != p.uri || parked != null) return false
        parked = p
        return true
    }

    /** The session parked for [uri], if there is one; it belongs to the caller from now on. */
    @Synchronized
    fun takeParked(uri: String): Parked? {
        val p = parked?.takeIf { it.uri == uri } ?: return null
        parked = null
        return p
    }
}
