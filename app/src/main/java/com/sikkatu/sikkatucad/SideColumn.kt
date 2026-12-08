// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.util.AttributeSet
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView

/** A small oval button of a side panel (made by [CadUi.pill]). A [SideColumn] puts neighbouring ones side by side. */
class Pill(context: Context) : TextView(context)

/** The framed row-group that a [SideColumn] makes for a run of [Pill]s. */
class PillFlow(context: Context) : FlowLayout(context)

/**
 * The column of a side panel. The code of a panel just adds its buttons one after another;
 * a run of [Pill]s lands in one framed group and wraps into rows, any other view is added as usual.
 */
class SideColumn @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) : LinearLayout(context, attrs) {

    private var breakGroup = false

    /** The next [Pill] opens a new framed group even when the last view is a group (groups carry no captions). */
    fun newGroup() {
        breakGroup = true
    }

    override fun removeAllViews() {
        breakGroup = false
        super.removeAllViews()
    }

    override fun addView(child: View, index: Int, params: ViewGroup.LayoutParams?) {
        if (child is Pill && index < 0) {
            var flow = if (breakGroup || childCount == 0) null else getChildAt(childCount - 1) as? PillFlow
            breakGroup = false
            if (flow == null) {
                val gap = CadUi.dp(context, 6)
                val created = PillFlow(context)
                created.hGap = gap
                created.vGap = gap
                created.background = androidx.core.content.ContextCompat.getDrawable(context, R.drawable.bg_group)
                created.setPadding(gap + gap / 2, gap + gap / 2, gap + gap / 2, gap + gap / 2)
                val lp = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
                lp.topMargin = CadUi.dp(context, 4)
                lp.bottomMargin = CadUi.dp(context, 6)
                super.addView(created, -1, lp)
                flow = created
            }
            flow.addView(child)
            return
        }
        super.addView(child, index, params)
    }
}
