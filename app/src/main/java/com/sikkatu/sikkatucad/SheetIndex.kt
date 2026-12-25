// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/** Where the sheet is on the screen: [k] pixels to a unit of the drawing, and the pixel of its zero point. */
data class SheetPlace(val k: Double, val x0: Double, val y0: Double, val width: Int, val height: Int) {
    fun x(x: Double): Float = (x * k + x0).toFloat()

    fun y(y: Double): Float = (y0 - y * k).toFloat()

    /** The part of the drawing that is seen, and [px] pixels more on every side. */
    fun seen(px: Double): RectBounds = RectBounds((-px - x0) / k, (y0 - height - px) / k, (width + px - x0) / k, (y0 + px) / k)
}

/**
 * The boxes of the objects of a drawing, so that a frame passes over those that are not on the screen without looking at
 * them. A box may be larger than the object (a text is as wide as its widest font), never smaller.
 */
class SheetIndex(entities: List<DxfEntity>) {
    private val boxes = DoubleArray(entities.size * 4)

    init {
        entities.forEachIndexed { i, e -> put(i, e) }
    }

    val size: Int get() = boxes.size / 4

    /** The numbers of the objects that [area] touches, in their order. */
    fun within(area: RectBounds): IntArray {
        val found = IntArray(size)
        var n = 0
        for (i in 0 until size) {
            val b = i * 4
            if (boxes[b] <= area.maxX && boxes[b + 1] <= area.maxY && boxes[b + 2] >= area.minX && boxes[b + 3] >= area.minY) found[n++] = i
        }
        return found.copyOf(n)
    }

    /** Whether the object [i] has something in [area]. */
    fun touches(i: Int, area: RectBounds): Boolean {
        val b = i * 4
        return boxes[b] <= area.maxX && boxes[b + 1] <= area.maxY && boxes[b + 2] >= area.minX && boxes[b + 3] >= area.minY
    }

    private fun put(i: Int, e: DxfEntity) {
        var x0 = Double.POSITIVE_INFINITY
        var y0 = Double.POSITIVE_INFINITY
        var x1 = Double.NEGATIVE_INFINITY
        var y1 = Double.NEGATIVE_INFINITY
        fun grow(x: Double, y: Double, by: Double = 0.0) {
            if (x - by < x0) x0 = x - by
            if (y - by < y0) y0 = y - by
            if (x + by > x1) x1 = x + by
            if (y + by > y1) y1 = y + by
        }
        when (e) {
            is DxfLine -> {
                grow(e.start.x, e.start.y)
                grow(e.end.x, e.end.y)
            }
            is DxfPolyline -> e.points.forEach { grow(it.x, it.y, e.geomWidth / 2) }
            is DxfCircle -> grow(e.center.x, e.center.y, e.radius)
            is DxfArc -> grow(e.center.x, e.center.y, e.radius)
            // turned any way, and in a font whose every letter is as wide as its widest
            is DxfText -> grow(e.position.x, e.position.y, maxOf(e.width ?: 0.0, e.text.length * e.height * 1.6) + 2 * e.height)
            is DxfPoint -> grow(e.position.x, e.position.y)
            is DxfFace -> e.points.forEach { grow(it.x, it.y) }
            is DxfPicture -> e.edge.forEach { grow(it.x, it.y) }
            is DxfFill -> e.loops.forEach { loop -> loop.forEach { grow(it.x, it.y) } }
        }
        val b = i * 4
        boxes[b] = x0
        boxes[b + 1] = y0
        boxes[b + 2] = x1
        boxes[b + 3] = y1
    }
}
