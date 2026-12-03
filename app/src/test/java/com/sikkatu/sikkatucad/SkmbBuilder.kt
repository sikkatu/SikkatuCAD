// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Builds `mesh_buffers` (SKMB v1) blobs for the tests, byte for byte as `view.rs` writes them. */
class SkmbBuilder(private val centre: DoubleArray = doubleArrayOf(0.0, 0.0, 0.0)) {

    class El(
        val id: Int,
        val positions: FloatArray,
        val indices: IntArray,
        val lines: FloatArray = FloatArray(0),
        val flags: Int = 0,
        val rgba: FloatArray = floatArrayOf(0.5f, 0.5f, 0.5f, 1f),
        val matrix: FloatArray = IDENTITY,
    )

    private val els = ArrayList<El>()

    fun add(e: El): SkmbBuilder {
        els.add(e)
        return this
    }

    fun build(): ByteArray {
        val nv = els.sumOf { it.positions.size / 3 }
        val ni = els.sumOf { it.indices.size }
        val nl = els.sumOf { it.lines.size / 3 }
        val out = ByteArrayOutputStream()
        fun u32(v: Int) = out.write(ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(v).array())
        fun f32(v: Float) = out.write(ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putFloat(v).array())
        fun f64(v: Double) = out.write(ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).putDouble(v).array())
        out.write("SKMB".toByteArray())
        for (v in intArrayOf(1, els.size, nv, ni, nl)) u32(v)
        for (c in centre) f64(c)
        var fv = 0
        var fi = 0
        var fl = 0
        for (e in els) {
            val vc = e.positions.size / 3
            val lc = e.lines.size / 3
            for (v in intArrayOf(e.id, fv, vc, fi, e.indices.size, fl, lc, e.flags)) u32(v)
            for (c in e.rgba) f32(c)
            for (m in e.matrix) f32(m)
            fv += vc; fi += e.indices.size; fl += lc
        }
        for (e in els) for (x in e.positions) f32(x)
        for (e in els) for (x in e.indices) u32(x)
        for (e in els) for (x in e.lines) f32(x)
        return out.toByteArray()
    }

    companion object {
        val IDENTITY = floatArrayOf(1f, 0f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 0f, 1f)

        fun translation(x: Float, y: Float, z: Float) =
            floatArrayOf(1f, 0f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 0f, 1f, 0f, x, y, z, 1f)

        /** Unit cube [0,1]^3, outward winding, 12 triangles. */
        val CUBE_POS = floatArrayOf(
            0f, 0f, 0f, 1f, 0f, 0f, 1f, 1f, 0f, 0f, 1f, 0f,
            0f, 0f, 1f, 1f, 0f, 1f, 1f, 1f, 1f, 0f, 1f, 1f,
        )
        val CUBE_IDX = intArrayOf(
            0, 2, 1, 0, 3, 2, // bottom (-z)
            4, 5, 6, 4, 6, 7, // top (+z)
            0, 1, 5, 0, 5, 4, // front (-y)
            1, 2, 6, 1, 6, 5, // right (+x)
            2, 3, 7, 2, 7, 6, // back (+y)
            3, 0, 4, 3, 4, 7, // left (-x)
        )
    }
}
