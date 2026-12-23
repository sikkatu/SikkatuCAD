// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject

/** One shape of what the core found under a touch, in drawing units (`pick_at` with `geom`). */
sealed interface PickShape {
    class Line(val x0: Double, val y0: Double, val x1: Double, val y1: Double) : PickShape

    /** [xy] is x, y, x, y ... */
    class Poly(val xy: DoubleArray, val closed: Boolean) : PickShape

    class Circle(val x: Double, val y: Double, val r: Double) : PickShape

    /** Angles in degrees, counter-clockwise; equal angles are a full turn. */
    class Arc(val x: Double, val y: Double, val r: Double, val a0: Double, val a1: Double) : PickShape

    class Dot(val x: Double, val y: Double) : PickShape

    /** Letters that start at ([x], [y]), capitals [height] high, turned by [degrees]; [width] is what the row takes. */
    class Words(val x: Double, val y: Double, val text: String, val height: Double, val degrees: Double, val width: Double?) : PickShape

    companion object {
        /** The shapes as the core writes them (`geom` of `pick_at`, `gone` and `come` of `preview`). */
        fun listOf(a: JSONArray?): List<PickShape> {
            if (a == null) return emptyList()
            val out = ArrayList<PickShape>(a.length())
            for (i in 0 until a.length()) {
                val s = a.optJSONObject(i) ?: continue
                val p = s.optJSONArray("p")
                val c = s.optJSONArray("c")
                when (s.optString("k")) {
                    "line" -> if (p != null && p.length() >= 4) {
                        out += Line(p.optDouble(0), p.optDouble(1), p.optDouble(2), p.optDouble(3))
                    }
                    "poly" -> if (p != null && p.length() >= 4) {
                        out += Poly(DoubleArray(p.length() / 2 * 2) { p.optDouble(it) }, s.optBoolean("closed", false))
                    }
                    "circle" -> if (c != null && c.length() >= 2) {
                        out += Circle(c.optDouble(0), c.optDouble(1), s.optDouble("r"))
                    }
                    "arc" -> if (c != null && c.length() >= 2) {
                        out += Arc(c.optDouble(0), c.optDouble(1), s.optDouble("r"), s.optDouble("a0"), s.optDouble("a1"))
                    }
                    "point" -> if (p != null && p.length() >= 2) {
                        out += Dot(p.optDouble(0), p.optDouble(1))
                    }
                    "text" -> if (p != null && p.length() >= 2) {
                        out += Words(p.optDouble(0), p.optDouble(1), s.optString("s"), s.optDouble("h"), s.optDouble("rot"), s.optDouble("w").takeIf { it.isFinite() })
                    }
                }
            }
            return out
        }
    }
}

/**
 * What the core found under a touch (`pick_at`), or what a program asked to show: the object to outline on the
 * canvas. The canvas knows nothing of how it was found (stage С7: picking and snapping are in Rust).
 */
class Picked(
    val handle: String,
    val kind: String,
    val layer: String?,
    val guid: String?,
    /** `[minX, minY, maxX, maxY]` in drawing units, or null. */
    val box: DoubleArray?,
    val shapes: List<PickShape>,
    /** The core cut the shapes short (a very big entity): the box is outlined as well. */
    val truncated: Boolean = false,
) {
    /** Outline the box: there is nothing better to draw, or what there is was cut short. */
    val outlineBox: Boolean get() = box != null && (shapes.isEmpty() || truncated)

    companion object {
        /** A box and nothing else: what is known of an element a program asked to show. */
        fun ofBox(handle: String, kind: String, layer: String?, minX: Double, minY: Double, maxX: Double, maxY: Double) =
            Picked(handle, kind, layer, null, doubleArrayOf(minX, minY, maxX, maxY), emptyList())

        /** A closed outline that is known already: a room of a sketch, touched in its middle or by its name. */
        fun ofOutline(handle: String, pts: List<Point2>) =
            Picked(handle, "LWPOLYLINE", null, null, null, listOf(PickShape.Poly(pts.flatMap { listOf(it.x, it.y) }.toDoubleArray(), closed = true)))

        /** One entry of the `hits` of `pick_at` (asked with `geom: true`); null when it names nothing. */
        fun fromHit(hit: JSONObject?): Picked? {
            if (hit == null) return null
            val handle = hit.optString("h").takeIf { it.isNotBlank() } ?: return null
            val box = hit.optJSONArray("bbox")?.takeIf { it.length() >= 4 }?.let { b ->
                DoubleArray(4) { b.optDouble(it) }.takeIf { v -> v.all { x -> x.isFinite() } }
            }
            return Picked(
                handle = handle,
                kind = hit.optString("ty"),
                layer = if (hit.isNull("layer")) null else hit.optString("layer"),
                guid = if (hit.isNull("g")) null else hit.optString("g").takeIf { it.isNotBlank() },
                box = box,
                shapes = PickShape.listOf(hit.optJSONArray("geom")),
                truncated = hit.optBoolean("geom_truncated", false),
            )
        }
    }
}
