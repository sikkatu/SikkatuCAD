// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject

/**
 * A colour as the API takes it: an index of the colour table (`aci`: 1..255, 0 by block, 256 by layer) or a true colour
 * (`rgb`, `0xRRGGBB`).
 */
data class ColorChoice(val aci: Int?, val rgb: Int?) {

    /** The parameters of `set_color` / `add_layer` / `set_layer_props`: `{"aci": n}` or `{"rgb": [r, g, b]}`. */
    fun params(): JSONObject {
        val o = JSONObject()
        val c = rgb
        if (aci != null) {
            o.put("aci", aci)
        } else if (c != null) {
            o.put("rgb", JSONArray(listOf((c shr 16) and 0xFF, (c shr 8) and 0xFF, c and 0xFF)))
        }
        return o
    }

    /** The colour it shows as, or null for by layer / by block (they have none of their own). */
    fun shown(): Int? = when {
        rgb != null -> rgb and 0xFFFFFF
        aci != null && aci in 1..255 -> AciPalette.rgb(aci)
        else -> null
    }

    companion object {
        val BY_LAYER = ColorChoice(AciPalette.BY_LAYER, null)
        val BY_BLOCK = ColorChoice(AciPalette.BY_BLOCK, null)

        /** From what `get` answers in `color`: `{"aci": n}` or `{"rgb": [r, g, b]}`; anything else is by layer. */
        fun fromJson(o: JSONObject?): ColorChoice {
            if (o == null) return BY_LAYER
            val rgb = o.optJSONArray("rgb")
            if (rgb != null && rgb.length() == 3) {
                return ColorChoice(null, (rgb.optInt(0) shl 16) or (rgb.optInt(1) shl 8) or rgb.optInt(2))
            }
            return if (o.has("aci")) ColorChoice(o.optInt("aci", AciPalette.BY_LAYER), null) else BY_LAYER
        }
    }
}

/** The colour table as a grid: the nine main colours, 24 hues in 10 tones, the greys. Touch or drag to choose. */
private class PaletteView(context: Context, private val onChosen: (Int) -> Unit) : View(context) {
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = CadUi.dp(context, 3).toFloat()
        color = 0xFFFFFFFF.toInt()
    }
    private val edgeDark = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = CadUi.dp(context, 5).toFloat()
        color = 0xFF000000.toInt()
    }

    /** The index that is chosen now (1..255), or -1. */
    var chosen: Int = -1
        set(value) {
            field = value
            invalidate()
        }

    private val gap = CadUi.dp(context, 8).toFloat()

    // layout, in px, from the width
    private fun cell(): Float = width / AciPalette.HUES.toFloat()
    private fun mainRow(): Float = width / 9f
    private fun top(block: Int): Float = when (block) {
        0 -> 0f
        1 -> mainRow() + gap
        else -> mainRow() + gap + cell() * AciPalette.TONES + gap
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = MeasureSpec.getSize(widthMeasureSpec)
        val cell = w / AciPalette.HUES.toFloat()
        val h = (w / 9f) + gap + cell * AciPalette.TONES + gap + (w / 6f).coerceAtMost(cell * 2f)
        setMeasuredDimension(w, h.toInt())
    }

    /** The rectangle of an index; null for an index that is not in the grid. */
    private fun rectOf(aci: Int): RectF? {
        val c = cell()
        return when {
            aci in 1..9 -> RectF((aci - 1) * mainRow(), top(0), aci * mainRow(), top(0) + mainRow())
            aci in 10..249 -> {
                val hue = (aci - 10) / AciPalette.TONES
                val tone = (aci - 10) % AciPalette.TONES
                RectF(hue * c, top(1) + tone * c, (hue + 1) * c, top(1) + (tone + 1) * c)
            }
            aci in 250..255 -> {
                val w = width / 6f
                val h = (w).coerceAtMost(c * 2f)
                RectF((aci - 250) * w, top(2), (aci - 249) * w, top(2) + h)
            }
            else -> null
        }
    }

    override fun onDraw(canvas: Canvas) {
        for (aci in 1..255) {
            val r = rectOf(aci) ?: continue
            fill.color = 0xFF000000.toInt() or AciPalette.rgb(aci)
            canvas.drawRect(r, fill)
        }
        val r = rectOf(chosen) ?: return
        canvas.drawRect(r, edgeDark)
        canvas.drawRect(r, edge)
    }

    private fun indexAt(x: Float, y: Float): Int {
        for (aci in 1..255) {
            val r = rectOf(aci) ?: continue
            if (r.contains(x, y)) return aci
        }
        return -1
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> parent?.requestDisallowInterceptTouchEvent(true)
            MotionEvent.ACTION_MOVE, MotionEvent.ACTION_UP -> Unit
            else -> return true
        }
        val aci = indexAt(event.x, event.y)
        if (aci > 0 && aci != chosen) {
            chosen = aci
            onChosen(aci)
        }
        if (event.actionMasked == MotionEvent.ACTION_UP) performClick()
        return true
    }

    override fun performClick(): Boolean {
        super.performClick()
        return true
    }
}

/** The dialog that picks a colour: by layer, by block, any of the 255 table colours, or a colour of one's own. */
object ColorPicker {

    /** Shows the dialog; [onPick] gets the choice when the person confirms. [current] starts the dialog on that colour. */
    fun show(base: Context, title: String, current: ColorChoice?, special: Boolean = true, onPick: (ColorChoice) -> Unit) {
        val context = CadUi.dialogContext(base)
        // a layer has a colour of its own: no "by layer" and no "by block" for it ([special] false)
        var choice = current ?: if (special) ColorChoice.BY_LAYER else ColorChoice(7, null)
        val pad = CadUi.dp(context, 16)

        val root = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad / 2, pad, 0)
        }

        // what is chosen now: a swatch and its name
        val swatch = View(context)
        val name = TextView(context).apply { textSize = 15f; CadUi.darkText(this) }
        val head = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = android.view.Gravity.CENTER_VERTICAL
        }
        head.addView(swatch, LinearLayout.LayoutParams(CadUi.dp(context, 44), CadUi.dp(context, 28)))
        head.addView(name, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = pad / 2 })
        root.addView(head)

        val sliders = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
        }
        val bars = ArrayList<SeekBar>()

        fun refresh() {
            val shown = choice.shown()
            swatch.setBackgroundColor(if (shown != null) 0xFF000000.toInt() or shown else 0x00000000)
            name.text = when {
                choice.rgb != null -> context.getString(R.string.color_rgb_line, AciPalette.hex(choice.rgb!!))
                choice.aci == AciPalette.BY_LAYER -> context.getString(R.string.pick_by_layer)
                choice.aci == AciPalette.BY_BLOCK -> context.getString(R.string.pick_by_block)
                else -> context.getString(R.string.color_aci_line, choice.aci ?: 0, AciPalette.hex(AciPalette.rgb(choice.aci ?: 0)))
            }
        }

        fun setBars(rgb: Int) {
            bars[0].progress = (rgb shr 16) and 0xFF
            bars[1].progress = (rgb shr 8) and 0xFF
            bars[2].progress = rgb and 0xFF
        }

        var syncing = false
        val chooseFromPalette: (Int) -> Unit = { aci ->
            choice = ColorChoice(aci, null)
            syncing = true
            setBars(AciPalette.rgb(aci))
            syncing = false
            refresh()
        }
        val paletteView = PaletteView(context, chooseFromPalette)
        if (choice.aci != null && choice.aci!! in 1..255) paletteView.chosen = choice.aci!!

        for (letter in listOf("R", "G", "B")) {
            val row = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL; gravity = android.view.Gravity.CENTER_VERTICAL }
            row.addView(TextView(context).apply { text = letter; textSize = 14f; CadUi.darkText(this, secondary = true) }, LinearLayout.LayoutParams(CadUi.dp(context, 22), ViewGroup.LayoutParams.WRAP_CONTENT))
            val bar = SeekBar(context).apply { max = 255; CadUi.darkSlider(this) }
            bars += bar
            row.addView(bar, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            sliders.addView(row)
        }
        bars.forEach { bar ->
            bar.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                    if (syncing || !fromUser) return
                    choice = ColorChoice(null, (bars[0].progress shl 16) or (bars[1].progress shl 8) or bars[2].progress)
                    paletteView.chosen = -1
                    refresh()
                }

                override fun onStartTrackingTouch(seekBar: SeekBar?) = Unit
                override fun onStopTrackingTouch(seekBar: SeekBar?) = Unit
            })
        }

        // by layer, by block, a colour of one's own
        val chips = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, pad / 2, 0, pad / 2)
        }
        fun chip(label: Int, glyph: Glyph, onClick: () -> Unit) {
            val p = CadUi.pill(context, context.getString(label), CadUi.Look.NORMAL, glyph, onClick)
            chips.addView(p, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = pad / 2 })
        }
        if (special) {
            chip(R.string.pick_by_layer, Glyph(R.drawable.ic_layers, R.string.tip_color_by_layer)) {
                choice = ColorChoice.BY_LAYER
                paletteView.chosen = -1
                refresh()
            }
            chip(R.string.pick_by_block, Glyph(R.drawable.ic_palette, R.string.tip_color_by_block)) {
                choice = ColorChoice.BY_BLOCK
                paletteView.chosen = -1
                refresh()
            }
        }
        chip(R.string.color_custom, Glyph(R.drawable.ic_palette, R.string.tip_color_custom)) {
            sliders.visibility = if (sliders.visibility == View.VISIBLE) View.GONE else View.VISIBLE
            val base = choice.shown() ?: 0xFFFFFF
            syncing = true
            setBars(base)
            syncing = false
        }
        root.addView(chips)
        root.addView(paletteView, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        root.addView(sliders)
        refresh()

        val scroll = ScrollView(context)
        scroll.addView(root)
        AlertDialog.Builder(context)
            .setTitle(title)
            .setView(scroll)
            .setPositiveButton(context.getString(R.string.ed_apply)) { _, _ -> onPick(choice) }
            .setNegativeButton(context.getString(R.string.s0134), null)
            .show()
    }
}
