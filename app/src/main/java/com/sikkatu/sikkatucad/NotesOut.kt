// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Context
import android.content.Intent
import androidx.appcompat.app.AlertDialog
import androidx.core.content.FileProvider
import java.io.File
import java.util.concurrent.Executor

/**
 * The notes of a drawing or of a model on their way to another program: which BCF it reads, and whether the file goes to
 * a program at once or is saved. The version that was chosen last is offered first.
 */
object NotesOut {
    private val versions = listOf("2.1", "3.0")

    private fun prefs(c: Context) = c.applicationContext.getSharedPreferences("notes", Context.MODE_PRIVATE)

    /** [save] gets the finished file and its name, [failed] what went wrong. */
    fun ask(c: Activity, worker: Executor, book: NoteBook, save: (PendingExport, String) -> Unit, failed: (Throwable) -> Unit) {
        var chosen = versions.indexOf(prefs(c).getString("bcf", null)).coerceAtLeast(0)
        val name = "${book.file.nameWithoutExtension}.bcf"
        fun make(to: () -> File, then: (File) -> Unit) {
            prefs(c).edit().putString("bcf", versions[chosen]).apply()
            worker.execute {
                val done = runCatching { to().also { book.copy(it, versions[chosen]).getOrThrow() } }
                c.runOnUiThread { if (!c.isDestroyed) done.onSuccess(then).onFailure(failed) }
            }
        }
        AlertDialog.Builder(c)
            .setTitle(R.string.nt_share)
            .setSingleChoiceItems(CadUi.dialogChoices(c, listOf(c.getString(R.string.nt_bcf_21), c.getString(R.string.nt_bcf_30))), chosen) { _, i -> chosen = i }
            .setPositiveButton(R.string.nt_send) { _, _ -> make({ File(File(c.cacheDir, "share").apply { mkdirs() }, name) }) { send(c, it) } }
            .setNeutralButton(R.string.nt_save_file) { _, _ -> make({ PendingExport.file(c, name) }) { save(PendingExport(it), name) } }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun send(c: Activity, file: File) {
        val send = Intent(Intent.ACTION_SEND).setType("application/octet-stream")
            .putExtra(Intent.EXTRA_STREAM, FileProvider.getUriForFile(c, "${c.packageName}.fileprovider", file))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        c.startActivity(Intent.createChooser(send, c.getString(R.string.nt_share)))
    }
}
