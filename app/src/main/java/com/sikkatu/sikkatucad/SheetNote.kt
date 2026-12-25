// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.net.Uri
import java.io.File
import java.security.MessageDigest
import org.json.JSONArray
import org.json.JSONObject

/** A note as the core lists it (`notes`): on a place of a drawing, or on elements of a model. */
data class SheetNote(
    val guid: String,
    /** Its number, on the screen and on paper. */
    val number: Int,
    val title: String,
    val text: String,
    val author: String,
    val date: String,
    val done: Boolean,
    /** The place, in units of the drawing: of the model, or of the paper [sheet]. */
    val at: Point2?,
    val sheet: String?,
    /** What is drawn around the place, as paths. */
    val paths: List<List<Point2>>,
    val assigned: String,
    /** `2026-12-30`, or empty. */
    val due: String,
    val comments: List<Comment>,
    val photos: List<String>,
    val voice: List<Voice>,
    /** The picture of the view that a note of another program has. */
    val snapshot: Boolean,
) {
    data class Comment(val author: String, val date: String, val text: String)

    data class Voice(val file: String, val long: String)

    /** The day has gone by and nobody has done it. */
    fun isLate(today: String): Boolean = !done && due.isNotEmpty() && due < today

    companion object {
        fun of(j: JSONObject): SheetNote {
            fun word(key: String) = if (j.isNull(key)) "" else j.optString(key)
            fun each(key: String): List<JSONObject> = j.optJSONArray(key)?.let { a -> List(a.length()) { a.getJSONObject(it) } }.orEmpty()
            return SheetNote(
                guid = word("guid"),
                number = j.optInt("n"),
                title = word("title"),
                text = word("text"),
                author = word("author"),
                date = word("date"),
                done = word("status") == "resolved",
                at = j.optJSONArray("at")?.let { Point2(it.optDouble(0), it.optDouble(1)) },
                sheet = word("sheet").ifEmpty { null },
                paths = paths(j.optJSONArray("lines")),
                assigned = word("assigned"),
                due = word("due").take(10),
                comments = each("comments").map { Comment(it.optString("author"), it.optString("date"), it.optString("text")) },
                photos = each("photos").map { it.optString("file") },
                voice = each("voice").map { Voice(it.optString("file"), it.optString("said")) },
                snapshot = j.optBoolean("snapshot"),
            )
        }

        /** The pieces that follow each other are one path. */
        private fun paths(lines: JSONArray?): List<List<Point2>> {
            val out = ArrayList<ArrayList<Point2>>()
            for (i in 0 until (lines?.length() ?: 0)) {
                val l = lines!!.getJSONArray(i)
                val (a, b) = Point2(l.getDouble(0), l.getDouble(1)) to Point2(l.getDouble(2), l.getDouble(3))
                if (out.lastOrNull()?.last() == a) out.last() += b else out += arrayListOf(a, b)
            }
            return out
        }
    }
}

/**
 * The notes of one open file. They are kept beside it, so they can be read and written with its session, and also without
 * one: while a photograph is made, Android may take the app away, and the note goes on where it was.
 *
 * All methods block: they are for a thread of their own.
 */
class NoteBook(val session: Long, val file: File, /** Millimetres to a unit of a drawing; null: a model. */ val unit: Double?) {

    class Page(val notes: List<SheetNote>, val stamp: String, val file: File)

    private fun ask(op: String, more: JSONObject.() -> Unit = {}): Result<JSONObject> {
        val request = JSONObject().put("op", op).apply(more)
        if (session != 0L) {
            val r = CadBridge.call(session, request)
            if (r.exceptionOrNull()?.message?.contains("code=no_session") != true) return r
        }
        request.remove("snapshot") // there is nothing to take the picture of
        request.put("beside", file.path)
        unit?.let { request.put("unit", it) }
        return CadBridge.call(0L, request)
    }

    /** The notes; null: nobody has changed them since [stamp]. */
    fun read(stamp: String? = null): Result<Page?> = ask("notes") { stamp?.let { put("stamp", it) } }.map { r ->
        if (r.optBoolean("same")) return@map null
        val list = r.optJSONArray("notes") ?: JSONArray()
        Page(List(list.length()) { SheetNote.of(list.getJSONObject(it)) }, r.optString("stamp"), File(r.optString("file")))
    }

    fun add(what: JSONObject): Result<SheetNote> = ask("add_note") { what.keys().forEach { put(it, what.get(it)) } }.map { SheetNote.of(it.getJSONObject("note")) }

    fun edit(guid: String, what: JSONObject): Result<SheetNote> = ask("edit_note") {
        what.keys().forEach { put(it, what.get(it)) }
        put("guid", guid)
    }.map { SheetNote.of(it.getJSONObject("note")) }

    fun delete(guid: String): Result<JSONObject> = ask("delete_note") { put("guid", guid) }

    /** Writes a photograph or a recording of a note into [to]. */
    fun take(guid: String, name: String, to: File): Result<File> = ask("note_file") {
        put("guid", guid)
        put("name", name)
        put("path", to.path)
    }.map { to }

    /** Writes the notes into [to] as BCF of this [version], 2.1 or 3.0. */
    fun copy(to: File, version: String): Result<File> = ask("notes_copy") {
        put("version", version)
        put("path", to.path)
    }.map { to }

    companion object {
        /**
         * The file that the notes of [uri] are beside: the file itself, when it is one of this app. What belongs to another
         * app cannot have something beside it: its notes are kept here, under its address.
         */
        fun fileOf(context: Context, uri: Uri, name: String): File {
            if (uri.scheme == "file") uri.path?.let { return File(it) }
            val sum = MessageDigest.getInstance("SHA-256").digest(uri.toString().toByteArray()).take(12).joinToString("") { "%02x".format(it) }
            return File(File(File(context.filesDir, "notes"), sum).apply { mkdirs() }, name.replace(Regex("[\\\\/:*?\"<>|]"), "_").ifBlank { "drawing.dxf" })
        }

        /** Tells the core where the notes of a session belong: the app has opened a copy of the file. */
        fun tell(session: Long, file: File): Result<JSONObject> = CadBridge.call(session, JSONObject().put("op", "notes_at").put("path", file.path))
    }
}

/** Who writes the notes: asked for once, on the first of them. */
object NoteAuthor {
    private fun prefs(c: Context) = c.applicationContext.getSharedPreferences("notes", Context.MODE_PRIVATE)

    fun name(c: Context): String? = prefs(c).getString("author", null)?.ifBlank { null }

    fun set(c: Context, name: String) = prefs(c).edit().putString("author", name.trim()).apply()
}
