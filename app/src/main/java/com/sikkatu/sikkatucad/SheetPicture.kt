// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.os.Handler
import android.os.Looper
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors

/**
 * A crowded sheet: tens of thousands of objects on the screen at once take longer to draw than a frame may last. They are
 * painted on a thread of their own into a picture a little larger than the screen, and the canvas shows the picture,
 * moved and stretched to where the sheet is now: the finger is followed at once, and the lines are sharp again when the
 * next picture is ready.
 *
 * For the UI thread, like the canvas it belongs to; [ready] is called there too.
 */
internal class SheetPicture(context: Context, private val ready: () -> Unit) {

    /** What a picture is of. */
    private class Want(val doc: DxfDocument, val look: SheetLook, val screen: SheetPlace) {
        /** The place of the sheet on the picture, which has a margin around the screen. */
        val place = screen.copy(
            x0 = screen.x0 + screen.width / MARGIN, y0 = screen.y0 + screen.height / MARGIN,
            width = screen.width + 2 * (screen.width / MARGIN), height = screen.height + 2 * (screen.height / MARGIN),
        )

        fun sameSheet(o: Want) = doc === o.doc && look == o.look
    }

    private class Done(val want: Want, val bitmap: Bitmap)

    private val painter = SheetPainter(context) // of the thread
    private val main = Handler(Looper.getMainLooper())
    private var done: Done? = null
    private var spare: Bitmap? = null
    private var working = false

    /** What the screen shows now; the thread looks here whether anybody still needs what it paints. */
    @Volatile private var wanted: Want? = null

    /** There is no memory for a picture: the canvas draws the objects itself, however long it takes. */
    var refused = false
        private set

    private val stretched = Paint(Paint.FILTER_BITMAP_FLAG)
    private val matrix = Matrix()

    /** The document of the picture that is there; null when there is none. */
    val document: DxfDocument? get() = done?.want?.doc

    /** Shows the sheet as [screen] has it, as far as it is painted, and has the rest painted. */
    fun draw(canvas: Canvas, doc: DxfDocument, look: SheetLook, screen: SheetPlace) {
        val want = Want(doc, look, screen)
        wanted = want
        val have = done
        if (have != null) {
            val f = (screen.k / have.want.place.k).toFloat()
            matrix.setScale(f, f)
            matrix.postTranslate((screen.x0 - have.want.place.x0 * f).toFloat(), (screen.y0 - have.want.place.y0 * f).toFloat())
            canvas.drawBitmap(have.bitmap, matrix, stretched.takeIf { f != 1f })
        }
        if (have == null || !have.want.sameSheet(want) || !covers(have.want.place, screen)) start()
    }

    /** The picture is as sharp as the screen and leaves no edge of it bare. */
    private fun covers(p: SheetPlace, screen: SheetPlace): Boolean {
        if (p.k != screen.k) return false
        val dx = screen.x0 - p.x0
        val dy = screen.y0 - p.y0
        return dx <= 0 && dy <= 0 && dx + p.width >= screen.width && dy + p.height >= screen.height
    }

    /** The sheet is not crowded any more, or it is gone: the memory goes back. */
    fun forget() {
        wanted = null
        done = null
        spare = null
    }

    private fun start() {
        val want = wanted ?: return
        if (working || refused) return
        working = true
        val into = spare?.takeIf { it.width == want.place.width && it.height == want.place.height }
        spare = null
        THREAD.execute {
            val painted = runCatching { paint(want, into) }
            main.post { finished(want, painted) }
        }
    }

    /** On the thread. Null when nobody waits for it any more. */
    private fun paint(want: Want, into: Bitmap?): Bitmap? {
        val place = want.place
        val bitmap = into?.apply { eraseColor(Color.TRANSPARENT) } ?: Bitmap.createBitmap(place.width, place.height, Bitmap.Config.ARGB_8888)
        val which = want.doc.index.within(place.seen(EDGE_PX))
        val stop = { wanted?.sameSheet(want) != true }
        painter.paint(Canvas(bitmap), want.doc, which, want.look, place, stop)
        return bitmap.takeIf { !stop() }
    }

    private fun finished(want: Want, painted: Result<Bitmap?>) {
        working = false
        refused = painted.exceptionOrNull() is OutOfMemoryError
        val bitmap = painted.getOrNull()
        val now = wanted
        if (now == null) {
            if (refused) ready()
            return
        }
        if (bitmap != null) {
            spare = done?.bitmap
            done = Done(want, bitmap)
        } else if (!refused && painted.isSuccess) {
            start() // it broke off: another sheet is on the screen by now
        }
        ready() // the canvas draws it, and asks for the next one if the sheet has moved on meanwhile
    }

    companion object {
        /** The margin of the picture is this part of the screen on every side. */
        private const val MARGIN = 8

        /** An object this far, pixels, from the edge may still reach over it with its thickness. */
        const val EDGE_PX = 48.0

        /** More objects than this on the screen make a sheet crowded. */
        const val CROWD = 10_000

        /** One for the app: there is one canvas with a drawing at a time. The sizes of a crowded one are laid out here too. */
        val THREAD: ExecutorService = Executors.newSingleThreadExecutor { r ->
            Thread(r, "sikkatu-sheet").apply {
                isDaemon = true
                priority = Thread.NORM_PRIORITY - 1
            }
        }
    }
}
