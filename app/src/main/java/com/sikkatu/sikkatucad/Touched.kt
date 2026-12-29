// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import java.nio.ByteBuffer
import kotlin.math.sqrt

/**
 * What a finger has touched: the number of an element ([id], 0: nothing) and how far from the finger it lies ([off], pixels).
 * A finger is some millimetres wide and a bar a third of one, so the nearest thing in reach counts, not only what lies exactly
 * under the middle of the finger.
 */
class Touched(val id: Int, val off: Double) {
    companion object {
        private val NOTHING = Touched(0, Double.POSITIVE_INFINITY)

        /**
         * The nearest number in a picture of numbers (red the lowest byte), [w] x [h] pixels round the finger at ([cx], [cy]);
         * what is farther than [reach] does not count.
         */
        fun inPicture(rgba: ByteBuffer, w: Int, h: Int, cx: Int, cy: Int, reach: Int): Touched {
            var best = 0
            var bestD = reach * reach + 1
            for (j in 0 until h) {
                for (i in 0 until w) {
                    val dx = i - cx
                    val dy = j - cy
                    val d = dx * dx + dy * dy
                    if (d >= bestD) continue
                    val o = (j * w + i) * 4
                    val id = (rgba.get(o).toInt() and 255) or ((rgba.get(o + 1).toInt() and 255) shl 8) or ((rgba.get(o + 2).toInt() and 255) shl 16)
                    if (id == 0) continue
                    bestD = d
                    best = id
                }
            }
            return if (best == 0) NOTHING else Touched(best, sqrt(bestD.toDouble()))
        }

        /**
         * [seen] is the nearest thing in its full colours, [shadow] the nearest pale one. What lies within [under] is under the
         * finger, and a thing in colours goes before a shadow there; beside the finger too, but not before a shadow under it.
         */
        fun of(seen: Touched, shadow: Touched, under: Double): Touched = when {
            seen.off <= under -> seen
            shadow.off <= under -> shadow
            seen.id != 0 -> seen
            else -> shadow
        }
    }
}
