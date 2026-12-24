// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/**
 * What a person has written, photographed and said for a note and not saved yet. The files lie in [dir]; the rest goes into
 * the saved state of the screen ([json]).
 */
class NoteDraft(val dir: File) {
    var text = ""
    var assigned = ""
    var due = ""
    var answer = ""
    var author: String? = null

    /** New photographs, in their order. */
    val photos = ArrayList<File>()

    /** New recordings and their lengths, `1:05`. */
    val voice = ArrayList<Pair<File, String>>()

    /** Files of the note that are to go, by their names in it. */
    val removed = LinkedHashSet<String>()

    /** The camera is writing into this one. */
    var shot: File? = null

    val isEmpty: Boolean get() = text.isBlank() && photos.isEmpty() && voice.isEmpty()

    /** A file that is not there yet. */
    fun fresh(name: String, ending: String): File = generateSequence(1) { it + 1 }.map { File(dir.apply { mkdirs() }, "$name-$it.$ending") }.first { !it.exists() }

    /** Where the file [name] of the note is while this screen shows it. */
    fun keptFile(name: String): File = File(File(dir, KEPT), name)

    /** The file [name] of the note, brought here by [fetch] the first time. */
    fun kept(name: String, fetch: (File) -> Unit): File = keptFile(name).also { f ->
        if (!f.isFile) {
            f.parentFile?.mkdirs()
            fetch(f)
        }
    }

    private fun isKept(f: File) = f.parentFile?.name == KEPT

    /** A photograph goes: a new one at once, one of the note when the note is saved. */
    fun removePhoto(f: File) {
        if (isKept(f)) removed += f.name else {
            photos -= f
            f.delete()
        }
    }

    /** Somebody has drawn on it. One of the note becomes a new one, and the old one goes. */
    fun drawnOn(f: File) {
        if (!isKept(f)) return
        removed += f.name
        val new = fresh("photo", "jpg")
        f.copyTo(new)
        f.delete()
        photos += new
    }

    fun removeVoice(f: File) {
        voice.removeAll { it.first == f }
        f.delete()
    }

    /** Begins with what the note says now. */
    fun from(n: SheetNote) {
        text = n.text
        assigned = n.assigned
        due = n.due
    }

    fun changes(n: SheetNote): Boolean = text != n.text || assigned != n.assigned || due != n.due || answer.isNotBlank() || photos.isNotEmpty() || voice.isNotEmpty() || removed.isNotEmpty()

    /** What the core is to do: the first request for all of it, one more for every further recording. [n]: null for a new note. */
    fun requests(n: SheetNote?, status: String?): List<JSONObject> {
        val first = JSONObject()
        fun put(key: String, value: String, was: String?) {
            if (value != was.orEmpty() || (n == null && value.isNotEmpty())) first.put(key, value)
        }
        put("text", text.trim(), n?.text)
        // the title is how the text begins, as long as nobody has given another one
        if (n != null && text.isNotBlank() && first.has("text") && (n.text.isBlank() || n.text.startsWith(n.title.trimEnd('…')))) first.put("title", NoteTitle.of(text))
        put("assigned", assigned, n?.assigned)
        put("due", due, n?.due)
        if (n != null && answer.isNotBlank()) first.put("comment", answer.trim())
        if (photos.isNotEmpty()) first.put("photos", JSONArray(photos.map { it.path }))
        if (removed.isNotEmpty()) first.put("remove", JSONArray(removed))
        status?.let { first.put("status", it) }
        val all = arrayListOf(first)
        voice.forEachIndexed { i, (f, long) ->
            val r = if (i == 0) first else JSONObject().also { all += it }
            val (m, s) = long.split(':').map { it.toInt() }
            r.put("voice", f.path).put("seconds", m * 60 + s)
        }
        all.forEach { r -> author?.takeIf { it.isNotBlank() }?.let { r.put("author", it) } }
        return all
    }

    fun json(): JSONObject = JSONObject()
        .put("text", text).put("assigned", assigned).put("due", due).put("answer", answer).put("author", author)
        .put("photos", JSONArray(photos.map { it.name }))
        .put("voice", JSONArray(voice.map { JSONArray().put(it.first.name).put(it.second) }))
        .put("removed", JSONArray(removed)).put("shot", shot?.name)

    /** Writes down what there is so far, and [about], what it is for: the screen may not come back ([left]). */
    fun keep(about: JSONObject) {
        dir.mkdirs()
        val new = File(dir, "$NOTE.new")
        new.writeText(JSONObject().put("about", about).put("draft", json()).toString())
        if (!new.renameTo(File(dir, NOTE))) new.delete()
    }

    /** There is nothing to go on with any more. */
    fun forget() {
        File(dir, NOTE).delete()
    }

    fun read(j: JSONObject) {
        fun names(key: String) = j.optJSONArray(key)?.let { a -> List(a.length()) { a.getString(it) } }.orEmpty()
        text = j.optString("text")
        assigned = j.optString("assigned")
        due = j.optString("due")
        answer = j.optString("answer")
        author = if (j.isNull("author")) null else j.optString("author")
        photos += names("photos").map { File(dir, it) }.filter { it.isFile }
        j.optJSONArray("voice")?.let { a -> for (i in 0 until a.length()) a.getJSONArray(i).let { v -> File(dir, v.getString(0)).takeIf { it.isFile }?.let { voice += it to v.getString(1) } } }
        removed += names("removed")
        shot = j.optString("shot").takeIf { !j.isNull("shot") && it.isNotEmpty() }?.let { File(dir, it) }
    }

    companion object {
        private const val KEPT = "kept"
        private const val DAY = 24 * 3600 * 1000L

        private const val NOTE = "draft.json"

        /** Files that belong to no note go after a day; a note that was begun waits for the person ([left]). */
        fun clean(but: File, now: Long = System.currentTimeMillis()) {
            but.parentFile?.listFiles()?.filter { it != but && !File(it, NOTE).isFile && now - it.lastModified() > DAY }?.forEach { it.deleteRecursively() }
        }

        /** A note that was begun and neither saved nor given up: the app was swept away, or another file was opened over it. */
        class Left(val draft: NoteDraft, val about: JSONObject, val at: Long)

        /** The notes under [root] that were not finished, the last one first. */
        fun left(root: File): List<Left> = root.listFiles().orEmpty().mapNotNull { of(it) }.sortedByDescending { it.at }

        fun of(dir: File): Left? = File(dir, NOTE).takeIf { it.isFile }?.let { f ->
            runCatching { JSONObject(f.readText()).let { j -> Left(NoteDraft(dir).apply { read(j.getJSONObject("draft")) }, j.getJSONObject("about"), f.lastModified()) } }.getOrNull()
        }
    }
}

/** The title of a note that has none: its first line, cut between two words (as the core does it). */
object NoteTitle {
    fun of(text: String): String {
        val line = text.trim().lineSequence().first()
        if (line.length <= 60) return line
        val head = line.take(60)
        val cut = head.indexOfLast { it.isWhitespace() }.takeIf { it >= 30 } ?: 60
        return head.take(cut).trimEnd(' ', ',') + "…"
    }
}
