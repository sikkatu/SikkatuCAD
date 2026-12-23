// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * What a calculation puts over a model, as the core sends it (format SKLY, `layer.rs`): solid bodies, translucent ones and
 * lines that are not elements of the model. The loads of a house are the first of the kind. Pure Kotlin, no Android
 * classes: unit-tested on the JVM; [LayerPainter] draws it.
 *
 * Vertex layout ([STRIDE] bytes, little-endian): float x, y, z relative to [centre] | uint id of the thing, 0 = none |
 * ubyte r, g, b, a | float metres along a stream, below zero where there is none. First the [solids], then the [veils],
 * then the [lines], each a number of vertices.
 */
class SceneLayer private constructor(val centre: DoubleArray, val data: ByteBuffer, val solids: Int, val veils: Int, val lines: Int) {

    val vertices: Int get() = solids + veils + lines

    /** The middle of each translucent triangle. */
    private val middles = FloatArray(veils).also { m ->
        for (t in 0 until veils / 3) {
            for (k in 0..2) m[t * 3 + k] = (0..2).sumOf { data.getFloat((solids + t * 3 + it) * STRIDE + k * 4).toDouble() }.toFloat() / 3
        }
    }

    /** The heights that translucent triangles lie flat at, millimetres. */
    private val planes: IntArray

    /** Where each triangle is among the [planes]: an odd number on one, an even one between two. */
    private val levels: IntArray

    init {
        fun mm(z: Float) = Math.round(z * 1000)
        val flat = BooleanArray(veils / 3) { t -> (1..2).all { mm(height(t, it)) == mm(height(t, 0)) } }
        planes = flat.indices.filter { flat[it] }.map { mm(middles[it * 3 + 2]) }.distinct().sorted().toIntArray()
        levels = IntArray(veils / 3) { t ->
            val at = planes.binarySearch(mm(middles[t * 3 + 2]))
            2 * (if (at >= 0) at else -at - 1) + if (flat[t]) 1 else 0
        }
    }

    private fun height(triangle: Int, corner: Int) = data.getFloat((solids + triangle * 3 + corner) * STRIDE + 8)

    /**
     * The numbers of the translucent vertices in the order that they are drawn in, for the camera of [view] (column by
     * column): what is nearer lies over what is behind it. By their middles alone large triangles that lie on each other come
     * out in patches, so what lies flat goes by its height, as it is seen from the eye, and only what stands between two such
     * planes goes by its distance. `layer.rs` of the core does the same.
     */
    fun farFirst(view: FloatArray): IntArray {
        val eye = -(view[8] * view[12] + view[9] * view[13] + view[10] * view[14])
        val top = 2 * planes.size + 1
        // the eye looks down its z: the farther, the smaller; the number of the triangle rides in the lowest bits
        val keys = LongArray(veils / 3) { t ->
            val level = if (middles[t * 3 + 2] <= eye) levels[t] else top - levels[t]
            val z = view[2] * middles[t * 3] + view[6] * middles[t * 3 + 1] + view[10] * middles[t * 3 + 2]
            (minOf(level, 2047).toLong() shl 52) or ((sortable(z).toLong() - Int.MIN_VALUE shr 4) shl 24) or t.toLong()
        }
        keys.sort()
        val out = IntArray(keys.size * 3)
        for ((i, k) in keys.withIndex()) for (j in 0..2) out[i * 3 + j] = solids + (k and 0xFFFFFFL).toInt() * 3 + j
        return out
    }

    /** A number whose order as an integer is that of the floats. */
    private fun sortable(x: Float): Int = x.toRawBits().let { it xor ((it shr 31) and 0x7FFFFFFF) }

    companion object {
        const val STRIDE = 24
        private const val HEADER = 48
        private const val MAGIC = 0x594C4B53 // "SKLY"

        /** The bit that tells the things of a layer from the elements of the model in the answer to a tap. */
        const val PICKED = 0x800000

        fun parse(bytes: ByteArray): SceneLayer {
            require(bytes.size >= HEADER) { "bad_skly: ${bytes.size} bytes is shorter than the header" }
            val b = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            require(b.getInt(0) == MAGIC && b.getInt(4) == 1 && b.getInt(20) == STRIDE) { "bad_skly: not a layer of version 1" }
            val n = List(3) { b.getInt(8 + it * 4) }
            require(n.all { it >= 0 } && n[0] % 3 == 0 && n[1] % 3 == 0 && n[2] % 2 == 0) { "bad_skly: broken counts $n" }
            require(HEADER + n.sumOf { it.toLong() } * STRIDE == bytes.size.toLong()) { "bad_skly: ${bytes.size} bytes for $n" }
            val data = ByteBuffer.allocateDirect(bytes.size - HEADER).order(ByteOrder.LITTLE_ENDIAN)
            data.put(bytes, HEADER, bytes.size - HEADER).position(0)
            return SceneLayer(DoubleArray(3) { b.getDouble(24 + it * 8) }, data, n[0], n[1], n[2])
        }
    }
}
