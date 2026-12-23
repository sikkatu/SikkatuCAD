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
 * The session of a viewer, with the edits that were not saved yet, the camera, the selection, the section and the
 * highlight, is [publish]ed here while the viewer is on, so that it is there whichever comes first: the viewer that
 * the system closes, or the viewer that comes back in its place (the system does not say which is first, and a new
 * viewer that found nothing opened the file again and showed the model without the edits). The new viewer [claim]s the
 * record and becomes its owner; the old one, when it is destroyed, asks [leave] and finds that the session is no longer
 * its own. A record that nobody claims (the user opens another file, or leaves) is handed to [releaser].
 *
 * Lives in the process only (a plain object): after the system kills the process there is nothing to bring
 * back, and the system restores the viewer by itself with its own intent, so a crash can never loop.
 * Pure Kotlin (the Uri is kept as text), unit-tested on the JVM.
 */
object ViewerMemory {

    class Entry(val uri: String, val title: String)

    /**
     * What the viewer shows apart from the model: the camera (null: the start view), the selected element, the section
     * and the highlight / isolation that `show` asked for (kept, so that a viewer that comes back is not the whole house).
     */
    class ViewState(
        val pose: CameraPose?,
        val selectedGuid: String?,
        val sectionProgress: Int,
        val filter: ViewFilter = ViewFilter(),
        /** What is hidden, coloured and cut ([Look.encode]). */
        val look: String? = null,
    )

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
        /** The exchange file with these edits as the viewer read or saved it last: "Save" goes on in that file. */
        val known: ExchangeInbox.Known? = null,
        /** A version of the file that the person chose to keep working beside. */
        val ignoredSha: String? = null,
        /** The translations typed so far. */
        val texts: TextTranslations = TextTranslations(),
    )

    /** The record of one file: what a viewer told, and which viewer owns the session now (0: none, it is parked). */
    private class Record(var p: Parked, var owner: Int)

    private var current: Entry? = null
    private var record: Record? = null
    private var tokens = 0

    /** What closes a session nobody takes any more; set by the viewer (the core is Android code). */
    @Volatile
    var releaser: (Parked) -> Unit = {}

    /** A token that tells one viewer from another (the activity object is Android, this file is not). */
    @Synchronized
    fun newOwner(): Int = ++tokens

    /** The viewer was started for this file. A record kept for another file is let go. */
    fun opened(uri: String, title: String) {
        val drop: Parked?
        synchronized(this) {
            current = Entry(uri, title)
            val r = record
            drop = if (r != null && r.p.uri != uri) r.p.takeIf { r.owner == 0 } else null
            if (r != null && r.p.uri != uri) record = null
        }
        drop?.let(releaser)
    }

    /** The user left the viewer ("Back", the arrow of the viewer), or opened another file. */
    fun closedByUser() {
        val drop: Parked?
        synchronized(this) {
            current = null
            val r = record
            drop = r?.p?.takeIf { r.owner == 0 }
            record = null
        }
        drop?.let(releaser)
    }

    /** What to bring back for a start of the main screen: only a start by the launcher qualifies. */
    @Synchronized
    fun toReopen(launcherStart: Boolean): Entry? = if (launcherStart) current else null

    /**
     * The viewer [owner] tells what a viewer that takes its place would need. Called whenever the viewer goes out of
     * sight (pause, stop) and when it is destroyed. A record that another viewer has claimed is not overwritten: a late
     * word of the old viewer must not undo what the new one holds.
     */
    @Synchronized
    fun publish(owner: Int, p: Parked) {
        if (current?.uri != p.uri) return
        val r = record
        when {
            r == null || r.p.uri != p.uri -> record = Record(p, owner)
            r.owner == owner || r.owner == 0 -> {
                r.p = p
                r.owner = owner
            }
        }
    }

    /**
     * A viewer starts for [uri]: the record of that file, if there is one, is its now (null: nothing is kept, it opens the
     * file). The old viewer may still be alive: it finds out when it is destroyed ([leave]).
     */
    @Synchronized
    fun claim(uri: String, owner: Int): Parked? {
        val r = record?.takeIf { it.p.uri == uri } ?: return null
        r.owner = owner
        return r.p
    }

    /**
     * The viewer [owner], whose session is [session], is destroyed. `true`: the session stays open (a new viewer owns it,
     * or it is parked for one that is coming), the caller must not close it. `false`: the caller closes it. [keep] is false
     * when the user left, so nobody is coming.
     */
    @Synchronized
    fun leave(uri: String, owner: Int, session: Long, keep: Boolean): Boolean {
        val r = record?.takeIf { it.p.uri == uri && it.p.session == session } ?: return false
        if (r.owner != owner && r.owner != 0) return true // the new viewer took it over
        if (!keep || current?.uri != uri) {
            record = null
            return false
        }
        r.owner = 0
        return true
    }
}
