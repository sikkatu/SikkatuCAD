// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.net.Uri
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * The drawing that is open on the main screen and what belongs to it: its session in the core, where the edits live,
 * whether there are edits that no file has, the layers the person switched, the translations typed so far.
 *
 * It lives as long as the process, not as long as the screen. Android makes a screen anew when the language or the size
 * of the letters changes, and may take away one that is out of sight; the session was closed with it, and the edits were
 * gone without a word. Now the next screen finds the drawing here and goes on with it. The main screen is `singleTask`,
 * so there is one drawing at a time.
 *
 * For the UI thread, except the fields marked volatile, which the worker reads too.
 */
object OpenDrawing {
    /** The screen that holds the drawing now: a finished one that is destroyed late must not close it for the next one. */
    var owner = 0
        private set

    /** The file; null when nothing is open. */
    var uri: Uri? = null
    var fileName: String? = null
    var parsed: ParsedCadFile? = null

    /** What the canvas shows: the model of the drawing (a paper sheet is only looked at). */
    var document: DxfDocument? = null

    @Volatile var session: Long? = null
    var editor: DrawingEditor? = null

    /** Changed here (or by an agent) and not yet written to a file the user chose. */
    var dirty = false

    /** The `rev` this screen shows; written by the worker thread, read by the poll. */
    @Volatile var lastRev = 0L

    /** The hash of a version of the file that the person chose to keep working beside ("keep mine"): not asked about again. */
    @Volatile var ignoredSha: String? = null

    /** The exchange file with these edits as the screen read or saved it last (see [ExchangeInbox.saveName]). */
    var known: ExchangeInbox.Known? = null

    val layers = LayerVisibility()

    /** The layer the person chose for new objects; it stays for the next shapes of this drawing. */
    var drawLayer: String? = null

    /** The storey the sketch tools draw on. */
    var sketchStorey = 1

    var translationItems: List<CadBridge.TextItem> = emptyList()

    /** id -> lang -> translated text */
    val translations = linkedMapOf<String, MutableMap<String, String>>()

    /** Language tags shown as columns; user-chosen, editable. */
    val translationLangs = linkedSetOf("en", "th")

    /** The file that was closed last: the home screen offers it. */
    var lastUri: Uri? = null

    /** A file for "Save as" that waits for the person to choose its place. */
    var export: PendingExport? = null

    /** The place of the sheet on a screen that is gone, for the canvas of the next one. */
    var view: DxfCanvasView.SheetView? = null

    /** A file that a screen was bringing in or reading when it went: the next one opens it. */
    var next: Uri? = null

    /**
     * The one thread that works for the main screen, whichever screen that is: what the old one asked for (an own drawing
     * written back, a session closed) is done before what the new one asks.
     */
    val worker: ExecutorService = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-drawing").apply { isDaemon = true } }

    /** A screen takes the drawing over; the number is its name as the [owner]. */
    fun take(): Int = ++owner

    /** Closes a session behind everything that the worker, and the writer of its file, still have to do with it. */
    fun closeSession(id: Long) = worker.execute { Keeper.after { CadBridge.close(id) } }

    /** The document that [Backups] has a copy of, or is about to write one of; null when its edits are safe or none. */
    private var copied: Pair<Context, String>? = null

    /** The drawing has an edit that no file has: a copy of it is kept for the case that Android takes the app away. */
    fun keepCopy(context: Context) {
        val uri = uri?.toString() ?: return
        copied = context.applicationContext to uri
        Backups.keep(context, uri, fileName.orEmpty(), session ?: return)
    }

    /** The edits are in a file by now, or the person gave them up. */
    fun dropCopy() {
        copied?.let { (context, uri) -> Backups.drop(context, uri) }
        copied = null
    }

    /** The person left the app: the drawing is closed, and nothing of it waits for a next screen. */
    fun close() {
        // edits that nobody was asked about (the app was wiped off the list of open ones) are offered at the next start
        if (dirty) Keeper.hurry() else dropCopy()
        copied = null
        session?.let { closeSession(it) }
        export?.discard()
        uri = null
        fileName = null
        parsed = null
        document = null
        session = null
        editor = null
        dirty = false
        lastRev = 0L
        ignoredSha = null
        known = null
        layers.reset(emptyList())
        drawLayer = null
        sketchStorey = 1
        translationItems = emptyList()
        translations.clear()
        lastUri = null
        export = null
        view = null
        next = null
    }
}
