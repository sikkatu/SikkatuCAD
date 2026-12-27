// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

/** Bars of one diameter, steel and shape: a row of `positions` of the core (`rebar`). */
class BarPosition(o: JSONObject) {
    val mark: String = o.optString("mark")
    val given: Boolean = o.optBoolean("given")

    /** Millimetres; the lengths in metres. */
    val diameter: Double = o.optDouble("diameter") * 1000.0
    val steel: String? = if (o.isNull("steel")) null else o.optString("steel")
    val length: Double = o.optDouble("length")
    val count: Int = o.optInt("count")
    val total: Double = o.optDouble("total")
    val mass: Double = o.optDouble("mass")
    val form: String? = o.optString("form").ifEmpty { null }

    /** The sides in millimetres: between the inner faces for a stirrup, over the outer ones for any other bar. */
    val sides: List<Double> = numbers(o.optJSONArray("sides"))
    val angles: List<Double> = numbers(o.optJSONArray("angles"))
    val sketch: List<Pair<Float, Float>> = o.optJSONArray("sketch")?.let { a ->
        List(a.length()) { i -> a.getJSONArray(i).let { it.getDouble(0).toFloat() to it.getDouble(1).toFloat() } }
    }.orEmpty()

    /** "Ø12 A500C". */
    fun size(): String = listOfNotNull("Ø" + AppLanguage.formatNumber(diameter, 1, minDecimals = 0), steel).joinToString(" ")

    companion object {
        private fun numbers(a: JSONArray?) = a?.let { List(it.length()) { i -> it.getDouble(i) } }.orEmpty()

        /** A word for the shape of a bar; null for one that has no name. */
        val FORMS = mapOf(
            "straight" to R.string.bars_f_straight, "angle" to R.string.bars_f_angle, "u" to R.string.bars_f_u, "z" to R.string.bars_f_z,
            "crank" to R.string.bars_f_crank, "hook" to R.string.bars_f_hook, "hooks" to R.string.bars_f_hook, "stirrup" to R.string.bars_f_stirrup,
            "ring" to R.string.bars_f_ring, "bent" to R.string.bars_f_bent,
        )
    }
}

/** The shape of a bar with its sides, without a scale. */
class BarSketch(c: Context, private val bar: BarPosition) : View(c) {
    private val dp = resources.displayMetrics.density
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2.5f * dp
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        color = c.getColor(R.color.accent)
    }
    private val words = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textSize = 11f * resources.displayMetrics.scaledDensity
        textAlign = Paint.Align.CENTER
        color = c.getColor(R.color.panelTextPrimary)
    }

    init {
        contentDescription = bar.sides.joinToString(" × ") { AppLanguage.formatNumber(it, 0) }
    }

    override fun onDraw(canvas: Canvas) {
        val p = bar.sketch
        if (p.size < 2) return
        val room = 20f * dp
        val (x0, x1) = p.minOf { it.first } to p.maxOf { it.first }
        val (y0, y1) = p.minOf { it.second } to p.maxOf { it.second }
        val scale = minOf((width - 2 * room) / (x1 - x0).coerceAtLeast(0.01f), (height - 2 * room) / (y1 - y0).coerceAtLeast(0.01f))
        fun x(i: Int) = width / 2f + (p[i].first - (x0 + x1) / 2) * scale
        fun y(i: Int) = height / 2f - (p[i].second - (y0 + y1) / 2) * scale
        val way = Path().apply {
            moveTo(x(0), y(0))
            for (i in 1 until p.size) lineTo(x(i), y(i))
        }
        canvas.drawPath(way, line)
        if (bar.sides.size != p.size - 1) return
        // every side has its length beside it, away from the middle of the shape
        val (mx, my) = p.indices.map { x(it) }.average().toFloat() to p.indices.map { y(it) }.average().toFloat()
        val told = HashSet<Pair<Long, Int>>()
        for (i in bar.sides.indices) {
            val (cx, cy) = (x(i) + x(i + 1)) / 2 to (y(i) + y(i + 1)) / 2
            val (dx, dy) = x(i + 1) - x(i) to y(i + 1) - y(i)
            val len = kotlin.math.hypot(dx, dy).coerceAtLeast(1f)
            var (nx, ny) = -dy / len to dx / len
            if (nx * (cx - mx) + ny * (cy - my) < 0 || (p.size == 2 && ny > 0)) {
                nx = -nx
                ny = -ny
            }
            // of two sides alike that face each other one is enough
            val level = if (kotlin.math.abs(dx) > kotlin.math.abs(dy)) 0 else 1
            if (!told.add(Math.round(bar.sides[i]) to level)) continue
            val text = AppLanguage.formatNumber(bar.sides[i], 0)
            val off = 9f * dp + kotlin.math.abs(nx) * words.measureText(text) / 2
            canvas.drawText(text, cx + nx * off, cy + ny * 11f * dp + words.textSize * 0.35f, words)
        }
    }
}

/** What a touched bar is, over its properties: its shape, its position, how many of them there are and where it lies. */
object BarCard {
    /** [about]: the answer of `rebar` about the bar, [q]: that of `quick_report`. */
    fun of(c: Context, about: JSONObject, q: JSONObject?): View {
        val dp = { v: Int -> CadUi.dp(c, v) }
        val lines = lines(about, q) { id, args -> c.getString(id, *args) }
        val row = LinearLayout(c).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, dp(4), 0, dp(4))
        }
        about.optJSONObject("position")?.let { BarPosition(it) }?.takeIf { it.sketch.size > 1 }?.let {
            row.addView(BarSketch(c, it), LinearLayout.LayoutParams(dp(150), dp(96)).apply { marginEnd = dp(10) })
        }
        row.addView(TextView(c).apply {
            text = lines.joinToString("\n")
            textSize = 13f
            setLineSpacing(0f, 1.15f)
            CadUi.darkText(this)
        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        return row
    }

    fun lines(about: JSONObject, q: JSONObject?, say: Say): List<String> {
        val out = ArrayList<String>()
        val m = say.word(R.string.scale_unit_m)
        val kg = say.word(R.string.takeoff_unit_kg)
        val p = about.optJSONObject("position")?.let { BarPosition(it) }
        if (p != null) {
            val form = BarPosition.FORMS[p.form]?.let { say.word(it) }
            out += listOfNotNull(say(R.string.bars_position_of, arrayOf(p.mark)), form).joinToString(" · ")
            out += "${p.size()} · ${AppLanguage.formatNumber(p.length, 3)} $m"
            out += say(R.string.bars_alike, arrayOf(AppLanguage.formatNumber(p.count.toDouble(), 0), AppLanguage.formatNumber(p.total, 1), AppLanguage.formatNumber(p.mass, 1), m, kg))
        } else if (q != null) {
            out += QuickReport.lines(JSONObject(q.toString()).put("host", JSONObject.NULL), say)
        }
        about.optJSONObject("host")?.let { h ->
            out += "${say.word(R.string.q_host)}: " + listOf(h.optString("name").ifBlank { h.optString("class").removePrefix("Ifc") }, h.optString("storey")).filter { it.isNotBlank() && it != "null" }.joinToString(", ")
        }
        if (about.has("laid")) out += say.word(if (about.optBoolean("frozen")) R.string.lay_held else R.string.lay_by_rule)
        out += say.word(R.string.bars_again)
        return out
    }
}
