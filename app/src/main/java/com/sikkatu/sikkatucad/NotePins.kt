// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Typeface
import kotlin.math.hypot

/** What lies over the sheet and is no part of the drawing, drawn by its owner: [NotePins]. */
interface SheetOver {
    fun draw(canvas: Canvas, place: SheetPlace)
}

/** The pin of a note, as large on every zoom: its tip is at the place, its head above it has the number. */
class PinPainter(private val density: Float) {
    private val r = 12f * density
    private val tail = 10f * density
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.5f * density
        color = 0xffffffff.toInt()
    }
    private val letters = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0xffffffff.toInt()
        textAlign = Paint.Align.CENTER
        typeface = Typeface.DEFAULT_BOLD
    }
    private val path = Path()

    fun draw(canvas: Canvas, x: Float, y: Float, number: String, color: Int, k: Float = 1f) {
        val cy = y - tail * k - r * k
        fill.color = color
        path.rewind()
        path.moveTo(x, y)
        path.lineTo(x - r * k * 0.62f, cy + r * k * 0.7f)
        path.lineTo(x + r * k * 0.62f, cy + r * k * 0.7f)
        path.close()
        canvas.drawPath(path, fill)
        canvas.drawCircle(x, cy, r * k, fill)
        canvas.drawCircle(x, cy, r * k, edge)
        letters.textSize = (if (number.length > 2) 10f else 13f) * density * k
        canvas.drawText(number, x, cy - (letters.ascent() + letters.descent()) / 2, letters)
    }

    /** Whether a touch at [x], [y] is for the pin with its tip at [px], [py]: on its head, or on the place itself. */
    fun isUnder(x: Float, y: Float, px: Float, py: Float): Boolean = hypot(x - px, y - (py - tail - r)) <= r * 1.4f || hypot(x - px, y - py) <= tail
}

/**
 * The notes over the sheet: a numbered pin on each place and what is drawn around it. They keep their size whatever the zoom;
 * the one of the note [chosen] is larger.
 */
class NotePins(context: Context, val notes: List<SheetNote>, private val chosen: String? = null) : SheetOver {
    private val density = context.resources.displayMetrics.density
    private val pin = PinPainter(density)
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2.5f * density
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val path = Path()

    override fun draw(canvas: Canvas, place: SheetPlace) {
        for (n in notes) {
            val at = n.at ?: continue
            val color = if (n.done) DONE else OPEN
            line.color = color
            for (p in n.paths) {
                path.rewind()
                p.forEachIndexed { i, q -> if (i == 0) path.moveTo(place.x(q.x), place.y(q.y)) else path.lineTo(place.x(q.x), place.y(q.y)) }
                canvas.drawPath(path, line)
            }
            pin.draw(canvas, place.x(at.x), place.y(at.y), "${n.number}", color, if (n.guid == chosen) 1.35f else 1f)
        }
    }

    /** The note whose pin is under a touch at [p] of the drawing, with the sheet at [place]; the last one drawn lies on top. */
    fun under(p: Point2, place: SheetPlace): SheetNote? {
        val (x, y) = place.x(p.x) to place.y(p.y)
        return notes.lastOrNull { n ->
            val at = n.at ?: return@lastOrNull false
            pin.isUnder(x, y, place.x(at.x), place.y(at.y))
        }
    }

    companion object {
        /** The colours of the pins on paper too. */
        const val OPEN = 0xffc62828.toInt()
        const val DONE = 0xff2e7d32.toInt()
    }
}
