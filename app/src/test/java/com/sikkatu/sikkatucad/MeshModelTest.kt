// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.SkmbBuilder.Companion.CUBE_IDX
import com.sikkatu.sikkatucad.SkmbBuilder.Companion.CUBE_POS
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class MeshModelTest {

    private fun ids(n: Int) = List(n + 1) { if (it == 0) "" else "guid-$it" }

    private fun vertex(m: MeshModel, v: Int) = FloatArray(3) { m.vertexData.getFloat(v * MeshModel.STRIDE + it * 4) }

    private fun indices(m: MeshModel) = IntArray(m.indexCount) { m.indexData.getInt(it * 4) }

    /** A bar that is thinner than a pixel is drawn as thick as one: every point of its rings knows the way from its axis. */
    @Test
    fun theRingsOfABarKnowTheirAxis() {
        // two rings of four round the x axis, of 6 mm
        val r = 0.006f
        val ring = { x: Float -> floatArrayOf(x, r, 0f, x, 0f, r, x, -r, 0f, x, 0f, -r) }
        val blob = SkmbBuilder()
            .add(SkmbBuilder.El(1, ring(0f) + ring(2f), intArrayOf(0, 1, 5, 0, 5, 4), flags = 1 or (4 shl 8)))
            .add(SkmbBuilder.El(2, CUBE_POS, CUBE_IDX, flags = 1))
            .build()
        val m = MeshModel.parse(blob, ids(2))
        assertTrue(m.hasBars)
        assertEquals(listOf(4, 0), m.elements.map { it.sides })
        fun away(v: Int) = List(4) { m.vertexData.get(v * MeshModel.STRIDE + 20 + it).toInt() and 255 }
        // 0..255 for -1..1, and a radius of 24 quarters of a millimetre
        assertEquals(listOf(128, 255, 128, 24), away(0))
        assertEquals(listOf(128, 128, 0, 24), away(7))
        assertEquals("no bar", listOf(0, 0, 0, 0), away(8))
    }

    @Test
    fun cubeIsPlacedRelativeToTheCentreAndIndexedGlobally() {
        val blob = SkmbBuilder(doubleArrayOf(100.0, 200.0, 300.0))
            .add(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1, matrix = SkmbBuilder.translation(5f, 6f, 7f)))
            .add(SkmbBuilder.El(2, CUBE_POS, CUBE_IDX, flags = 1, matrix = SkmbBuilder.translation(-5f, 0f, 0f)))
            .build()
        val m = MeshModel.parse(blob, ids(2))
        assertEquals(2, m.elements.size)
        assertEquals(16, m.vertexCount)
        assertEquals(72, m.indexCount)
        assertEquals(24, m.triangleCount)
        assertArrayEquals(doubleArrayOf(100.0, 200.0, 300.0), m.centre, 0.0)
        assertArrayEquals(floatArrayOf(5f, 6f, 7f), vertex(m, 0), 0f)
        assertArrayEquals(floatArrayOf(6f, 7f, 8f), vertex(m, 6), 0f)
        assertArrayEquals(floatArrayOf(-5f, 0f, 0f), vertex(m, 8), 0f)
        val idx = indices(m)
        assertEquals(0, idx.take(36).min())
        assertEquals(7, idx.take(36).max())
        assertEquals(8, idx.drop(36).min())
        assertEquals(15, idx.drop(36).max())
        // bounding boxes
        assertArrayEquals(floatArrayOf(-5f, 0f, 0f), m.lo, 0f)
        assertArrayEquals(floatArrayOf(6f, 7f, 8f), m.hi, 0f)
        assertArrayEquals(doubleArrayOf(95.0, 200.0, 300.0), m.worldLo(), 1e-9)
        // id word: element id with the closed bit
        val word = m.vertexData.getInt(12)
        assertEquals(1, word and Int.MAX_VALUE)
        assertTrue(word < 0)
        assertEquals("guid-2", m.guidOf(2))
        assertNull(m.guidOf(0))
        assertNull(m.guidOf(99))
        // and back: the image id of a GlobalId (`show` selects by it); the background has none
        assertEquals(2, m.idOf("guid-2"))
        assertNull(m.idOf("none"))
        assertNull(m.idOf(""))
    }

    @Test
    fun colourIsStoredAsNormalisedBytes() {
        val blob = SkmbBuilder().add(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, rgba = floatArrayOf(1f, 0.5f, 0f, 1f))).build()
        val m = MeshModel.parse(blob, ids(1))
        assertEquals(255, m.vertexData.get(16).toInt() and 255)
        assertEquals(128, m.vertexData.get(17).toInt() and 255)
        assertEquals(0, m.vertexData.get(18).toInt() and 255)
        assertEquals(255, m.vertexData.get(19).toInt() and 255)
        assertFalse(m.vertexData.getInt(12) < 0) // open element: no closed bit
    }

    @Test
    fun mirroredElementsAreRewound() {
        val plain = MeshModel.parse(SkmbBuilder().add(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX)).build(), ids(1))
        val flipped = MeshModel.parse(SkmbBuilder().add(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 2)).build(), ids(1))
        val a = indices(plain)
        val b = indices(flipped)
        for (t in 0 until a.size / 3) {
            assertEquals(a[3 * t], b[3 * t])
            assertEquals(a[3 * t + 1], b[3 * t + 2])
            assertEquals(a[3 * t + 2], b[3 * t + 1])
        }
    }

    @Test
    fun opaqueElementsComeFirstAndTranslucentOnesFormRanges() {
        val glass = floatArrayOf(0.5f, 0.7f, 0.9f, 0.3f)
        val blob = SkmbBuilder()
            .add(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, rgba = glass))
            .add(SkmbBuilder.El(2, CUBE_POS, CUBE_IDX))
            .add(SkmbBuilder.El(3, CUBE_POS, CUBE_IDX, rgba = glass))
            .build()
        val m = MeshModel.parse(blob, ids(3))
        assertEquals(36, m.opaqueIndexCount)
        assertEquals(2, m.transparent.size)
        assertEquals(36, m.transparent[0].firstIndex)
        assertEquals(36, m.transparent[0].indexCount)
        assertEquals(72, m.transparent[1].firstIndex)
        assertEquals(listOf(2, 1, 3), m.elements.map { it.id })
        assertTrue(m.transparent.all { it.element.transparent })
        assertFalse(m.element(2)!!.transparent)
    }

    @Test
    fun lineSegmentsAreCarriedAndPlaced() {
        val lines = floatArrayOf(0f, 0f, 0f, 1f, 0f, 0f, 1f, 0f, 0f, 1f, 1f, 0f, 9f, 9f, 9f) // 5 vertices: the last is dropped
        val blob = SkmbBuilder(doubleArrayOf(1.0, 1.0, 1.0))
            .add(SkmbBuilder.El(1, FloatArray(0), IntArray(0), lines = lines, matrix = SkmbBuilder.translation(2f, 0f, 0f)))
            .build()
        val m = MeshModel.parse(blob, ids(1))
        assertEquals(1, m.elements.size)
        assertEquals(0, m.triangleCount)
        assertEquals(4, m.lineVertexCount)
        assertEquals(2f, m.lineData.getFloat(0), 0f)
        assertEquals(3f, m.lineData.getFloat(MeshModel.STRIDE), 0f)
        assertArrayEquals(floatArrayOf(2f, 0f, 0f), m.lo, 0f)
        assertArrayEquals(floatArrayOf(3f, 1f, 0f), m.hi, 0f)
    }

    @Test
    fun brokenTrianglesAreDroppedNotFatal() {
        val idx = CUBE_IDX.copyOf()
        idx[4] = 99
        val m = MeshModel.parse(SkmbBuilder().add(SkmbBuilder.El(1, CUBE_POS, idx)).build(), ids(1))
        assertEquals(1, m.droppedTriangles)
        assertEquals(11, m.triangleCount)
    }

    @Test
    fun emptyModelIsLegal() {
        val m = MeshModel.parse(SkmbBuilder().build(), ids(0))
        assertTrue(m.isEmpty)
        assertEquals(0, m.triangleCount)
        assertArrayEquals(floatArrayOf(0f, 0f, 0f), m.hi, 0f)
    }

    @Test
    fun corruptBlobsAreRejectedWithAReason() {
        val good = SkmbBuilder().add(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX)).build()
        fun fails(b: ByteArray, part: String) {
            try {
                MeshModel.parse(b, ids(1))
                fail("expected bad_skmb: $part")
            } catch (e: IllegalArgumentException) {
                assertTrue(e.message!!, e.message!!.contains(part))
            }
        }
        fails(ByteArray(10), "shorter")
        fails(good.copyOf().also { it[0] = 'X'.code.toByte() }, "magic")
        fails(good.copyOf().also { it[4] = 2 }, "version")
        fails(good.copyOf(good.size - 1), "truncated")
        fails(good.copyOf().also { it[48] = 0; it[49] = 0; it[50] = 0; it[51] = 0 }, "id 0")
    }

    @Test
    fun compactModelKeepsTheFullFitBox() {
        val blob = SkmbBuilder()
            .add(SkmbBuilder.El(1, CUBE_POS, CUBE_IDX, flags = 1))
            .add(SkmbBuilder.El(2, CUBE_POS, CUBE_IDX, flags = 1, matrix = SkmbBuilder.translation(3f, 0f, 0f)))
            .build()
        val m = MeshModel.parse(blob, ids(2))
        assertFalse(m.hasOutliers)
        assertArrayEquals(m.lo, m.fitLo, 0f)
        assertArrayEquals(m.hi, m.fitHi, 0f)
    }

    /** A drawing: 400 line vertices on a 100 x 100 sheet and one segment a million units away. */
    private fun sheetWithStray(strayAt: Float): MeshModel {
        val lines = FloatArray(400 * 3)
        for (i in 0 until 400) {
            lines[i * 3] = (i % 20) * 5f
            lines[i * 3 + 1] = (i / 20) * 5f
            lines[i * 3 + 2] = 0f
        }
        val stray = floatArrayOf(strayAt, strayAt, 0f, strayAt + 1f, strayAt, 0f)
        val blob = SkmbBuilder()
            .add(SkmbBuilder.El(1, FloatArray(0), IntArray(0), lines = lines))
            .add(SkmbBuilder.El(2, FloatArray(0), IntArray(0), lines = stray))
            .build()
        return MeshModel.parse(blob, ids(2))
    }

    @Test
    fun farStrayLineIsLeftOutOfTheFitBox() {
        val m = sheetWithStray(1_000_000f)
        assertTrue(m.hasOutliers)
        // the full box still holds everything
        assertEquals(1_000_001f, m.hi[0], 0f)
        // the fit box is the sheet (0..95) plus 10 % of 95 ... clipped to the full box on the low side
        assertEquals(0f, m.fitLo[0], 0f)
        assertEquals(0f, m.fitLo[1], 0f)
        assertTrue(m.fitHi[0].toString(), m.fitHi[0] in 95f..110f)
        assertTrue(m.fitHi[1].toString(), m.fitHi[1] in 95f..110f)
        // flat drawing: z does not blow up
        assertEquals(0f, m.fitLo[2], 0f)
        assertEquals(0f, m.fitHi[2], 0f)
    }

    @Test
    fun aNearStrayDoesNotCountAsAnOutlier() {
        // 300 units away from a 95-unit sheet: the full diagonal is about 2.9 times the bulk one, below the 8x rule
        val m = sheetWithStray(300f)
        assertFalse(m.hasOutliers)
        assertArrayEquals(m.hi, m.fitHi, 0f)
    }

    @Test
    fun tinyModelsAreNeverJudged() {
        val m = MeshModel.parse(
            SkmbBuilder()
                .add(SkmbBuilder.El(1, FloatArray(0), IntArray(0), lines = floatArrayOf(0f, 0f, 0f, 1f, 0f, 0f)))
                .add(SkmbBuilder.El(2, FloatArray(0), IntArray(0), lines = floatArrayOf(1e7f, 0f, 0f, 1e7f, 1f, 0f)))
                .build(),
            ids(2),
        )
        assertFalse(m.hasOutliers)
    }

    @Test
    fun theBulkBoxIsFoundInAHugeModelToo() {
        // 600 000 line vertices: sampled, not read one by one; 0.1 % of them are far away
        val n = 600_000
        val lines = FloatArray(n * 3)
        for (i in 0 until n) {
            lines[i * 3] = (i % 1000).toFloat()
            lines[i * 3 + 1] = ((i / 1000) % 600).toFloat()
            lines[i * 3 + 2] = 0f
        }
        for (i in 0 until 600) { lines[i * 3] = 5_000_000f + i; lines[i * 3 + 1] = -5_000_000f }
        val m = MeshModel.parse(SkmbBuilder().add(SkmbBuilder.El(1, FloatArray(0), IntArray(0), lines = lines)).build(), ids(1))
        assertTrue(m.hasOutliers)
        assertTrue(m.fitHi[0].toString(), m.fitHi[0] in 990f..1200f)
    }
}
