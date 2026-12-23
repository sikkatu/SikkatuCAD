// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.view.View
import android.view.ViewGroup
import android.widget.ScrollView

/**
 * The rows of a long list in a side panel. The panel scrolls as a whole, so its rows are real views, and five thousand of
 * them took thirteen seconds to make. Here a portion is made at a time, the next one when the end comes near the screen.
 *
 * [into] is a column inside of a [ScrollView] that shows one such list at a time, [row] makes the row with this number.
 */
class GrowingRows(private val into: ViewGroup, private val count: Int, private val row: (Int) -> View) {
    private var made = 0
    private var last: View? = null
    private val scroll: ScrollView? = generateSequence(into.parent) { it.parent }.filterIsInstance<ScrollView>().firstOrNull()

    init {
        portion()
        if (made < count) {
            scroll?.setOnScrollChangeListener { _, _, _, _, _ -> more() }
            into.post { more() } // the first portion may not fill the panel
        }
    }

    /** The rows go on while the end of those that are there is nearer than a screen below what is seen. */
    private fun more() {
        val s = scroll ?: return
        val end = last ?: return
        if (made >= count || !end.isAttachedToWindow || end.height == 0) return // or the panel shows something else by now
        val at = IntArray(2)
        end.getLocationInWindow(at)
        val top = IntArray(2)
        s.getLocationInWindow(top)
        if (at[1] - top[1] > s.height * 2) return
        portion()
        into.post { more() }
    }

    private fun portion() = repeat(minOf(PORTION, count - made)) { last = row(made++).also { into.addView(it) } }

    private companion object {
        /** So many rows are made without the finger noticing it. */
        const val PORTION = 20
    }
}
