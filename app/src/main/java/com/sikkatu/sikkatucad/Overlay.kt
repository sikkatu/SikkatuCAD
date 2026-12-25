// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * What the 3D view draws over the model, apart from the model itself: the points and lines of a measurement, the ghost of an
 * element that is carried, the small window with the numbers at the finger. The items are given in the space of the model
 * (centre-relative, like the vertex buffer) or on the screen; [OverlayProjector] turns them into pixels for the camera as it
 * is at this frame, so they follow the view when it is orbited. A route that is laid out with taps (the next stage) and the
 * place where a ready element would stand use the same layer. Pure Kotlin, unit-tested on the JVM.
 */
sealed class OverlayItem {
    /** A polyline (or an outline, [closed]; [fill]: its inside is tinted too) through points of the model. */
    class Poly(val points: List<DoubleArray>, val style: Int, val closed: Boolean = false, val fill: Boolean = false) : OverlayItem()

    /** A marker at a point of the model. */
    class Dot(val at: DoubleArray, val style: Int) : OverlayItem()

    /** A small window with [text] at a pixel of the view ([x], [y]: the finger; the window stands above it). */
    class Tag(val text: String, val x: Float, val y: Float) : OverlayItem()

    /** A short word written beside a point of the model (the name of an axis at its end), in the colour of [style]. */
    class Label(val at: DoubleArray, val text: String, val style: Int) : OverlayItem()

    /** The pin of a note on an element of the model, with its [number]. */
    class Pin(val at: DoubleArray, val number: Int, val guid: String) : OverlayItem()
}

/** How an item looks; the view maps these to paints. */
object OverlayStyle {
    /** The points and lines of a measurement. */
    const val MEASURE = 0

    /** The element that is carried, where it would stand. */
    const val GHOST = 1

    /** A guide: the line along which something moves (up and down for Z, the way from where it was). */
    const val GUIDE = 2

    /** What is being placed or laid out, not yet in the model. */
    const val PREVIEW = 3

    /** The point under the finger, before it is put down. */
    const val AIM = 4

    /** The place of a cut while it is moved. */
    const val CUT = 5

    /** The number of an element, written on it. */
    const val NUMBER = 6

    /** The number of a note, on its pin. */
    const val PIN = 7

    /** An axis of the building, and its tag in a circle. */
    const val AXIS = 8
}

/** [xy]: pixel pairs; [dot]: one marker at the first pair. */
class ScreenShape(val xy: FloatArray, val style: Int, val closed: Boolean, val fill: Boolean, val dot: Boolean)

/** [plain]: a word beside the point in the colour of [style] (a [OverlayItem.Label]), not a window above the finger. */
class ScreenTag(val text: String, val x: Float, val y: Float, val plain: Boolean = false, val style: Int = OverlayStyle.MEASURE)

class ScreenOverlay(val shapes: List<ScreenShape>, val tags: List<ScreenTag>) {
    val isEmpty: Boolean get() = shapes.isEmpty() && tags.isEmpty()

    companion object {
        val EMPTY = ScreenOverlay(emptyList(), emptyList())
    }
}

object OverlayProjector {

    /**
     * The items as pixels. A point behind the camera cuts a polyline there (what is in front stays); an item with nothing
     * in front of the camera is left out.
     */
    fun project(items: List<OverlayItem>, cam: OrbitCamera, widthPx: Int, heightPx: Int): ScreenOverlay {
        if (items.isEmpty() || widthPx <= 0 || heightPx <= 0) return ScreenOverlay.EMPTY
        val shapes = ArrayList<ScreenShape>()
        val tags = ArrayList<ScreenTag>()
        for (item in items) {
            when (item) {
                is OverlayItem.Dot -> {
                    val p = cam.project(item.at[0], item.at[1], item.at[2], widthPx, heightPx) ?: continue
                    shapes.add(ScreenShape(floatArrayOf(p[0].toFloat(), p[1].toFloat()), item.style, closed = false, fill = false, dot = true))
                }
                is OverlayItem.Poly -> {
                    // a run of visible points becomes one shape; a hidden point ends the run
                    var run = ArrayList<Float>()
                    var whole = true
                    fun flush(last: Boolean) {
                        if (run.size >= 4) {
                            shapes.add(ScreenShape(run.toFloatArray(), item.style, closed = item.closed && whole && last, fill = item.fill && whole && last, dot = false))
                        }
                        run = ArrayList()
                    }
                    for (pt in item.points) {
                        val p = cam.project(pt[0], pt[1], pt[2], widthPx, heightPx)
                        if (p == null) {
                            whole = false
                            flush(false)
                        } else {
                            run.add(p[0].toFloat())
                            run.add(p[1].toFloat())
                        }
                    }
                    flush(true)
                }
                is OverlayItem.Pin -> {
                    val p = cam.project(item.at[0], item.at[1], item.at[2], widthPx, heightPx) ?: continue
                    tags.add(ScreenTag("${item.number}", p[0].toFloat(), p[1].toFloat(), plain = true, style = OverlayStyle.PIN))
                }
                is OverlayItem.Tag -> tags.add(ScreenTag(item.text, item.x, item.y))
                is OverlayItem.Label -> {
                    val p = cam.project(item.at[0], item.at[1], item.at[2], widthPx, heightPx) ?: continue
                    tags.add(ScreenTag(item.text, p[0].toFloat(), p[1].toFloat(), plain = true, style = item.style))
                }
            }
        }
        return if (shapes.isEmpty() && tags.isEmpty()) ScreenOverlay.EMPTY else ScreenOverlay(shapes, tags)
    }

    /** The twelve edges of the box [lo]..[hi], moved by ([dx], [dy], [dz]): the ghost of an element that is carried. */
    fun boxEdges(lo: FloatArray, hi: FloatArray, dx: Double, dy: Double, dz: Double, style: Int): List<OverlayItem> {
        fun c(i: Int, j: Int, k: Int) = doubleArrayOf(
            (if (i == 0) lo[0] else hi[0]) + dx,
            (if (j == 0) lo[1] else hi[1]) + dy,
            (if (k == 0) lo[2] else hi[2]) + dz,
        )
        val bottom = OverlayItem.Poly(listOf(c(0, 0, 0), c(1, 0, 0), c(1, 1, 0), c(0, 1, 0)), style, closed = true)
        val top = OverlayItem.Poly(listOf(c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)), style, closed = true)
        val posts = listOf(0 to 0, 1 to 0, 1 to 1, 0 to 1).map { (i, j) -> OverlayItem.Poly(listOf(c(i, j, 0), c(i, j, 1)), style) }
        return listOf(bottom, top) + posts
    }
}
