// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONObject

/**
 * C14.2 on the screen: the layers of walls as bands of colour where the section cuts them. The core gives the bands
 * of each layered wall (`section_bands`: a normal, the edges between the layers along it, their colours, in the
 * world); here they are packed into a float texture the fragment shader reads by the image id of the element:
 * [SLOT] texels per element, the first `(nx, ny, first edge, number of layers)`, then per layer `(its far edge, r, g,
 * b)`. Edges are relative to the model centre, as the vertices are.
 */
object SectionBands {
    const val MAX_LAYERS = 8
    const val SLOT = MAX_LAYERS + 1
    /** Elements per row of the texture: 2048 texels wide fits on every GLES 3.0 device. */
    const val PER_ROW = 2048 / SLOT

    class Packed(val data: FloatArray, val width: Int, val rows: Int, val walls: Int)

    /** `null` when no wall has bands. [idOf] gives the image id of a GlobalId, [centre] is the model centre. */
    fun pack(reply: JSONObject, centre: DoubleArray, idOf: (String) -> Int?): Packed? {
        val list = reply.optJSONArray("bands") ?: return null
        val slots = HashMap<Int, FloatArray>()
        for (i in 0 until list.length()) {
            val b = list.optJSONObject(i) ?: continue
            val id = idOf(b.optString("guid")) ?: continue
            val n = b.optJSONArray("normal") ?: continue
            val edges = b.optJSONArray("edges") ?: continue
            val rgb = b.optJSONArray("rgb") ?: continue
            val layers = rgb.length()
            if (layers < 1 || layers > MAX_LAYERS || edges.length() != layers + 1) continue
            val nx = n.optDouble(0)
            val ny = n.optDouble(1)
            val nz = n.optDouble(2)
            val shift = centre[0] * nx + centre[1] * ny + centre[2] * nz
            val slot = FloatArray(SLOT * 4)
            slot[0] = nx.toFloat()
            slot[1] = ny.toFloat()
            slot[2] = (edges.optDouble(0) - shift).toFloat()
            slot[3] = layers.toFloat()
            for (k in 0 until layers) {
                val c = rgb.optJSONArray(k) ?: continue
                val o = (k + 1) * 4
                slot[o] = (edges.optDouble(k + 1) - shift).toFloat()
                slot[o + 1] = c.optInt(0) / 255f
                slot[o + 2] = c.optInt(1) / 255f
                slot[o + 3] = c.optInt(2) / 255f
            }
            slots[id] = slot
        }
        if (slots.isEmpty()) return null
        val maxId = slots.keys.max()
        val rows = maxId / PER_ROW + 1
        val width = PER_ROW * SLOT
        val data = FloatArray(width * rows * 4)
        for ((id, slot) in slots) {
            val at = ((id / PER_ROW) * width + (id % PER_ROW) * SLOT) * 4
            slot.copyInto(data, at)
        }
        return Packed(data, width, rows, slots.size)
    }
}
