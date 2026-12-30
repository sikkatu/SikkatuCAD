// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.pdf.PdfRenderer
import android.os.ParcelFileDescriptor
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import androidx.annotation.VisibleForTesting
import java.io.Closeable
import java.io.File
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicInteger
import kotlin.math.abs

/** The pages of a PDF, for [PdfPages]. */
interface PdfSource : Closeable {
    val count: Int

    /** Width and height of a page, points. */
    fun size(page: Int): Pair<Float, Float>

    /** Draws a page into [into]: [at] says where its points are there. */
    fun draw(page: Int, into: Bitmap, at: Matrix)

    companion object {
        /** Opens a file; the tests have no reader of PDFs. */
        @VisibleForTesting
        var open: (File) -> PdfSource = ::Rendered
    }

    /** The reader that Android has. It draws one page at a time and wants one thread. */
    private class Rendered(file: File) : PdfSource {
        private val descriptor = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)
        private val pdf = try {
            PdfRenderer(descriptor)
        } catch (t: Throwable) {
            descriptor.close()
            throw t
        }
        private val sizes = List(pdf.pageCount) { i -> pdf.openPage(i).use { it.width.toFloat() to it.height.toFloat() } }

        override val count: Int get() = pdf.pageCount

        override fun size(page: Int) = sizes[page]

        override fun draw(page: Int, into: Bitmap, at: Matrix) = pdf.openPage(page).use { it.render(into, null, at, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY) }

        override fun close() = pdf.close()
    }
}

/**
 * Shows a page of a PDF as large as the view, and as near as two fingers bring it: what is seen is drawn anew each time they
 * rest, so a line stays sharp. A finger that is thrown to the side turns the page.
 */
@SuppressLint("ViewConstructor")
class PdfPages(context: Context, private val turned: (Int) -> Unit) : View(context) {

    /** Where the points of the page are on the view. */
    private data class Place(val k: Float, val x: Float, val y: Float) {
        fun matrix() = Matrix().apply {
            setScale(k, k)
            postTranslate(x, y)
        }
    }

    private class Shown(val bitmap: Bitmap, val at: Place, val page: Int)

    private val reader = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-pdf").apply { isDaemon = true } }
    private val newest = AtomicInteger()
    private var source: PdfSource? = null
    private var sizes: List<Pair<Float, Float>> = emptyList()
    private var shown: Shown? = null
    private var place = Place(1f, 0f, 0f)

    val count: Int get() = sizes.size

    var page = 0
        private set

    private val density = resources.displayMetrics.density
    private val paper = Paint().apply { color = Color.WHITE }
    private val smooth = Paint(Paint.FILTER_BITMAP_FLAG)
    private val ring = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.accentStrong)
        style = Paint.Style.STROKE
        strokeWidth = 3f * density
    }

    /** A finger has touched a page: which one, and where, in millimetres from its lower left corner; and how much it covers there. */
    var tapped: ((Int, Double, Double, Double) -> Unit)? = null

    /** Boxes of the page that is seen, in the same millimetres, with a line round each. */
    private var marked: List<DoubleArray> = emptyList()

    /** Shows [file] from its first page, or from the one that was seen if it still has it. [failed]: it is no PDF that can be read. */
    fun open(file: File, opened: () -> Unit = {}, failed: (Throwable) -> Unit) {
        reader.execute {
            val read = runCatching { PdfSource.open(file) }
            val all = read.mapCatching { s -> List(s.count) { s.size(it) } }
            post {
                all.onSuccess {
                    val old = source
                    source = read.getOrThrow()
                    old?.let { s -> reader.execute { s.close() } }
                    sizes = it
                    val marks = marked
                    show(page.coerceIn(0, maxOf(0, it.size - 1)))
                    marked = marks
                    opened()
                }.onFailure(failed)
            }
        }
    }

    fun close() {
        val s = source
        source = null
        newest.incrementAndGet()
        reader.execute { s?.close() }
        reader.shutdown()
    }

    /** Goes to another page, seen as a whole. */
    fun show(to: Int) {
        if (to !in sizes.indices) return
        page = to
        marked = emptyList()
        place = whole()
        invalidate()
        sharpen(0)
        turned(to)
    }

    /** Goes to a page and puts a line round these [boxes] of it; [near]: they are brought as near as they can be seen together. */
    fun show(to: Int, boxes: List<DoubleArray>, near: Boolean) {
        show(to)
        if (page != to || boxes.isEmpty()) return
        marked = boxes
        if (!near) return
        val high = size().second
        val r = boxes.map { rect(it, high) }.reduce { a, b -> RectF(a).apply { union(b) } }
        // with as much of the drawing round them as tells where they are
        val k = minOf(width / (r.width() + AROUND), height / (r.height() + AROUND)).coerceIn(whole().k, whole().k * MOST)
        moveTo(Place(k, width / 2f - r.centerX() * k, height / 2f - r.centerY() * k))
    }

    /** A box in millimetres from the lower left corner as points from the upper left one. */
    private fun rect(b: DoubleArray, high: Float) = RectF((b[0] * POINTS).toFloat(), (high - b[3] * POINTS).toFloat(), (b[2] * POINTS).toFloat(), (high - b[1] * POINTS).toFloat())

    /** Width and height of a page, points. */
    fun pointsOf(page: Int): Pair<Float, Float> = sizes.getOrElse(page) { 595f to 842f }

    private fun size() = sizes.getOrElse(page) { 1f to 1f }

    /** The page as large as the view lets it be, in the middle. */
    private fun whole(): Place {
        val (w, h) = size()
        val rim = 10f * density
        val k = maxOf(0.01f, minOf((width - 2 * rim) / w, (height - 2 * rim) / h))
        return Place(k, (width - w * k) / 2, (height - h * k) / 2)
    }

    /** Draws what is seen now, once nothing has moved for [after] ms. */
    private fun sharpen(after: Long) {
        val number = newest.incrementAndGet()
        postDelayed({
            val s = source
            if (number != newest.get() || s == null || width == 0 || height == 0) return@postDelayed
            val (at, i, w, h) = Asked(place, page, width, height)
            reader.execute {
                if (number != newest.get()) return@execute
                val made = runCatching {
                    Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also { s.draw(i, it, at.matrix()) }
                }.getOrNull() ?: return@execute
                post {
                    if (number == newest.get() && page == i) {
                        shown = Shown(made, at, i)
                        invalidate()
                    }
                }
            }
        }, after)
    }

    private data class Asked(val at: Place, val page: Int, val width: Int, val height: Int)

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (sizes.isEmpty()) return
        place = whole()
        sharpen(0)
    }

    override fun onDraw(canvas: Canvas) {
        if (sizes.isEmpty()) return
        val (w, h) = size()
        canvas.drawRect(RectF(place.x, place.y, place.x + w * place.k, place.y + h * place.k), paper)
        val s = shown?.takeIf { it.page == page } ?: return
        // what was drawn for another place is seen through, larger or smaller, until the new picture is there
        val k = place.k / s.at.k
        val move = Matrix().apply {
            setScale(k, k)
            postTranslate(place.x - s.at.x * k, place.y - s.at.y * k)
        }
        canvas.save()
        canvas.clipRect(place.x, place.y, place.x + w * place.k, place.y + h * place.k)
        canvas.drawBitmap(s.bitmap, move, smooth)
        for (b in marked) {
            val r = rect(b, h)
            val rim = 5f * density
            canvas.drawRoundRect(RectF(place.x + r.left * place.k - rim, place.y + r.top * place.k - rim, place.x + r.right * place.k + rim, place.y + r.bottom * place.k + rim), rim, rim, ring)
        }
        canvas.restore()
    }

    // ---- fingers

    private fun moveTo(to: Place) {
        val (w, h) = size()
        // the page does not leave the view
        fun held(at: Float, long: Float, room: Int) = if (long <= room) (room - long) / 2 else at.coerceIn(room - long, 0f)
        place = to.copy(x = held(to.x, w * to.k, width), y = held(to.y, h * to.k, height))
        invalidate()
        sharpen(120)
    }

    private fun zoom(by: Float, x: Float, y: Float) {
        val k = (place.k * by).coerceIn(whole().k, whole().k * MOST)
        val f = k / place.k
        moveTo(Place(k, x - (x - place.x) * f, y - (y - place.y) * f))
    }

    private val isWhole: Boolean get() = place.k <= whole().k * 1.01f

    private val pinch = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(d: ScaleGestureDetector): Boolean {
            zoom(d.scaleFactor, d.focusX, d.focusY)
            return true
        }
    })

    private val finger = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent) = true

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, dx: Float, dy: Float): Boolean {
            if (!isWhole) moveTo(place.copy(x = place.x - dx, y = place.y - dy))
            return true
        }

        override fun onFling(e1: MotionEvent?, e2: MotionEvent, vx: Float, vy: Float): Boolean {
            if (isWhole && abs(vx) > abs(vy)) show(page + if (vx < 0) 1 else -1)
            return true
        }

        override fun onSingleTapConfirmed(e: MotionEvent): Boolean {
            val act = tapped ?: return false
            val (w, h) = size()
            val (x, y) = (e.x - place.x) / place.k to (e.y - place.y) / place.k
            if (sizes.isEmpty() || x < 0 || y < 0 || x > w || y > h) return false
            act(page, x / POINTS, (h - y) / POINTS, FINGER * density / place.k / POINTS)
            return true
        }

        override fun onDoubleTap(e: MotionEvent): Boolean {
            if (isWhole) zoom(3f, e.x, e.y) else moveTo(whole())
            return true
        }
    })

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        pinch.onTouchEvent(event)
        if (!pinch.isInProgress) finger.onTouchEvent(event)
        return true
    }

    private companion object {
        /** As near as this: a millimetre of paper is as wide as a finger. */
        const val MOST = 24f

        /** Points in a millimetre. */
        const val POINTS = 72.0 / 25.4

        /** Points of the page that stay in sight round what is shown. */
        const val AROUND = 220f

        /** Half of what a finger covers, dp. */
        const val FINGER = 16f
    }
}
