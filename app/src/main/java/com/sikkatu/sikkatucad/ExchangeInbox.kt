// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import java.io.File

/** What is new about a file of an exchange folder since the person opened it (ТЗ 2, С4.2). */
enum class InboxMark { NONE, NEW, UPDATED }

/** One openable file of a folder. [name] is how the API names it, `FOLDER/NAME`. */
data class InboxFile(
    val name: String,
    val shortName: String,
    val bytes: Long,
    val mtimeMs: Long,
    val mark: InboxMark,
    /** An outside program asked to show this file (`show`) while the screen was not on. */
    val asked: Boolean,
)

data class InboxFolder(
    val name: String,
    /** The `title` of `folder.json`, else the name of the folder. */
    val title: String,
    val files: List<InboxFile>,
    val newestMs: Long,
) {
    val marked: Boolean get() = files.any { it.mark != InboxMark.NONE || it.asked }
}

/** Which version of a file the person has opened: the modification time, by name. */
interface InboxSeen {
    fun get(name: String): Long?
    fun put(name: String, mtimeMs: Long)
}

/** [InboxSeen] over the same key-value store as the API settings. */
class StoreSeen(private val store: ApiStore) : InboxSeen {
    override fun get(name: String): Long? = store.getString(PREFIX + name)?.toLongOrNull()
    override fun put(name: String, mtimeMs: Long) = store.put(PREFIX + name, mtimeMs.toString())

    private companion object {
        const val PREFIX = "seen:"
    }
}

/**
 * The list of exchange folders for the screen "Inbox" (ТЗ 2, С4.2): what a program left in the API directory, one
 * level of folders, with the marks "new", "updated" and "asked to show". Plain files, no Android.
 */
object ExchangeInbox {
    /** What the app can open. Other files of a folder (the passport `*.json`, `folder.json`) are not listed. */
    val OPENABLE = setOf("ifc", "dxf", "dwg")

    fun isOpenable(fileName: String): Boolean = fileName.substringAfterLast('.', "").lowercase() in OPENABLE

    /** The `title` of `FOLDER/folder.json` when the file reads as a JSON object with a non-blank title. */
    fun folderTitle(folderDir: File): String {
        val fallback = folderDir.name
        val f = File(folderDir, "folder.json")
        if (!f.isFile || f.length() > 64 * 1024) return fallback
        return runCatching { JSONObject(f.readText(Charsets.UTF_8)).optString("title", "").trim() }
            .getOrNull()?.takeIf { it.isNotEmpty() && it != "null" } ?: fallback
    }

    /**
     * The folders of [dir], the one with the newest file first. [asked] holds the names (`FOLDER/NAME`) that a program
     * asked to show. A file is NEW when the person has never opened it, UPDATED when it changed after that.
     */
    fun scan(dir: File, seen: InboxSeen, asked: Set<String> = emptySet()): List<InboxFolder> {
        val out = ArrayList<InboxFolder>()
        for (d in dir.listFiles() ?: emptyArray()) {
            if (!d.isDirectory || d.name.startsWith(".") || !ApiRouter.isSafePart(d.name)) continue
            val files = ArrayList<InboxFile>()
            for (f in d.listFiles() ?: emptyArray()) {
                if (!f.isFile || f.name.startsWith(".") || !isOpenable(f.name) || !ApiRouter.isSafePart(f.name)) continue
                val name = "${d.name}/${f.name}"
                val mtime = f.lastModified()
                val before = seen.get(name)
                val mark = when {
                    before == null -> InboxMark.NEW
                    mtime > before -> InboxMark.UPDATED
                    else -> InboxMark.NONE
                }
                files += InboxFile(name, f.name, f.length(), mtime, mark, name in asked)
            }
            if (files.isEmpty()) continue
            files.sortWith(compareByDescending<InboxFile> { it.mtimeMs }.thenBy { it.name })
            out += InboxFolder(d.name, folderTitle(d), files, files.maxOf { it.mtimeMs })
        }
        out.sortWith(compareByDescending<InboxFolder> { it.newestMs }.thenBy { it.name })
        return out
    }

    /**
     * С25: the project folders of [dir] for "Send to Sikkatu": every folder a program made (a safe name, not hidden),
     * with its title, the newest first. A folder with no file the app opens counts too: a new project may be empty.
     */
    fun projectFolders(dir: File): List<Pair<String, String>> =
        (dir.listFiles() ?: emptyArray())
            .filter { it.isDirectory && !it.name.startsWith(".") && ApiRouter.isSafePart(it.name) }
            .sortedWith(compareByDescending<File> { it.lastModified() }.thenBy { it.name })
            .map { it.name to folderTitle(it) }

    /** How many files carry a mark (new, updated, asked to show): the number on the button of the main screen. */
    fun markedCount(folders: List<InboxFolder>): Int =
        folders.sumOf { f -> f.files.count { it.mark != InboxMark.NONE || it.asked } }

    /** The person opened this version of the file: the marks go away until it changes. */
    fun markSeen(dir: File, name: String, seen: InboxSeen) {
        val f = fileOf(dir, name) ?: return
        seen.put(name, f.lastModified())
    }

    /** The file of an API name `FOLDER/NAME`, or null when the name is not one or there is no such file. */
    fun fileOf(dir: File, name: String): File? {
        if (!ApiRouter.isSafeName(name) || !name.contains('/')) return null
        val f = File(dir, name)
        return f.takeIf { it.isFile }
    }

    /** The API name `FOLDER/NAME` of [file] when it lies one folder deep inside [dir], else null. */
    fun nameOf(dir: File, file: File): String? {
        val root = dir.canonicalFile
        val rel = runCatching { file.canonicalFile.relativeTo(root).path }.getOrNull() ?: return null
        val name = rel.replace(File.separatorChar, '/')
        if (name.startsWith("..") || name.count { it == '/' } != 1) return null
        return name.takeIf { ApiRouter.isSafeName(it) }
    }

    /** The end of the name (before the extension) of a file with edits: `.edited`, and `.edited-2`, `.edited-3` ... after it. */
    private val EDITED = Regex("""\.edited(?:-(\d+))?$""")

    /** The number in the name of a file with edits (1 for `NAME.edited.EXT`), null for any other file. */
    private fun editNumber(name: String): Int? =
        EDITED.find(name.substringBeforeLast('.'))?.let { it.groupValues[1].toIntOrNull() ?: 1 }

    /**
     * The name of the edits of [name]: `FOLDER/NAME.edited.EXT` next to the source, `FOLDER/NAME.edited-2.EXT` for [number]
     * 2; the same when [name] is a file with edits itself. The passport goes beside it as `NAME.edited.json`.
     */
    fun editedName(name: String, number: Int = 1): String {
        val slash = name.lastIndexOf('/')
        val short = name.substring(slash + 1)
        val dot = short.lastIndexOf('.').takeIf { it > 0 } ?: short.length
        val base = short.substring(0, dot).replace(EDITED, "")
        val ending = if (number > 1) ".edited-$number" else ".edited"
        return name.substring(0, slash + 1) + base + ending + short.substring(dot)
    }

    /**
     * A file of an exchange folder as a screen read or wrote it. While it is still like that, it holds nothing that the
     * screen does not have, and the screen may write over it.
     */
    data class Known(val name: String, val bytes: Long, val mtimeMs: Long) {
        fun isStill(dir: File): Boolean = this == of(dir, name)

        companion object {
            fun of(dir: File, name: String): Known = File(dir, name).let { Known(name, it.length(), it.lastModified()) }
        }
    }

    /**
     * Where "Save" puts the edits made in the file [known]. That is a new file beside it, with the next number when there
     * are files with edits already: these are most often the person's own of another day, and they were written over without
     * a word. When [known] is a file with edits itself, read or saved by this screen last, saving goes on in it.
     */
    fun saveName(dir: File, known: Known): String {
        if (editNumber(known.name) != null && known.isStill(dir)) return known.name
        // the passport of another file (`house.ifc` beside `house.dxf`) is not written over either
        fun taken(name: String) = File(dir, name).exists() || File(dir, name.substringBeforeLast('.') + ".json").exists()
        return generateSequence(1) { it + 1 }.map { editedName(known.name, it) }.first { !taken(it) }
    }

    /** The file with earlier edits that stays beside [saved] (see [saveName]), to tell the person; null when there is none. */
    fun earlierEdits(dir: File, saved: String, known: Known): String? {
        if (saved == known.name) return null
        val number = editNumber(saved) ?: return null
        return (number - 1 downTo 1).map { editedName(saved, it) }.firstOrNull { File(dir, it).isFile }?.substringAfterLast('/')
    }

    /**
     * What the person made here and nobody else can make again: saved edits with their passport, the sketch sent to
     * Sikkatu, an answer to its plans, the notes on a model (`NAME.bcf`). A folder that holds any of it is not cleaned away ([ApiRouter.sweep]).
     */
    fun isOwnWork(fileName: String): Boolean =
        editNumber(fileName) != null || fileName == HouseSketch.FILE_NAME || fileName.endsWith(SheetAnswer.ENDING) ||
            fileName.substringAfterLast('.', "").equals("bcf", ignoreCase = true)

    /**
     * The first `.ifc` of the folder of [name] that holds the GlobalId [guid], or null. A GlobalId stands in an IFC
     * text between quotes; the files are read in blocks, none whole.
     */
    fun ifcWithGuid(dir: File, name: String, guid: String): String? {
        if (guid.length != 22) return null
        val folder = name.substringBefore('/', "")
        if (folder.isEmpty() || !ApiRouter.isSafePart(folder)) return null
        val needle = "'$guid'".toByteArray(Charsets.ISO_8859_1)
        for (f in (File(dir, folder).listFiles() ?: emptyArray()).sortedBy { it.name }) {
            if (f.isFile && f.name.lowercase().endsWith(".ifc") && contains(f, needle)) return "$folder/${f.name}"
        }
        return null
    }

    private fun contains(file: File, needle: ByteArray): Boolean = runCatching {
        file.inputStream().use { input ->
            val buf = ByteArray(1 shl 16)
            var kept = 0 // bytes at the start of buf carried over from the previous block
            var found = false
            while (!found) {
                val n = input.read(buf, kept, buf.size - kept)
                if (n < 0) break
                val end = kept + n
                var i = 0
                while (i + needle.size <= end && !found) {
                    var k = 0
                    while (k < needle.size && buf[i + k] == needle[k]) k++
                    if (k == needle.size) found = true
                    i++
                }
                if (!found) {
                    kept = minOf(needle.size - 1, end)
                    System.arraycopy(buf, end - kept, buf, 0, kept)
                }
            }
            found
        }
    }.getOrDefault(false)
}
