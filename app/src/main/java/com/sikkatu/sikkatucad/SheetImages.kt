// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.graphics.Bitmap
import android.util.LruCache
import java.io.File

/**
 * The pictures that drawings refer to, as far as they fit into the memory. They are read when a scene is loaded and only
 * looked up while the sheet is drawn.
 */
object SheetImages {
    /** Kilobytes of all of them together. */
    private const val MOST = 96 * 1024

    /** The longer side of a picture in the memory, pixels. */
    private const val SIDE = 2048

    private val kept = object : LruCache<String, Bitmap>(MOST) {
        override fun sizeOf(key: String, value: Bitmap) = maxOf(1, value.byteCount / 1024)
    }

    private fun key(file: File) = "${file.path}|${file.length()}|${file.lastModified()}"

    /** Which file as it is now lies under a path, so that the drawing thread does not ask the disk. */
    private val now = HashMap<String, String>()

    fun load(path: String) {
        val file = File(path)
        val key = key(file)
        synchronized(now) { now[path] = key }
        if (!file.isFile || kept.get(key) != null) return
        // a kind of picture that the device does not read, or no memory for it: the frame stays
        val image = try {
            UnderlayPictures.photo(file, SIDE)
        } catch (_: Exception) {
            null
        } catch (_: OutOfMemoryError) {
            null
        }
        if (image != null) kept.put(key, image)
    }

    fun get(path: String): Bitmap? = synchronized(now) { now[path] }?.let(kept::get)
}
