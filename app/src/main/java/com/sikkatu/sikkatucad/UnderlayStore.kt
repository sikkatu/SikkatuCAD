// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import java.security.MessageDigest
import org.json.JSONArray
import org.json.JSONObject

/**
 * The pictures under the drawings ([Underlay]), in the app's own folder: a drawing has a folder of its own there, named
 * by its URI, with the pictures and a list of where they lie. Plain files, no Android.
 */
class UnderlayStore(private val root: File) {

    private fun folder(drawing: String): File =
        File(root, MessageDigest.getInstance("SHA-1").digest(drawing.toByteArray()).joinToString("") { "%02x".format(it) })

    private fun list(drawing: String): File = File(folder(drawing), LIST)

    /** The pictures of a drawing, by storey. One whose file is gone is not there. */
    fun of(drawing: String): List<Underlay> {
        val o = runCatching { JSONObject(list(drawing).readText()) }.getOrNull() ?: return emptyList()
        val items = o.optJSONArray("underlays") ?: return emptyList()
        return (0 until items.length()).mapNotNull { items.optJSONObject(it)?.let(Underlay::of) }
            .filter { image(drawing, it).isFile }.sortedBy { it.storey }
    }

    fun image(drawing: String, u: Underlay): File = File(folder(drawing), u.image)

    /** A name for a new picture that no other one has; [write] fills its file. */
    fun newImage(drawing: String, extension: String, write: (File) -> Unit): String {
        val dir = folder(drawing).apply { mkdirs() }
        val name = generateSequence(1) { it + 1 }.map { "$it.$extension" }.first { !File(dir, it).exists() }
        try {
            write(File(dir, name))
        } catch (t: Throwable) {
            File(dir, name).delete()
            throw t
        }
        return name
    }

    /** [u] lies under its storey from now on; the picture that was there goes, unless it is the same one. */
    fun put(drawing: String, u: Underlay) {
        val before = of(drawing)
        write(drawing, before.filter { it.storey != u.storey } + u)
        before.filter { it.storey == u.storey && it.image != u.image }.forEach { image(drawing, it).delete() }
    }

    fun remove(drawing: String, storey: Int) {
        val (gone, left) = of(drawing).partition { it.storey == storey }
        write(drawing, left)
        gone.forEach { image(drawing, it).delete() }
        if (left.isEmpty()) drop(drawing)
    }

    /** The drawing is gone, and its pictures with it. */
    fun drop(drawing: String) {
        folder(drawing).deleteRecursively()
    }

    /** Takes away the pictures of drawings that are not there any more: [isThere] is asked with the URI of each. */
    fun clean(isThere: (String) -> Boolean) {
        for (dir in root.listFiles().orEmpty()) {
            val uri = runCatching { JSONObject(File(dir, LIST).readText()).getString("drawing") }.getOrNull()
            if (uri == null || !isThere(uri)) dir.deleteRecursively()
        }
    }

    private fun write(drawing: String, items: List<Underlay>) {
        val file = list(drawing)
        file.parentFile?.mkdirs()
        val part = File(file.path + ".part")
        part.writeText(JSONObject().put("drawing", drawing).put("underlays", JSONArray().apply { items.forEach { put(it.toJson()) } }).toString())
        if (!part.renameTo(file)) error("cannot write ${file.path}")
    }

    private companion object {
        const val LIST = "underlays.json"
    }
}
