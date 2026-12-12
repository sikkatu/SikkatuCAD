// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.appcompat.widget.TooltipCompat
import androidx.core.content.ContextCompat
import androidx.core.widget.ImageViewCompat

/**
 * The palette of ready elements (stage C10) in the side panel of the 3D viewer: the storey to place on, the sections as
 * a row of buttons, the elements of the open section as tiles (a picture over its name), and "any IFC class" at the
 * end. A tile only says what was chosen; the viewer asks the form and the place.
 */
class PalettePanel(
    private val context: Context,
    private val onItem: (PaletteItem) -> Unit,
    private val onAnyClass: () -> Unit,
    private val onChanged: () -> Unit,
    /** C13.3: pick a palette file of one's own. */
    private val onImport: () -> Unit = {},
) {
    /** The open section; it stays open between two openings of the panel. */
    var category: String? = null

    private fun dp(v: Int) = CadUi.dp(context, v)

    /** [storeyLabel] and [onStorey]: the storey button (a model with one storey has none). */
    fun render(sc: SideColumn, cats: List<PaletteCategory>, storeyLabel: String?, onStorey: (() -> Unit)?) {
        sc.removeAllViews()
        if (storeyLabel != null && onStorey != null) {
            sc.newGroup()
            sc.addView(CadUi.pill(context, storeyLabel, CadUi.Look.NORMAL, ButtonGlyphs.of(R.string.ifc_assign_storey)) { onStorey() })
        }
        val open = cats.firstOrNull { it.id == category } ?: cats.firstOrNull()
        sc.newGroup()
        for (c in cats) {
            val look = if (c === open) CadUi.Look.PRIMARY else CadUi.Look.NORMAL
            sc.addView(CadUi.pill(context, c.label, look, null) {
                category = c.id
                onChanged()
            })
        }
        if (open != null) {
            val gap = dp(6)
            val flow = FlowLayout(context)
            flow.hGap = gap
            flow.vGap = gap
            flow.background = ContextCompat.getDrawable(context, R.drawable.bg_group)
            flow.setPadding(gap + gap / 2, gap + gap / 2, gap + gap / 2, gap + gap / 2)
            open.items.forEach { flow.addView(tile(it)) }
            val lp = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
            lp.topMargin = dp(4)
            lp.bottomMargin = dp(6)
            sc.addView(flow, lp)
        }
        sc.newGroup()
        sc.addView(CadUi.pill(context, context.getString(R.string.ifc_all_classes), CadUi.Look.NORMAL, ButtonGlyphs.of(R.string.ifc_all_classes)) { onAnyClass() })
        sc.addView(CadUi.pill(context, context.getString(R.string.ifc_palette_import), CadUi.Look.NORMAL, ButtonGlyphs.of(R.string.ifc_palette_import)) { onImport() })
    }

    /** A tile: the picture of the item over its name, as wide as four of them fit in the panel of a phone. */
    private fun tile(item: PaletteItem): View {
        val tileWidth = dp(86)
        val box = object : LinearLayout(context) {
            override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
                super.onMeasure(View.MeasureSpec.makeMeasureSpec(tileWidth, View.MeasureSpec.EXACTLY), heightMeasureSpec)
            }
        }
        box.orientation = LinearLayout.VERTICAL
        box.gravity = Gravity.CENTER_HORIZONTAL
        box.setPadding(dp(4), dp(8), dp(4), dp(6))
        box.background = ContextCompat.getDrawable(context, R.drawable.bg_btn)
        box.isClickable = true
        box.isFocusable = true
        val icon = ImageView(context)
        icon.setImageResource(PaletteIcons.of(item.icon))
        ImageViewCompat.setImageTintList(icon, ContextCompat.getColorStateList(context, R.color.btn_text))
        box.addView(icon, LinearLayout.LayoutParams(dp(34), dp(34)))
        val text = TextView(context)
        text.text = item.label
        text.textSize = 11f
        text.gravity = Gravity.CENTER
        text.maxLines = 3
        text.ellipsize = TextUtils.TruncateAt.END
        text.setTextColor(ContextCompat.getColorStateList(context, R.color.btn_text))
        val tlp = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
        tlp.topMargin = dp(4)
        box.addView(text, tlp)
        box.contentDescription = item.label
        TooltipCompat.setTooltipText(box, "${item.label} (${item.ifcClass})")
        box.setOnClickListener { onItem(item) }
        return box
    }
}
