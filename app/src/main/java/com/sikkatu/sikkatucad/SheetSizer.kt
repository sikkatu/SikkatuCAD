// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Paint
import android.os.Handler
import android.os.Looper
import kotlin.math.cos
import kotlin.math.sin

/**
 * The sizes along the lines ([SheetSizes]) for the frames of the canvas. Those of a crowded drawing take longer than a frame
 * may last, so they are laid out on a thread, and are there as soon as the sheet rests. For the UI thread, like the canvas
 * it belongs to; [ready] is called there too.
 */
internal class SheetSizer(private val context: Context, private val letters: Paint, private val ready: () -> Unit) {

    /** What the sizes are laid out for. [bounds]: the drawing as a whole; [marks]: what is written on the sheet already. */
    class Want(
        val doc: DxfDocument, val look: SheetLook, val bounds: RectBounds, val place: SheetPlace, val visible: IntArray, val marks: List<MarkBox>,
    ) {
        /** The same lines are measured. */
        fun sameDrawing(o: Want) = doc === o.doc && look == o.look && bounds == o.bounds

        fun same(o: Want) = sameDrawing(o) && place == o.place && marks == o.marks
    }

    /** The lines that are measured, listed once for a drawing. */
    private class Listed(val want: Want, val sizes: SheetSizes)

    private class Done(val want: Want, val sizes: List<SheetSize>)

    private val main = Handler(Looper.getMainLooper())
    private val lettersThere = Paint(letters) // of the thread
    private val dp = context.resources.displayMetrics.density
    private var listed: Listed? = null
    @Volatile private var listedThere: Listed? = null
    private var wanted: Want? = null
    private var done: Done? = null
    private var working = false

    /** The sizes for [want]; of a crowded drawing none until they are laid out, unless the caller has to have them [atOnce]. */
    fun of(want: Want, atOnce: Boolean): List<SheetSize> {
        if (atOnce || want.doc.entities.size <= SheetPicture.CROWD) {
            val l = listed?.takeIf { it.want.sameDrawing(want) } ?: Listed(want, list(want)).also { listed = it }
            return layOut(want, l.sizes, letters)
        }
        done?.let { if (it.want.same(want)) return it.sizes }
        wanted = want
        start()
        return emptyList()
    }

    /** No sizes are shown: the memory goes back. */
    fun forget() {
        listed = null
        listedThere = null
        wanted = null
        done = null
    }

    private fun start() {
        val want = wanted ?: return
        if (working) return
        working = true
        SheetPicture.THREAD.execute {
            val sizes = runCatching {
                val l = listedThere?.takeIf { it.want.sameDrawing(want) } ?: Listed(want, list(want)).also { listedThere = it }
                layOut(want, l.sizes, lettersThere)
            }
            main.post {
                working = false
                if (wanted == null) return@post
                done = Done(want, sizes.getOrDefault(emptyList()))
                if (wanted !== want) start() // the sheet has moved on
                ready()
            }
        }
    }

    private fun list(want: Want): SheetSizes {
        val doc = want.doc
        val b = want.bounds
        val sketch = HouseSketch.isSketch(doc.entityCountByLayer.keys)
        val measured = doc.entities.filter { want.look.isPlain(it) && (!sketch || HouseSketch.isMeasured(it.layer)) }
        val say: Say = { id, args -> context.getString(id, *args) }
        val length = { v: Double -> DrawingUnits.length(v, doc.units, say) }
        val number = { v: Double -> DrawingUnits.along(v, doc.units) }
        val whole = if (doc.entities.isEmpty()) emptyList()
        else SheetSizes.wholeOf(b, context.getString(R.string.s0011, length(b.width)), context.getString(R.string.s0012, length(b.height)))
        val rounds = measured.mapNotNull {
            when (it) {
                is DxfArc -> SheetSizes.Round(it.center, it.radius, it.startAngle, SheetPainter.sweepOf(it))
                is DxfCircle -> SheetSizes.Round(it.center, it.radius, 0.0, 360.0)
                else -> null
            }
        }
        return SheetSizes(SheetSizes.sidesOf(measured, Point2((b.minX + b.maxX) / 2, (b.minY + b.maxY) / 2)), rounds, whole, number) { r ->
            if (r.sweep >= 359.9) "\u2300 ${number(r.radius * 2)}"
            else context.getString(R.string.s0013, number(r.radius), number(r.radius * Math.toRadians(r.sweep)))
        }
    }

    /** Beside what is written already and beside the texts of the drawing that are seen. */
    private fun layOut(want: Want, sizes: SheetSizes, letters: Paint): List<SheetSize> {
        val screen = SheetScreen.of(want.place, dp, letters, sized = true)
        return sizes.on(screen, want.marks + textsOf(want, screen))
    }

    /** What the texts of the drawing that can be read take on the screen. */
    private fun textsOf(want: Want, screen: SheetScreen): List<MarkBox> = want.visible.asSequence()
        .map { want.doc.entities[it] }
        .filterIsInstance<DxfText>()
        .filter { DrawingText.look(it.height * screen.pxPerUnit) == DrawingText.Look.LETTERS && want.look.isPlain(it) }
        .map { t ->
            val (x, y) = screen.at(t.position)
            val w = screen.rowWidth(t.text, t.height, t.width)
            val h = (t.height * screen.pxPerUnit).toFloat()
            val a = Math.toRadians(-t.rotationDegrees)
            val (c, s) = Pair(cos(a).toFloat(), sin(a).toFloat())
            val xs = listOf(x, x + w * c, x + h * s, x + w * c + h * s)
            val ys = listOf(y, y + w * s, y - h * c, y + w * s - h * c)
            MarkBox(xs.min(), ys.min(), xs.max(), ys.max())
        }
        .filter { it.right > 0f && it.bottom > 0f && it.left < screen.width && it.top < screen.height }
        .toList()
}
