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
 * Lives in the process only (a plain object): after the system kills the process there is nothing to bring
 * back, and the system restores the viewer by itself with its own intent, so a crash can never loop.
 * Pure Kotlin (the Uri is kept as text), unit-tested on the JVM.
 */
object ViewerMemory {

    class Entry(val uri: String, val title: String)

    private var current: Entry? = null

    /** The viewer was started for this file. */
    @Synchronized
    fun opened(uri: String, title: String) {
        current = Entry(uri, title)
    }

    /** The user left the viewer ("Back", the arrow of the viewer), or opened another file. */
    @Synchronized
    fun closedByUser() {
        current = null
    }

    /** What to bring back for a start of the main screen: only a start by the launcher qualifies. */
    @Synchronized
    fun toReopen(launcherStart: Boolean): Entry? = if (launcherStart) current else null
}
