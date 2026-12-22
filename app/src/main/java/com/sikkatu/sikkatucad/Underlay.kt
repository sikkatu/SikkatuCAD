// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.round
import kotlin.math.sin
import org.json.JSONObject

/**
 * A picture under the drawing to draw over: a photo or a scan of a plan, a page of a PDF. It belongs to the screen, not
 * to the file of the drawing: Sikkatu and other programs get the lines, not the photo.
 *
 * A pixel is [unit] drawing units wide; [corner] is where the upper left corner of the picture lies, and [angle] how far
 * the picture is turned about it, degrees counter-clockwise. A house has a plan for every storey, so has a sketch.
 */
data class Underlay(
    val storey: Int,
    /** The file of the picture, beside the list of a drawing's pictures ([UnderlayStore]). */
    val image: String,
    val width: Int,
    val height: Int,
    val corner: Point2,
    val unit: Double,
    val angle: Double = 0.0,
    /** Per cent. */
    val opacity: Int = 60,
    /** White lines on black in place of black ones on white: the sheet of the app is dark and its lines are light. */
    val negative: Boolean = false,
    val shown: Boolean = true,
    /** The person said how long something on it is ([scaledBy]). */
    val scaled: Boolean = false,
    /** What it was made from, when the plans of other storeys come from there too (a PDF); empty: a picture by itself. */
    val source: String = "",
) {
    /** Where the pixel ([u] to the right, [v] down) of the picture lies in the drawing. */
    fun toSheet(u: Double, v: Double): Point2 = turned(u * unit, -v * unit, angle).let { Point2(corner.x + it.x, corner.y + it.y) }

    val corners: List<Point2>
        get() = listOf(toSheet(0.0, 0.0), toSheet(width.toDouble(), 0.0), toSheet(width.toDouble(), height.toDouble()), toSheet(0.0, height.toDouble()))

    val bounds: RectBounds
        get() = corners.let { c -> RectBounds(c.minOf { it.x }, c.minOf { it.y }, c.maxOf { it.x }, c.maxOf { it.y }) }

    fun movedBy(dx: Double, dy: Double): Underlay = copy(corner = Point2(corner.x + dx, corner.y + dy))

    /** Turned by [degrees], counter-clockwise, about its middle. */
    fun turnedBy(degrees: Double): Underlay {
        val c = toSheet(width / 2.0, height / 2.0)
        val d = turned(corner.x - c.x, corner.y - c.y, degrees)
        return copy(corner = Point2(c.x + d.x, c.y + d.y), angle = angle + degrees)
    }

    /**
     * The place of this picture for another one of the same paper: the plans of the storeys are pages of one size, drawn to
     * one scale, and most often one over the other. Null when nothing is known of the scale or the papers differ.
     */
    fun placeFor(other: Underlay): Underlay? =
        if (!scaled || source.isEmpty() || source != other.source || width != other.width || height != other.height) null
        else other.copy(corner = corner, unit = unit, angle = angle, scaled = true)

    /**
     * The points [a] and [b] of the drawing lie on things of the picture that are [length] apart: the picture grows or
     * shrinks about [a] until they are. With [level] it is turned too, so that the line between them runs along the
     * nearest axis (a photo is never quite straight). Null when the two are one point.
     */
    fun scaledBy(a: Point2, b: Point2, length: Double, level: Boolean = false): Underlay? {
        val now = hypot(b.x - a.x, b.y - a.y)
        if (now <= 0.0 || !(length > 0.0) || !length.isFinite()) return null
        val k = length / now
        val turn = if (level) -slope(a, b) else 0.0
        val c = turned((corner.x - a.x) * k, (corner.y - a.y) * k, turn)
        return copy(corner = Point2(a.x + c.x, a.y + c.y), unit = unit * k, angle = angle + turn, scaled = true)
    }

    fun toJson(): JSONObject = JSONObject()
        .put("storey", storey).put("image", image).put("width", width).put("height", height)
        .put("x", corner.x).put("y", corner.y).put("unit", unit).put("angle", angle)
        .put("opacity", opacity).put("negative", negative).put("shown", shown).put("scaled", scaled).put("source", source)

    companion object {
        /** The least and the most a slider gives. */
        val OPACITY = 10..100

        private fun turned(x: Double, y: Double, degrees: Double): Point2 {
            val r = Math.toRadians(degrees)
            return Point2(x * cos(r) - y * sin(r), x * sin(r) + y * cos(r))
        }

        /** How far the line from [a] to [b] is from the nearest axis, degrees, -45 to 45. */
        fun slope(a: Point2, b: Point2): Double {
            val d = Math.toDegrees(atan2(b.y - a.y, b.x - a.x))
            return d - round(d / 90.0) * 90.0
        }

        /** A line that is this near an axis was meant to be on it. */
        fun nearlyLevel(a: Point2, b: Point2): Boolean = abs(slope(a, b)) in 0.05..15.0

        /** A new picture of [width] x [height] pixels in the middle of [view]: it fills nine tenths of it. */
        fun placed(storey: Int, image: String, width: Int, height: Int, view: RectBounds, negative: Boolean): Underlay {
            val unit = 0.9 * minOf(view.width / width, view.height / height)
            val corner = Point2((view.minX + view.maxX - width * unit) / 2, (view.minY + view.maxY + height * unit) / 2)
            return Underlay(storey, image, width, height, corner, unit, negative = negative)
        }

        fun of(o: JSONObject): Underlay? {
            val u = Underlay(
                storey = o.optInt("storey", 1), image = o.optString("image"), width = o.optInt("width"), height = o.optInt("height"),
                corner = Point2(o.optDouble("x"), o.optDouble("y")), unit = o.optDouble("unit"), angle = o.optDouble("angle", 0.0),
                opacity = o.optInt("opacity", 60).coerceIn(OPACITY), negative = o.optBoolean("negative"),
                shown = o.optBoolean("shown", true), scaled = o.optBoolean("scaled"), source = o.optString("source"),
            )
            val whole = u.width > 0 && u.height > 0 && u.unit > 0.0 && listOf(u.unit, u.corner.x, u.corner.y, u.angle).all { it.isFinite() }
            return u.takeIf { whole && it.image.isNotEmpty() && '/' !in it.image }
        }
    }
}
