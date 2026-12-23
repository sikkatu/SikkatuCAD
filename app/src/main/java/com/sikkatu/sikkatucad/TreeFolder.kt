// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * The folder that the person opened to the app ("Files", "All files"). The files belong to another program (the system's
 * files, a cloud), which answers when it likes: nothing here is for the UI thread.
 */
object TreeFolder {
    class Item(val uri: Uri, val name: String, val isFolder: Boolean)

    /** A reading or a search; [stop] breaks it off. */
    class Task {
        @Volatile var stop = false
    }

    /** Reads folders. The drawing has a thread of its own, so a search through a large folder holds no edit up. */
    val thread: ExecutorService = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-files").apply { isDaemon = true } }

    /** How a folder is read; a test puts a folder of its own here. */
    internal var reader: (Context, Uri) -> List<Item> = ::read

    /** What lies in [folder] (the tree itself, or a folder of it): the folders first, by name. */
    fun list(context: Context, folder: Uri): List<Item> =
        reader(context, folder).sortedWith(compareBy<Item> { !it.isFolder }.thenBy(String.CASE_INSENSITIVE_ORDER) { it.name })

    /** The files under [folder] whose names [wanted] takes, as far as [task] lets it go. A folder that cannot be read is passed over. */
    fun search(context: Context, folder: Uri, task: Task, wanted: (String) -> Boolean): List<Item> {
        val found = ArrayList<Item>()
        val todo = ArrayDeque(listOf(folder))
        while (!task.stop) {
            val next = todo.removeFirstOrNull() ?: break
            val items = runCatching { list(context, next) }.getOrDefault(emptyList())
            for (item in items) if (item.isFolder) todo += item.uri else if (wanted(item.name)) found += item
        }
        return found
    }

    /** One question for a whole folder: asked file by file, a folder of a thousand took thousands of them. */
    private fun read(context: Context, folder: Uri): List<Item> {
        val id = if (DocumentsContract.isDocumentUri(context, folder)) DocumentsContract.getDocumentId(folder) else DocumentsContract.getTreeDocumentId(folder)
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(folder, id)
        val columns = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID, DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_MIME_TYPE,
        )
        val cursor = context.contentResolver.query(children, columns, null, null, null) ?: error("no answer: $folder")
        return cursor.use { c ->
            buildList {
                while (c.moveToNext()) {
                    val uri = DocumentsContract.buildDocumentUriUsingTree(folder, c.getString(0))
                    add(Item(uri, c.getString(1).orEmpty(), c.getString(2) == DocumentsContract.Document.MIME_TYPE_DIR))
                }
            }
        }
    }
}
