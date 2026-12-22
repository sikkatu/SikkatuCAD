// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import java.io.File
import java.io.IOException

/**
 * A finished file that waits for the person to say where it goes. The system's "Save as" screen is on top meanwhile, and
 * under it this screen may be made anew, or the whole app taken out of memory. So the bytes lie in a [file] of the app and
 * not in the memory of the screen, the screen writes down [encode] in its saved state, and whichever screen gets the
 * answer copies the file. (Bytes held in memory were lost with the screen, and the file the person had named stayed
 * empty or got the drawing without the edits.)
 *
 * [holds] says which state of the open drawing or model the file is: written, that state is saved, and a change made
 * meanwhile is not. Null for anything that is not the document itself: a picture, a translated copy, a table.
 */
class PendingExport(val file: File, val holds: Revision? = null) {

    /** A state of an open document: its session in the core and the `rev`. */
    data class Revision(val session: Long, val rev: Long)

    fun encode(): String = "${holds?.let { "${it.session}:${it.rev}" } ?: "-"}|${file.path}"

    /** Copies the file into [target], the document that the person made or chose. */
    fun writeTo(context: Context, target: Uri) {
        val resolver = context.contentResolver
        // "wt": what was in a longer file does not stay behind the new end; a provider that does not know the mode gets "w"
        val out = runCatching { resolver.openOutputStream(target, "wt") }.getOrNull()
            ?: resolver.openOutputStream(target)
            ?: throw IOException(context.getString(R.string.s0038))
        out.use { o -> file.inputStream().use { it.copyTo(o) } }
    }

    /** The answer came: the file has done its work. */
    fun discard() {
        file.delete()
    }

    companion object {
        fun decode(text: String?): PendingExport? {
            val (state, path) = text?.split('|', limit = 2)?.takeIf { it.size == 2 } ?: return null
            val file = File(path).takeIf { it.isFile } ?: return null
            val (session, rev) = state.split(':').map { it.toLongOrNull() }.takeIf { it.size == 2 } ?: listOf(null, null)
            return PendingExport(file, if (session != null && rev != null) Revision(session, rev) else null)
        }

        private fun directory(context: Context): File = File(context.noBackupFilesDir, "export")

        /**
         * Where a file for "Save as" is written: [name] in a directory of the app's own. Not the cache: the system may empty
         * that while the person looks for a folder.
         */
        fun file(context: Context, name: String): File = File(directory(context).apply { mkdirs() }, name)

        /** Nothing waits any more: the files that a screen left (their names begin with [prefix]) go. */
        fun clean(context: Context, prefix: String) {
            directory(context).listFiles()?.filter { it.name.startsWith(prefix) }?.forEach { it.delete() }
        }

        /** Takes away the empty document that "Save as" made for a file that is not there. */
        fun removeEmpty(context: Context, target: Uri) {
            runCatching { DocumentsContract.deleteDocument(context.contentResolver, target) }
        }
    }
}
