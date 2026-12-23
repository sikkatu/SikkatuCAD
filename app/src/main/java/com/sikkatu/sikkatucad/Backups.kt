// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.net.Uri
import android.os.SystemClock
import java.io.File
import java.security.MessageDigest
import org.json.JSONObject

/**
 * Android takes an app out of memory when it is out of sight and the memory is needed, without a word. Edits that no file has
 * yet went with it. So a copy of the drawing or the model with its edits lies in the app's own folder from a few seconds
 * after the last edit until the edits are saved or given up, and the app offers it when it is started again.
 *
 * Files that the app made itself need none: every edit is written into them at once.
 */
object Backups {
    /** The copy of one document. */
    class Copy(
        val uri: Uri,
        val name: String,
        val at: Long,
        /** What the state of the document was called in the process that made the copy. */
        val was: PendingExport.Revision,
        private val file: File,
        private val state: JSONObject,
    ) {
        val isModel: Boolean get() = state.optString("format") == "ifc"
        val isDwg: Boolean get() = state.optString("format") == "dwg"

        /** Opens the copy as the session it was taken from: unsaved, with its source; the steps of undo are gone. Blocks. */
        fun open(): Result<Long> = CadBridge.newForScreen(JSONObject().put("op", "open_backup").put("path", file.absolutePath).put("state", state))
    }

    /**
     * So long the person has to pause before a copy is written, and longer for a large file: a copy of 27 MB after every line
     * would keep the tablet writing all day. When the app goes out of sight nothing waits ([Keeper.hurry]).
     */
    private const val QUIET_MS = 3000L
    private const val LONGEST_QUIET_MS = 60_000L

    /** How long the last copy took to write. */
    @Volatile private var took = 0L

    internal fun quiet(took: Long): Long = (QUIET_MS + 20 * took).coerceAtMost(LONGEST_QUIET_MS)

    private const val ABOUT = "about.json"

    private fun directory(context: Context): File = File(context.noBackupFilesDir, "unsaved")

    private fun folderOf(context: Context, uri: String): File =
        File(directory(context), MessageDigest.getInstance("SHA-256").digest(uri.toByteArray()).take(16).joinToString("") { "%02x".format(it) })

    private fun key(uri: String) = "copy:$uri"

    /** The document [uri] has an edit that no file has: [session] is written down as soon as there is time for it. */
    fun keep(context: Context, uri: String, name: String, session: Long) {
        val app = context.applicationContext
        Keeper.write(key(uri), quiet(took)) { write(app, uri, name, session) }
    }

    private fun write(context: Context, uri: String, name: String, session: Long) {
        val folder = folderOf(context, uri).apply { mkdirs() }
        val at = System.currentTimeMillis()
        val file = File(folder, "$at.copy")
        val began = SystemClock.elapsedRealtime()
        val reply = CadBridge.call(session, JSONObject().put("op", "backup").put("path", file.absolutePath)).getOrNull()
        took = SystemClock.elapsedRealtime() - began
        if (reply == null) { // the session is closed, or there is no room: the copy before this one stays
            file.delete()
            return
        }
        // the new copy is there only with the name of its file in ABOUT, which changes in one step: whenever the app is
        // taken away, one of the two is whole
        val about = JSONObject().put("uri", uri).put("name", name).put("at", at).put("file", file.name)
            .put("session", session).put("rev", reply.getLong("rev")).put("state", reply.getJSONObject("state"))
        val fresh = File(folder, "$ABOUT.partial")
        fresh.writeText(about.toString())
        if (!fresh.renameTo(File(folder, ABOUT))) return
        folder.listFiles()?.filter { it.name != ABOUT && it.name != file.name }?.forEach { it.delete() }
    }

    /** The edits of [uri] are in a file by now, or the person gave them up. */
    fun drop(context: Context, uri: String) {
        val folder = folderOf(context.applicationContext, uri)
        Keeper.drop(key(uri))
        Keeper.after { folder.deleteRecursively() }
    }

    /** The copy of [uri], if there is one. */
    fun of(context: Context, uri: String): Copy? = read(folderOf(context, uri))

    /** All of them, the newest first. */
    fun all(context: Context): List<Copy> = directory(context).listFiles().orEmpty().mapNotNull { read(it) }.sortedByDescending { it.at }

    private fun read(folder: File): Copy? = runCatching {
        val about = JSONObject(File(folder, ABOUT).readText())
        val file = File(folder, about.getString("file"))
        val was = PendingExport.Revision(about.getLong("session"), about.getLong("rev"))
        Copy(Uri.parse(about.getString("uri")), about.getString("name"), about.getLong("at"), was, file, about.getJSONObject("state")).takeIf { file.isFile }
    }.getOrNull()
}
