// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.pdf.PdfRenderer
import android.media.ExifInterface
import android.net.Uri
import android.os.ParcelFileDescriptor
import androidx.annotation.VisibleForTesting
import java.io.Closeable
import java.io.File
import java.io.IOException
import kotlin.math.max
import kotlin.math.roundToInt

/** Reads what a person gives as a picture to draw over: a photo or a scan the right way up, a page of a PDF. */
object UnderlayPictures {
    /** The longer side of a picture as the app keeps it, pixels: 1 cm of a house of 15 m is still 2 of them. */
    const val MAX_SIDE = 3000

    /** The names of files that are pictures or a PDF. */
    private val EXTENSIONS = setOf("jpg", "jpeg", "png", "webp", "heic", "heif", "bmp", "pdf")

    fun isPicture(fileName: String): Boolean = fileName.substringAfterLast('.', "").lowercase() in EXTENSIONS

    /** The same by the type that an app gives a file (a DWG is an `image/` too, so the types are named). */
    fun isPictureType(type: String): Boolean =
        type == "application/pdf" || type.removePrefix("image/") in setOf("jpeg", "png", "webp", "heic", "heif", "bmp")

    /** A copy of [uri] in the cache: the reader of PDFs goes to and fro in its file, a stream of another app cannot. */
    fun copyOf(context: Context, uri: Uri): File {
        val dir = File(context.cacheDir, "underlay").apply { mkdirs() }
        val file = File.createTempFile("picture", null, dir)
        try {
            val input = context.contentResolver.openInputStream(uri) ?: throw IOException(uri.toString())
            input.use { from -> file.outputStream().use { from.copyTo(it) } }
        } catch (t: Throwable) {
            file.delete()
            throw t
        }
        return file
    }

    /** What earlier calls of [copyOf] left behind. */
    fun clean(context: Context) {
        File(context.cacheDir, "underlay").listFiles()?.forEach { it.delete() }
    }

    fun isPdf(file: File): Boolean {
        val head = ByteArray(1024)
        val n = file.inputStream().use { it.read(head) }
        return n > 4 && String(head, 0, n, Charsets.ISO_8859_1).contains("%PDF-")
    }

    /** The photo or scan in [file], upright, no larger than [max] pixels. */
    fun photo(file: File, max: Int = MAX_SIDE): Bitmap {
        val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.path, size)
        val options = BitmapFactory.Options().apply { inSampleSize = sample(size.outWidth, size.outHeight, max) }
        return upright(fitted(BitmapFactory.decodeFile(file.path, options) ?: throw IOException(file.name), max), file)
    }

    /** A camera writes the picture as it was held, and beside it how to turn it. */
    private fun upright(b: Bitmap, file: File): Bitmap {
        val turn = Matrix()
        when (runCatching { ExifInterface(file.path).getAttributeInt(ExifInterface.TAG_ORIENTATION, 0) }.getOrDefault(0)) {
            ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> turn.setScale(-1f, 1f)
            ExifInterface.ORIENTATION_ROTATE_180 -> turn.setRotate(180f)
            ExifInterface.ORIENTATION_FLIP_VERTICAL -> turn.setScale(1f, -1f)
            ExifInterface.ORIENTATION_TRANSPOSE -> turn.apply { setRotate(90f); postScale(-1f, 1f) }
            ExifInterface.ORIENTATION_ROTATE_90 -> turn.setRotate(90f)
            ExifInterface.ORIENTATION_TRANSVERSE -> turn.apply { setRotate(-90f); postScale(-1f, 1f) }
            ExifInterface.ORIENTATION_ROTATE_270 -> turn.setRotate(-90f)
            else -> return b
        }
        return Bitmap.createBitmap(b, 0, 0, b.width, b.height, turn, true)
    }

    /** By how much a picture may be thinned out while it is read, and be at least [max] pixels still. */
    internal fun sample(width: Int, height: Int, max: Int): Int {
        var n = 1
        while (max(width, height) / (n * 2) >= max) n *= 2
        return n
    }

    private fun fitted(b: Bitmap, max: Int): Bitmap {
        val k = max.toFloat() / max(b.width, b.height)
        if (k >= 1f) return b
        return Bitmap.createScaledBitmap(b, (b.width * k).roundToInt().coerceAtLeast(1), (b.height * k).roundToInt().coerceAtLeast(1), true)
    }

    /** An open PDF. */
    interface Pages : Closeable {
        val count: Int

        /** The page [index] on white paper, its longer side [max] pixels. */
        fun page(index: Int, max: Int): Bitmap
    }

    /** Opens a PDF; it throws when the file cannot be read or has a password. The tests have no reader of PDFs. */
    @VisibleForTesting
    var open: (File) -> Pages = ::Pdf

    private class Pdf(file: File) : Pages {
        private val descriptor = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
        private val pdf = try {
            PdfRenderer(descriptor)
        } catch (t: Throwable) {
            descriptor.close()
            throw t
        }

        override val count: Int get() = pdf.pageCount

        override fun page(index: Int, max: Int): Bitmap = pdf.openPage(index).use { page ->
            val k = max.toFloat() / max(page.width, page.height)
            val b = Bitmap.createBitmap((page.width * k).roundToInt().coerceAtLeast(1), (page.height * k).roundToInt().coerceAtLeast(1), Bitmap.Config.ARGB_8888)
            b.eraseColor(Color.WHITE)
            page.render(b, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
            b
        }

        /** The descriptor is the renderer's from the start. */
        override fun close() = pdf.close()
    }

    fun pages(file: File): Int = open(file).use { it.count }

    fun page(file: File, index: Int, max: Int = MAX_SIDE): Bitmap = open(file).use { it.page(index, max) }

    /** More light than dark: a scan of a plan, most photos of one. */
    fun isLight(b: Bitmap): Boolean {
        val n = 24
        var sum = 0L
        for (i in 0 until n) for (j in 0 until n) {
            val c = b.getPixel((b.width - 1) * i / (n - 1), (b.height - 1) * j / (n - 1))
            sum += (Color.red(c) * 299 + Color.green(c) * 587 + Color.blue(c) * 114) / 1000
        }
        return sum / (n * n) > 140
    }

    fun write(b: Bitmap, file: File) {
        val done = file.outputStream().use { b.compress(Bitmap.CompressFormat.JPEG, 90, it) }
        if (!done) throw IOException(file.name)
    }

    /** A picture as [write] left it. */
    fun read(file: File): Bitmap = BitmapFactory.decodeFile(file.path) ?: throw IOException(file.name)
}
