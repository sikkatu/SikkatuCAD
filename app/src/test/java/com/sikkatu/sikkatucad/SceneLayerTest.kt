// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class SceneLayerTest {

    /** A layer of veils at these heights, each one triangle, after one solid triangle and before one line. */
    private fun layer(vararg heights: Float): ByteArray {
        val n = 3 + heights.size * 3 + 2
        val b = ByteBuffer.allocate(48 + n * SceneLayer.STRIDE).order(ByteOrder.LITTLE_ENDIAN)
        b.put("SKLY".toByteArray()).putInt(1).putInt(3).putInt(heights.size * 3).putInt(2).putInt(SceneLayer.STRIDE).putDouble(1.0).putDouble(2.0).putDouble(3.0)
        fun vertex(x: Float, z: Float) = b.putFloat(x).putFloat(0f).putFloat(z).putInt(7).putInt(-1).putFloat(-1f)
        repeat(3) { vertex(it.toFloat(), 0f) }
        for (h in heights) repeat(3) { vertex(it.toFloat(), h) }
        repeat(2) { vertex(it.toFloat(), 9f) }
        return b.array()
    }

    @Test
    fun theFarthestVeilIsDrawnFirst() {
        val l = SceneLayer.parse(layer(1f, 3f, -2f))
        assertEquals(listOf(3, 9, 2), listOf(l.solids, l.veils, l.lines))
        assertArrayEquals(doubleArrayOf(1.0, 2.0, 3.0), l.centre, 0.0)
        // the eye above looks down: what is higher is nearer
        val down = FloatArray(16).also { it[10] = 1f; it[14] = -20f }
        assertArrayEquals(intArrayOf(9, 10, 11, 3, 4, 5, 6, 7, 8), l.farFirst(down))
        val up = FloatArray(16).also { it[10] = -1f; it[14] = -20f }
        assertArrayEquals(intArrayOf(6, 7, 8, 3, 4, 5, 9, 10, 11), l.farFirst(up))
        // between them the eye sees the undersides of the higher and the tops of the lower
        val amid = FloatArray(16).also { it[10] = 1f }
        assertArrayEquals(listOf(9, 6, 3).flatMap { listOf(it, it + 1, it + 2) }.toIntArray(), l.farFirst(amid))
    }

    @Test
    fun whatIsNoLayerIsRefused() {
        val whole = layer(1f)
        for (bad in listOf(ByteArray(3), whole.copyOf(whole.size - 1), whole.clone().also { it[0] = 0 }, whole.clone().also { it[4] = 2 }, whole.clone().also { it[8] = 4 })) {
            assertThrows(IllegalArgumentException::class.java) { SceneLayer.parse(bad) }
        }
    }
}
