// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class ViewBundleTest {

    private fun pack(vararg parts: ByteArray): ByteArray {
        val out = java.io.ByteArrayOutputStream()
        for (p in parts) {
            out.write(java.nio.ByteBuffer.allocate(4).order(java.nio.ByteOrder.LITTLE_ENDIAN).putInt(p.size).array())
            out.write(p)
        }
        return out.toByteArray()
    }

    @Test
    fun partsComeOutAsTheyWentIn() {
        val png = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3)
        val parts = ViewBundle.unpack(pack("{}".toByteArray(), png, ByteArray(0)))
        assertEquals(3, parts.size)
        assertArrayEquals("{}".toByteArray(), parts[0])
        assertTrue(ViewBundle.isPng(parts[1]))
        assertEquals(0, parts[2].size)
        assertFalse(ViewBundle.isPng(parts[0]))
    }

    @Test
    fun anEmptyBundleHasNoParts() {
        assertEquals(0, ViewBundle.unpack(ByteArray(0)).size)
    }

    @Test
    fun cutOffBundlesAreRejected() {
        val good = pack("abc".toByteArray())
        for (cut in listOf(2, 5)) {
            try {
                ViewBundle.unpack(good.copyOf(cut))
                fail("expected a truncated bundle at $cut")
            } catch (e: IllegalArgumentException) {
                assertTrue(e.message!!.startsWith("truncated"))
            }
        }
    }
}
