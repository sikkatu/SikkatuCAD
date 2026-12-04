// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * The binary reply of the operations `view` / `view_set` (`cb_call_bytes`): `[u32 length LE][part]` repeated.
 * Part 0 is the JSON of the reply, part 1 the PNG (when asked for), part 2 the raw id buffer (when asked for).
 * The Kotlin twin of `unpack` in `view.rs`.
 */
object ViewBundle {

    /** Splits a bundle; throws IllegalArgumentException when it is cut off. */
    fun unpack(bytes: ByteArray): List<ByteArray> {
        val b = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        val parts = ArrayList<ByteArray>()
        var pos = 0
        while (pos < bytes.size) {
            require(pos + 4 <= bytes.size) { "truncated bundle header" }
            val n = b.getInt(pos).toLong() and 0xFFFFFFFFL
            pos += 4
            require(pos + n <= bytes.size) { "truncated bundle part" }
            parts.add(bytes.copyOfRange(pos, pos + n.toInt()))
            pos += n.toInt()
        }
        return parts
    }

    private val PNG_MAGIC = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)

    fun isPng(part: ByteArray): Boolean = part.size > 8 && PNG_MAGIC.indices.all { part[it] == PNG_MAGIC[it] }
}
