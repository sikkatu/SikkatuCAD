// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

/** The colour an entity is drawn with on the dark canvas. */
object EntityColors {
    /** The canvas background (`canvasBg`). */
    const val BACKGROUND = 0x08111F

    /** Below this contrast with the background (WCAG ratio) a colour is made lighter so that it can be seen. */
    const val MIN_CONTRAST = 3.0

    private fun channel(c: Int): Double {
        val s = c / 255.0
        return if (s <= 0.03928) s / 12.92 else Math.pow((s + 0.055) / 1.055, 2.4)
    }

    /** Relative luminance of `0xRRGGBB` (WCAG). */
    fun luminance(rgb: Int): Double =
        0.2126 * channel((rgb shr 16) and 0xFF) + 0.7152 * channel((rgb shr 8) and 0xFF) + 0.0722 * channel(rgb and 0xFF)

    /** WCAG contrast ratio of two colours, 1..21. */
    fun contrast(a: Int, b: Int): Double {
        val la = luminance(a)
        val lb = luminance(b)
        return (maxOf(la, lb) + 0.05) / (minOf(la, lb) + 0.05)
    }

    private fun mixWhite(rgb: Int, t: Double): Int {
        fun m(c: Int) = (c + (255 - c) * t).toInt().coerceIn(0, 255)
        return (m((rgb shr 16) and 0xFF) shl 16) or (m((rgb shr 8) and 0xFF) shl 8) or m(rgb and 0xFF)
    }

    /**
     * The colour to paint with: null for "no colour of its own" (nothing given, or white, which is the colour of a line
     * that says nothing: the canvas keeps its usual line colour), else the colour of the entity, lightened step by step
     * while it is hard to see on [background] (black, dark blue, dark grey).
     */
    fun display(rgb: Int?, background: Int = BACKGROUND): Int? {
        if (rgb == null) return null
        val c = rgb and 0xFFFFFF
        if (c == 0xFFFFFF) return null
        var out = c
        var t = 0.0
        while (contrast(out, background) < MIN_CONTRAST && t < 1.0) {
            t += 0.1
            out = mixWhite(c, t)
        }
        return out or 0xFF000000.toInt()
    }
}
