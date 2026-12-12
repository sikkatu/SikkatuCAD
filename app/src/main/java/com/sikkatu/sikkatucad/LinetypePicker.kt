// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Canvas
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import org.json.JSONObject

/** One row of the list: a name, the picture in text and the pattern (drawing units; positive dash, negative gap, zero dot). */
data class LinetypeEntry(val name: String, val description: String, val pattern: List<Double>, val inDrawing: Boolean) {
    companion object {
        /** From the reply of `linetypes`: the linetypes of the drawing first, then the standard ones it does not have yet. */
        fun listFrom(reply: JSONObject): List<LinetypeEntry> {
            fun rows(key: String): List<LinetypeEntry> {
                val a = reply.optJSONArray(key) ?: return emptyList()
                return (0 until a.length()).mapNotNull { i ->
                    val o = a.optJSONObject(i) ?: return@mapNotNull null
                    val name = o.optString("name").takeIf { it.isNotBlank() } ?: return@mapNotNull null
                    val p = o.optJSONArray("pattern")
                    LinetypeEntry(
                        name,
                        o.optString("description"),
                        if (p == null) emptyList() else List(p.length()) { k -> p.optDouble(k, 0.0) },
                        o.optBoolean("in_drawing", false)
                    )
                }
            }
            return rows("drawing") + rows("standard")
        }
    }
}

/** A short piece of line drawn with a pattern, always the same size on the screen whatever the units of the drawing. */
private class LineSampleView(context: Context, private val pattern: List<Double>, private val strokeColor: Int) : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = CadUi.dp(context, 2).toFloat()
        color = strokeColor
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        setMeasuredDimension(resolveSize(CadUi.dp(context, 120), widthMeasureSpec), CadUi.dp(context, 32))
    }

    override fun onDraw(canvas: Canvas) {
        val y = height / 2f
        val total = pattern.sumOf { Math.abs(it) }
        // one period is about 28 dp wide: the same picture for every drawing, only the proportions of the pattern count
        val perUnit = if (total > 0.0) CadUi.dp(context, 28) / total else 1.0
        val dashes = LinePattern.intervals(pattern, perUnit, dotPx = paint.strokeWidth.toDouble(), minPeriodPx = 0.0)
        paint.pathEffect = if (dashes != null) DashPathEffect(dashes, 0f) else null
        canvas.drawLine(0f, y, width.toFloat(), y, paint)
    }
}

/** The dialog that picks a linetype from samples: by layer, solid, the ones the drawing has, the standard ones. */
object LinetypePicker {

    const val BY_LAYER = "ByLayer"
    const val SOLID = "Continuous"

    /**
     * Shows the list. [current] is marked; [onPick] gets the name (`ByLayer`, `Continuous` or a name from the list: a standard
     * one that the drawing lacks is added by the core when it is set).
     */
    fun show(base: Context, title: String, current: String, entries: List<LinetypeEntry>, byLayer: Boolean = true, onPick: (String) -> Unit) {
        val context = CadUi.dialogContext(base)
        val pad = CadUi.dp(context, 12)
        val list = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad / 2, pad, pad / 2)
        }
        lateinit var dialog: AlertDialog

        fun row(label: String, pattern: List<Double>, name: String) {
            val isCurrent = name.equals(current, ignoreCase = true) ||
                (name == BY_LAYER && (current.isBlank() || current.equals("bylayer", ignoreCase = true)))
            val line = LinearLayout(context).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(pad, pad / 2, pad, pad / 2)
                isClickable = true
                isFocusable = true
                setOnClickListener {
                    dialog.dismiss()
                    onPick(name)
                }
            }
            val text = TextView(context).apply {
                text = label
                textSize = 14f
                CadUi.darkText(this)
                if (isCurrent) setTypeface(typeface, android.graphics.Typeface.BOLD)
            }
            line.addView(LineSampleView(context, pattern, text.currentTextColor), LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            line.addView(text, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1.4f).apply { marginStart = pad })
            if (isCurrent) line.setBackgroundColor(0x2238BDF8)
            CadUi.tip(line, label)
            list.addView(line, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }

        fun header(caption: String) {
            list.addView(
                TextView(context).apply {
                    text = caption
                    textSize = 12f
                    CadUi.darkText(this, secondary = true)
                    setPadding(pad, pad, pad, 0)
                },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            )
        }

        if (byLayer) row(context.getString(R.string.pick_by_layer), emptyList(), BY_LAYER)
        row(context.getString(R.string.lt_solid), emptyList(), SOLID)
        val mine = entries.filter { it.inDrawing && !it.name.equals(SOLID, ignoreCase = true) }
        if (mine.isNotEmpty()) {
            header(context.getString(R.string.lt_in_drawing))
            mine.forEach { row(it.name + (if (it.description.isNotBlank()) "  " + it.description else ""), it.pattern, it.name) }
        }
        val standard = entries.filter { !it.inDrawing }
        if (standard.isNotEmpty()) {
            header(context.getString(R.string.lt_standard))
            standard.forEach { row(it.name + (if (it.description.isNotBlank()) "  " + it.description else ""), it.pattern, it.name) }
        }

        val scroll = ScrollView(context)
        scroll.addView(list)
        dialog = AlertDialog.Builder(context)
            .setTitle(title)
            .setView(scroll)
            .setNegativeButton(context.getString(R.string.s0134), null)
            .create()
        dialog.show()
    }
}
