// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.os.Environment
import org.json.JSONArray
import org.json.JSONObject
import java.io.DataInputStream
import java.io.File
import java.util.Locale
import java.util.zip.ZipEntry
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream


data class StoredFileRef(
    val uri: String,
    val name: String,
    val openedAt: Long = System.currentTimeMillis(),
    val pinned: Boolean = false,
    val localPath: String? = null,
    val sourceUri: String? = null,
    val managed: Boolean = false
)

enum class FilePanelTab {
    IMPORT,
    RECENT,
    FAVORITES,
    ALL_FILES,
    SEARCH
}

private const val DRAWINGS_DIR = "Drawings"

/** How many files the recent list keeps, besides those that the person made. */
private const val RECENT = 48

/** How the name of a file begins that is still being copied in. */
private const val COMING_IN = ".in-"

class FileLibraryStore(context: Context) {
    private val appContext = context.applicationContext
    private val prefs = appContext.getSharedPreferences("cad_library_store", Context.MODE_PRIVATE)

    fun getRecentFiles(): List<StoredFileRef> = readRefs("recent_files").filter { ref ->
        !ref.managed || ref.localPath?.let { File(it).exists() } == true
    }

    fun addRecentFile(uri: Uri, name: String, localPath: String? = null, sourceUri: Uri? = null, managed: Boolean = false) {
        val key = uri.toString()
        val existing = readRefs("recent_files").associateBy { it.uri }
        val updated = (listOf(
            StoredFileRef(
                uri = key,
                name = name,
                openedAt = System.currentTimeMillis(),
                pinned = existing[key]?.pinned == true,
                localPath = localPath ?: existing[key]?.localPath,
                sourceUri = sourceUri?.toString() ?: existing[key]?.sourceUri,
                managed = managed || existing[key]?.managed == true
            )
        ) + readRefs("recent_files"))
            .distinctBy { it.uri }
            .sortedWith(compareByDescending<StoredFileRef> { it.pinned }.thenByDescending { it.openedAt })
            .let { all -> all.take(RECENT) + all.drop(RECENT).filter { isOwn(it) } }
        writeRefs("recent_files", updated)
    }

    fun removeRecentFile(uri: String) {
        writeRefs("recent_files", readRefs("recent_files").filterNot { it.uri == uri })
    }

    fun deleteManagedFile(ref: StoredFileRef): Boolean {
        if (!ref.managed || ref.localPath.isNullOrBlank()) return false
        val file = File(ref.localPath)
        val deleted = !file.exists() || file.delete()
        if (deleted) {
            dropNotes(file)
            removeRecentFile(ref.uri)
            writeRefs("favorite_files", readRefs("favorite_files").filterNot { it.uri == ref.uri })
        }
        return deleted
    }

    /** The notes that the core keeps beside a drawing or a model: `plan.bcf` of `plan.dxf` and of `plan.edited-2.dxf`. */
    private fun notesOf(file: File): File {
        val base = baseOf(file.name)
        return File(file.parentFile, (if (extensionOf(file.name).equals(".ifc", ignoreCase = true)) base else base.replace(EDITED, "")) + ".bcf")
    }

    /** The file is gone: its notes go too, unless another one there has the same. */
    private fun dropNotes(gone: File) {
        val notes = notesOf(gone)
        if (notes.isFile && gone.parentFile?.listFiles().orEmpty().none { isSupportedCadFile(it.name) && notesOf(it) == notes }) notes.delete()
    }

    fun togglePinRecentFile(uri: String): Boolean {
        val updated = readRefs("recent_files").map {
            if (it.uri == uri) it.copy(pinned = !it.pinned) else it
        }.sortedWith(compareByDescending<StoredFileRef> { it.pinned }.thenByDescending { it.openedAt })
        writeRefs("recent_files", updated)
        return updated.firstOrNull { it.uri == uri }?.pinned == true
    }

    /** Clear the history. The person's own drawings stay: they are not history, and the list is the way back to them. */
    fun clearRecentFiles() {
        writeRefs("recent_files", readRefs("recent_files").filter { isOwn(it) })
    }

    fun getFavorites(): List<StoredFileRef> = readRefs("favorite_files")

    fun isFavorite(uri: Uri): Boolean = getFavorites().any { it.uri == uri.toString() }

    fun toggleFavorite(uri: Uri, name: String): Boolean {
        val favorites = getFavorites().toMutableList()
        val existingIndex = favorites.indexOfFirst { it.uri == uri.toString() }
        return if (existingIndex >= 0) {
            favorites.removeAt(existingIndex)
            writeRefs("favorite_files", favorites)
            false
        } else {
            val recentRef = readRefs("recent_files").firstOrNull { it.uri == uri.toString() }
            favorites.add(0, recentRef?.copy(name = name, openedAt = System.currentTimeMillis()) ?: StoredFileRef(uri.toString(), name))
            writeRefs("favorite_files", favorites.distinctBy { it.uri }.take(64))
            true
        }
    }

    fun getTreeRootUri(): String? = prefs.getString("tree_root_uri", null)

    fun setTreeRootUri(uri: Uri?) {
        prefs.edit().putString("tree_root_uri", uri?.toString()).apply()
    }

    /** The folders that the person went through from the opened one to where they are; empty: in the opened one itself. */
    fun browsePath(): List<Uri> = runCatching {
        val path = JSONArray(prefs.getString("browse_path", null) ?: "[]")
        List(path.length()) { Uri.parse(path.getString(it)) }
    }.getOrDefault(emptyList())

    fun setBrowsePath(path: List<Uri>) {
        prefs.edit().putString("browse_path", JSONArray(path.map { it.toString() }).toString()).apply()
    }

    fun managedRootDirectory(): File {
        val publicRoot = File(Environment.getExternalStorageDirectory(), "SikkatuCAD/CachedFiles")
        if (runCatching { publicRoot.mkdirs() || publicRoot.isDirectory }.getOrDefault(false) && publicRoot.canWrite()) {
            return publicRoot
        }
        val fallback = File(appContext.getExternalFilesDir(null), "CachedFiles")
        fallback.mkdirs()
        return fallback
    }

    fun managedDirectoryFor(name: String): File {
        return File(managedRootDirectory(), managedTypeFor(name)).apply { mkdirs() }
    }

    /** Drawings made by "New drawing": real files that the app lists, reopens and keeps up to date. */
    fun drawingsDirectory(): File = File(managedRootDirectory(), DRAWINGS_DIR).apply { mkdirs() }

    /** A fresh, not yet existing `.dxf` file in [drawingsDirectory] named after [name]. */
    fun newDrawingFile(name: String): File {
        val safe = sanitizeFileName(name).let { if (it.endsWith(".dxf", ignoreCase = true)) it else "$it.dxf" }
        return uniqueFile(drawingsDirectory(), safe)
    }

    /** Stage C10: a new 3D model (`new_ifc`) lies beside the new drawings. */
    fun newModelFile(name: String): File {
        val safe = sanitizeFileName(name).let { if (it.endsWith(".ifc", ignoreCase = true)) it else "$it.ifc" }
        return uniqueFile(drawingsDirectory(), safe)
    }

    fun isOwnDrawing(file: File): Boolean = file.parentFile?.name == DRAWINGS_DIR

    /** Was this file made in the app? Then it is the original, nothing brings it back, and the list is the only way to it. */
    fun isOwn(ref: StoredFileRef): Boolean = ref.managed && ref.localPath?.let { isOwnDrawing(File(it)) } == true

    /** What the person made in the app: the drawings and the models in [drawingsDirectory], by name. */
    fun ownFiles(): List<File> = File(managedRootDirectory(), DRAWINGS_DIR).listFiles().orEmpty()
        .filter { it.isFile && it.length() > 0L && isSupportedCadFile(it.name) }
        .sortedBy { it.name.lowercase(Locale.ROOT) }

    /** Writes [ownFiles] and the notes beside them into the archive [target]. Returns how many drawings and models it holds. */
    fun zipOwnFiles(target: File): Int {
        val files = ownFiles()
        ZipOutputStream(target.outputStream().buffered()).use { zip ->
            for (file in files + files.map { notesOf(it) }.distinct().filter { it.isFile }) {
                zip.putNextEntry(ZipEntry(file.name).apply { time = file.lastModified() })
                file.inputStream().use { it.copyTo(zip) }
                zip.closeEntry()
            }
        }
        return files.size
    }

    /** Put a drawing file into the recent list (it is a managed file: it shows up under Files). */
    fun registerDrawing(file: File) {
        addRecentFile(Uri.fromFile(file), file.name, localPath = file.absolutePath, managed = true)
    }

    /**
     * A copy of the file [sourceUri] among the app's own files. The same file opened once more brings no second copy: the
     * one that is there with the same name and the same bytes is taken.
     */
    fun importToManagedStorage(resolver: ContentResolver, sourceUri: Uri, originalName: String): StoredFileRef {
        if (isZipArchive(originalName)) {
            val refs = importArchiveToManagedStorage(resolver, sourceUri, originalName)
            return refs.firstOrNull() ?: throw IllegalArgumentException(appContext.getString(R.string.s0031))
        }
        if (sourceUri.scheme == ContentResolver.SCHEME_FILE) {
            val sourceFile = File(requireNotNull(sourceUri.path) { appContext.getString(R.string.s0032) })
            if (sourceFile.absolutePath.startsWith(managedRootDirectory().absolutePath)) {
                addRecentFile(
                    uri = sourceUri,
                    name = sourceFile.name,
                    localPath = sourceFile.absolutePath,
                    sourceUri = sourceUri,
                    managed = true
                )
                return readRefs("recent_files").firstOrNull { it.uri == sourceUri.toString() }
                    ?: StoredFileRef(sourceUri.toString(), sourceFile.name, localPath = sourceFile.absolutePath, sourceUri = sourceUri.toString(), managed = true)
            }
        }
        val safeName = sanitizeFileName(originalName.ifBlank { appContext.getString(R.string.s0033) })
        val targetDir = managedDirectoryFor(safeName)
        val fresh = File(targetDir, "$COMING_IN$safeName")
        val targetFile = try {
            resolver.openInputStream(sourceUri).use { input ->
                requireNotNull(input) { appContext.getString(R.string.s0034) }
                fresh.outputStream().use { output -> input.copyTo(output) }
            }
            copiesOf(targetDir, baseOf(safeName), extensionOf(safeName)).firstOrNull { sameBytes(it, fresh) }
                ?: uniqueFile(targetDir, safeName).also { if (!fresh.renameTo(it)) fresh.copyTo(it) }
        } finally {
            fresh.delete() // a copy that broke off halfway does not stay as a file
        }
        val managedUri = Uri.fromFile(targetFile)
        addRecentFile(
            uri = managedUri,
            name = targetFile.name,
            localPath = targetFile.absolutePath,
            sourceUri = sourceUri,
            managed = true
        )
        return readRefs("recent_files").firstOrNull { it.uri == managedUri.toString() }
            ?: StoredFileRef(managedUri.toString(), targetFile.name, localPath = targetFile.absolutePath, sourceUri = sourceUri.toString(), managed = true)
    }

    /** The drawings and models of an archive, unpacked; the same archive opened once more finds what it unpacked before. */
    fun importArchiveToManagedStorage(resolver: ContentResolver, sourceUri: Uri, originalName: String): List<StoredFileRef> {
        val archiveBase = sanitizeFileName(originalName.substringBeforeLast('.', originalName).ifBlank { "archive" })
        val archives = File(managedRootDirectory(), "ARCHIVE")
        val fresh = uniqueDirectory(archives, archiveBase)
        fresh.mkdirs()
        val unpacked = try {
            unpack(resolver, sourceUri, fresh)
        } catch (broken: Exception) {
            fresh.deleteRecursively()
            throw broken
        }
        val before = copiesOf(archives, archiveBase, "").firstOrNull { old ->
            old != fresh && unpacked.all.isNotEmpty() && unpacked.all.all { sameBytes(File(old, it), File(fresh, it)) }
        }
        if (unpacked.shown.isEmpty() || before != null) fresh.deleteRecursively()
        return unpacked.shown.map { path ->
            val file = File(before ?: fresh, path)
            val managedUri = Uri.fromFile(file)
            addRecentFile(
                uri = managedUri,
                name = file.name,
                localPath = file.absolutePath,
                sourceUri = sourceUri,
                managed = true
            )
            readRefs("recent_files").firstOrNull { it.uri == managedUri.toString() }
                ?: StoredFileRef(managedUri.toString(), file.name, localPath = file.absolutePath, sourceUri = sourceUri.toString(), managed = true)
        }
    }

    /** What came out of an archive, by the paths in its folder: the files that the lists show, and all of them. */
    private class Unpacked(val shown: List<String>, val all: List<String>)

    /**
     * The drawings and models of the archive [sourceUri] go into [target], by type. A house that SIKKATU has written stays
     * together: the loads, the results, the manifest and the ready sheets lie beside its model, where the core looks for them.
     * The sheets are reached from the model, so the lists do not show them one by one.
     */
    private fun unpack(resolver: ContentResolver, sourceUri: Uri, target: File): Unpacked {
        val shown = mutableListOf<String>()
        val rest = mutableListOf<String>()
        val notes = mutableListOf<File>()
        val coming = File(target, "coming").apply { mkdirs() }
        // the order in an archive is any: first all of it, then what belongs together
        val entries = LinkedHashMap<String, File>()
        resolver.openInputStream(sourceUri).use { input ->
            requireNotNull(input) { appContext.getString(R.string.s0035) }
            ZipInputStream(input.buffered()).use { zip ->
                while (true) {
                    val entry = zip.nextEntry ?: break
                    val path = entry.name.replace('\\', '/').trimStart('/')
                    val name = path.substringAfterLast('/')
                    if (!entry.isDirectory && (isSupportedCadFile(name) || isBeside(name) || name.endsWith(".bcf", ignoreCase = true))) {
                        val file = File(coming, entries.size.toString())
                        file.outputStream().use { output -> zip.copyTo(output) }
                        entries[path] = file
                    }
                    zip.closeEntry()
                }
            }
        }
        fun put(from: File, dir: File, name: String): File {
            dir.mkdirs()
            val to = uniqueFile(dir, sanitizeFileName(name))
            if (!from.renameTo(to)) from.copyTo(to)
            return to
        }
        for (model in entries.keys.filter { it.endsWith(".ifc", ignoreCase = true) }) {
            val folder = model.substringBeforeLast('/', "")
            val inside = if (folder.isEmpty()) "" else "$folder/"
            val stem = model.substringAfterLast('/').substringBeforeLast('.')
            val house = entries.keys.filter { p ->
                val name = p.removePrefix(inside)
                p != model && p.startsWith(inside) && when {
                    name.startsWith("drawings/", ignoreCase = true) -> SHEET.matches(name.substringAfter('/'))
                    '/' in name -> false
                    else -> SHEET.matches(name) || name == "manifest.json" || isBeside(name) && name.startsWith("$stem.")
                }
            }
            // a model alone goes the way of all files
            if (house.isEmpty()) continue
            val dir = uniqueDirectory(target, sanitizeFileName(folder.substringAfterLast('/').ifEmpty { managedTypeFor(model) }))
            shown += put(entries.getValue(model), dir, model.substringAfterLast('/')).relativeTo(target).path
            for (p in house) {
                val name = p.removePrefix(inside)
                rest += put(entries.getValue(p), if ('/' in name) File(dir, "drawings") else dir, name.substringAfterLast('/')).relativeTo(target).path
            }
            entries.keys.removeAll(house.toSet() + model)
        }
        for ((path, file) in entries) {
            val name = sanitizeFileName(path.substringAfterLast('/'))
            if (isSupportedCadFile(name)) shown += put(file, File(target, managedTypeFor(name)), name).relativeTo(target).path
            else if (name.endsWith(".bcf", ignoreCase = true)) notes += put(file, target, name)
        }
        coming.deleteRecursively()
        // the notes go where the core looks for them: beside the drawing of their name
        for (n in notes) {
            shown.map { notesOf(File(target, it)) }.distinct().filter { it.name.equals(n.name, ignoreCase = true) }.forEach { n.copyTo(it, overwrite = true) }
            n.delete()
        }
        return Unpacked(shown, shown + rest)
    }

    /** What SIKKATU writes beside a model. */
    private fun isBeside(name: String): Boolean = name == "manifest.json" || name.endsWith(".loads.json", ignoreCase = true) || name.endsWith(".results.json", ignoreCase = true)

    fun isArchiveName(name: String): Boolean = isZipArchive(name)

    fun isSupportedManagedFile(name: String): Boolean = isSupportedCadFile(name)

    fun typeLabelFor(name: String): String = managedTypeFor(name)


    fun pruneMissingManagedFiles(): Int {
        val before = readRefs("recent_files")
        val after = before.filter { ref -> !ref.managed || ref.localPath?.let { File(it).exists() } == true }
        if (after.size != before.size) writeRefs("recent_files", after)
        val favoriteBefore = readRefs("favorite_files")
        val favoriteAfter = favoriteBefore.filter { ref -> !ref.managed || ref.localPath?.let { File(it).exists() } == true }
        if (favoriteAfter.size != favoriteBefore.size) writeRefs("favorite_files", favoriteAfter)
        return (before.size - after.size) + (favoriteBefore.size - favoriteAfter.size)
    }

    fun storageSummary(): String {
        val root = managedRootDirectory()
        val files = root.walkTopDown().filter { it.isFile }.toList()
        val size = files.sumOf { it.length() }
        return appContext.getString(R.string.s0036, root.absolutePath, files.size, formatSize(size))
    }

    private fun readRefs(key: String): List<StoredFileRef> {
        val raw = prefs.getString(key, "[]") ?: "[]"
        val array = runCatching { JSONArray(raw) }.getOrElse { JSONArray() }
        return buildList {
            for (index in 0 until array.length()) {
                val item = array.optJSONObject(index) ?: continue
                val uri = item.optString("uri")
                val name = item.optString("name")
                val openedAt = item.optLong("opened_at", System.currentTimeMillis())
                val pinned = item.optBoolean("pinned", false)
                val localPath = item.optString("local_path").takeIf { it.isNotBlank() }
                val sourceUri = item.optString("source_uri").takeIf { it.isNotBlank() }
                val managed = item.optBoolean("managed", localPath != null)
                if (uri.isNotBlank() && name.isNotBlank()) {
                    add(StoredFileRef(uri, name, openedAt, pinned, localPath, sourceUri, managed))
                }
            }
        }
    }

    private fun writeRefs(key: String, refs: List<StoredFileRef>) {
        val array = JSONArray()
        refs.forEach { ref ->
            array.put(
                JSONObject().apply {
                    put("uri", ref.uri)
                    put("name", ref.name)
                    put("opened_at", ref.openedAt)
                    put("pinned", ref.pinned)
                    put("local_path", ref.localPath ?: "")
                    put("source_uri", ref.sourceUri ?: "")
                    put("managed", ref.managed)
                }
            )
        }
        prefs.edit().putString(key, array.toString()).apply()
    }

    private fun sanitizeFileName(name: String): String {
        val sanitized = name.replace(Regex("[\\\\/:*?\"<>|\\n\\r\\t]"), "_").trim().ifBlank { appContext.getString(R.string.s0033) }
        return sanitized.take(120)
    }

    /** A `.zip`, or an `.ifczip`, which is one with a model in it. */
    private fun isZipArchive(name: String): Boolean = name.substringAfterLast('.', "").lowercase(Locale.ROOT) in setOf("zip", "ifczip")

    /** Can the app open a file of this name? */
    fun isSupportedCadFile(name: String): Boolean = name.substringAfterLast('.', "").lowercase(Locale.ROOT) in setOf("dxf", "dwg", "ifc")

    private fun managedTypeFor(name: String): String {
        return when (name.substringAfterLast('.', "").lowercase(Locale.getDefault())) {
            "dxf" -> "DXF"
            "dwg" -> "DWG"
            "ifc" -> "IFC"
            "zip" -> "ARCHIVE"
            else -> "OTHER"
        }
}

    /** A sheet of a set by the name of its file: a letter and a number, `A-01_plan.dxf`. */
    private val SHEET = Regex("[A-Za-z]-[0-9]{2}([^0-9].*)?\\.dxf", RegexOption.IGNORE_CASE)

    /** What the first saves of a drawing add to its name. */
    private val EDITED = Regex("\\.edited(-[0-9]+)?$")

    private fun uniqueDirectory(directory: File, name: String): File {
        directory.mkdirs()
        return free(directory, name.ifBlank { "archive" }, "")
    }

    private fun uniqueFile(directory: File, name: String): File = free(directory, baseOf(name), extensionOf(name))

    /** `plan.dxf`, or the first of `plan_1.dxf`, `plan_2.dxf` ... that is not there yet. */
    private fun free(directory: File, base: String, ext: String): File =
        (sequenceOf(base) + generateSequence(1) { it + 1 }.map { "${base}_$it" }).map { File(directory, it + ext) }.first { !it.exists() }

    /** What [free] has made of these names so far and is still there, the oldest first. */
    private fun copiesOf(directory: File, base: String, ext: String): List<File> {
        val number = Regex(Regex.escape(base) + "(?:_([0-9]+))?" + Regex.escape(ext))
        return directory.listFiles().orEmpty()
            .mapNotNull { file -> number.matchEntire(file.name)?.let { file to (it.groupValues[1].toIntOrNull() ?: 0) } }
            .sortedBy { it.second }
            .map { it.first }
    }

    private fun baseOf(name: String): String = name.substringBeforeLast('.', name)

    private fun extensionOf(name: String): String = name.substringAfterLast('.', "").let { if (it.isBlank()) "" else ".$it" }

    private fun sameBytes(a: File, b: File): Boolean {
        if (!a.isFile || !b.isFile || a.length() != b.length()) return false
        val one = ByteArray(64 * 1024)
        val two = ByteArray(one.size)
        DataInputStream(a.inputStream()).use { x ->
            DataInputStream(b.inputStream()).use { y ->
                var left = a.length()
                while (left > 0L) {
                    val n = minOf(left, one.size.toLong()).toInt()
                    x.readFully(one, 0, n)
                    y.readFully(two, 0, n)
                    if (!one.contentEquals(two)) return false // what is behind a short last block was equal already
                    left -= n
                }
            }
        }
        return true
    }

    private fun formatSize(bytes: Long): String {
        if (bytes < 1024) return "$bytes B"
        val kb = bytes / 1024.0
        if (kb < 1024) return "%.1f KB".format(kb)
        val mb = kb / 1024.0
        if (mb < 1024) return "%.1f MB".format(mb)
        return "%.2f GB".format(mb / 1024.0)
    }
}