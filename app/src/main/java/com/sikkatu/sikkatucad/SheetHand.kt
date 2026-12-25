// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import kotlin.math.hypot

/**
 * What one finger does on the sheet while a tool holds it ([DxfCanvasView.hold]). Two fingers move and zoom the sheet as
 * always: when the second one comes, the touch of the first counts for nothing ([drop]).
 */
interface SheetHand {
    fun down(at: Aim)
    fun move(at: Aim)
    fun up(at: Aim)
    fun drop()

    /** What the tool shows over the sheet, at every frame and in the magnifier too. */
    fun draw(pen: SheetPen)

    /** The finger looks for a place, and the magnifier shows what it covers. */
    val seeks: Boolean get() = true
}

/** Where a finger is, in units of the drawing and not drawn to anything; [reach]: how far a touch reaches; [held]: for how many ms. */
class Aim(val point: Point2, val reach: Double, val held: Long)

/** Draws over the sheet what a tool wants to show, in units of the drawing. */
class SheetPen(context: Context, private val painter: SheetPainterOf) {
    /** How a line is meant. */
    enum class Tone(val color: Int, val width: Float, val dashed: Boolean = false) {
        /** It would go. */
        GONE(0xffff5252.toInt(), 3.5f),

        /** It would come. */
        COME(0xff5df28a.toInt(), 3.5f),

        /** What the tool took hold of. */
        HELD(0xffffd166.toInt(), 3f),

        /** The way of the finger. */
        WAY(0xffffffff.toInt(), 1.6f, dashed = true),

        /** A frame that takes what lies in it as a whole, and one that takes whatever it touches. */
        INSIDE(0xff6fb7ff.toInt(), 1.8f),
        TOUCH(0xff6ee7a0.toInt(), 1.8f, dashed = true),
    }

    private val density = context.resources.displayMetrics.density
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val letters = Paint(Paint.ANTI_ALIAS_FLAG)
    private val dashes = DashPathEffect(floatArrayOf(7f * density, 5f * density), 0f)
    private val path = Path()
    private val box = RectF()

    private lateinit var canvas: Canvas
    private lateinit var place: SheetPlace

    /** The pen writes on [canvas], which shows the sheet at [place]. */
    fun on(canvas: Canvas, place: SheetPlace): SheetPen {
        this.canvas = canvas
        this.place = place
        return this
    }

    private fun set(tone: Tone) {
        line.color = tone.color
        line.strokeWidth = tone.width * density
        line.pathEffect = if (tone.dashed) dashes else null
    }

    fun shapes(all: List<PickShape>, tone: Tone) {
        set(tone)
        for (s in all) shape(s, tone)
    }

    private fun shape(s: PickShape, tone: Tone) {
        when (s) {
            is PickShape.Line -> canvas.drawLine(place.x(s.x0), place.y(s.y0), place.x(s.x1), place.y(s.y1), line)
            is PickShape.Poly -> way(s.xy.size / 2, s.closed) { s.xy[it * 2] to s.xy[it * 2 + 1] }
            is PickShape.Circle -> canvas.drawCircle(place.x(s.x), place.y(s.y), (s.r * place.k).toFloat(), line)
            is PickShape.Arc -> {
                val (x, y, r) = Triple(place.x(s.x), place.y(s.y), (s.r * place.k).toFloat())
                box.set(x - r, y - r, x + r, y + r)
                canvas.drawArc(box, -s.a0.toFloat(), -SheetPainter.sweepOf(s.a0, s.a1).toFloat(), false, line)
            }
            is PickShape.Dot -> dot(Point2(s.x, s.y), tone)
            is PickShape.Words -> words(s, tone)
        }
    }

    /** The letters of a dimension, as high and as wide as they will be. */
    private fun words(s: PickShape.Words, tone: Tone) {
        val cap = s.height * place.k
        if (cap < 2.0) return
        letters.color = tone.color
        letters.textScaleX = 1f
        letters.textSize = DrawingText.textSize(cap, painter.capRatio)
        letters.textScaleX = DrawingText.scaleX(s.width?.times(place.k), letters.measureText(s.text).toDouble())
        val (x, y) = place.x(s.x) to place.y(s.y)
        canvas.save()
        canvas.rotate(-s.degrees.toFloat(), x, y)
        canvas.drawText(s.text, x, y, letters)
        canvas.restore()
    }

    private fun way(n: Int, closed: Boolean, at: (Int) -> Pair<Double, Double>) {
        path.rewind()
        for (i in 0 until n) at(i).let { (x, y) -> if (i == 0) path.moveTo(place.x(x), place.y(y)) else path.lineTo(place.x(x), place.y(y)) }
        if (closed) path.close()
        canvas.drawPath(path, line)
    }

    fun way(points: List<Point2>, tone: Tone) {
        set(tone)
        if (points.size > 1) way(points.size, false) { points[it].x to points[it].y }
    }

    /** A frame between two corners, with a light fill. */
    fun frame(a: Point2, b: Point2, tone: Tone) {
        box.set(minOf(place.x(a.x), place.x(b.x)), minOf(place.y(a.y), place.y(b.y)), maxOf(place.x(a.x), place.x(b.x)), maxOf(place.y(a.y), place.y(b.y)))
        fill.color = Color.argb(34, Color.red(tone.color), Color.green(tone.color), Color.blue(tone.color))
        canvas.drawRect(box, fill)
        set(tone)
        canvas.drawRect(box, line)
    }

    /** A name in the middle of what it names, [under] what the sheet itself has written there; none when what it names is less [wide]. */
    fun name(text: String, at: Point2, tone: Tone, under: Boolean = false, wide: Double = Double.MAX_VALUE) {
        letters.color = tone.color
        letters.textScaleX = 1f
        letters.textSize = 18f * density
        if (letters.measureText(text) > wide * place.k) return
        canvas.drawText(text, place.x(at.x) - letters.measureText(text) / 2, place.y(at.y) - (letters.ascent() + letters.descent()) / 2 + if (under) 1.8f * letters.textSize else 0f, letters)
    }

    fun dot(p: Point2, tone: Tone) {
        fill.color = tone.color
        canvas.drawCircle(place.x(p.x), place.y(p.y), 4.5f * density, fill)
    }

    /** The objects [which] of the sheet as they would be, seen in a mirror that stands on the line from [a] to [b]. */
    fun mirrored(which: Set<String>, a: Point2, b: Point2) {
        val (ax, ay) = place.x(a.x) to place.y(a.y)
        val angle = Math.toDegrees(kotlin.math.atan2((place.y(b.y) - ay).toDouble(), (place.x(b.x) - ax).toDouble())).toFloat()
        if (hypot(b.x - a.x, b.y - a.y) == 0.0) return
        canvas.save()
        canvas.translate(ax, ay)
        canvas.rotate(angle)
        canvas.scale(1f, -1f)
        canvas.rotate(-angle)
        canvas.translate(-ax, -ay)
        painter.objects(canvas, which, place, mirror = -angle.toDouble())
        canvas.restore()
    }
}

/** What a [SheetPen] needs of the canvas that it draws for. */
interface SheetPainterOf {
    /** Capitals of the screen's font over its em. */
    val capRatio: Double

    /** Draws the objects with these handles (no more of them than a finger can wait for); [mirror]: see [SheetPainter.mirror]. */
    fun objects(canvas: Canvas, handles: Set<String>, place: SheetPlace, mirror: Double? = null)
}

/**
 * The magnifier: a window in a corner that shows what the finger covers, three times as large. It stands at the upper left,
 * and goes to the right when the finger comes there.
 */
class Loupe(context: Context) {
    private val density = context.resources.displayMetrics.density
    private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2f * density
        color = context.getColor(R.color.accent)
    }
    private val cross = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = density
        color = Color.argb(170, 255, 255, 255)
    }
    private val round = Path()
    private var right = false

    /** Where the finger is on the canvas; null: the magnifier is away. */
    var at: Pair<Float, Float>? = null
        private set

    fun aim(x: Float, y: Float) {
        at = x to y
    }

    fun away() {
        at = null
        right = false
    }

    /** The window on a canvas of this size: in a corner, below the row of buttons if there is room. */
    fun window(width: Int, height: Int): RectF {
        val side = minOf(150f * density, 0.42f * minOf(width, height))
        val gap = 12f * density
        val top = if (height > 2 * side) 64f * density else gap
        val (x, y) = at ?: (0f to 0f)
        val near = side + 5 * gap
        // it stays where it is until the finger comes near
        if (y < top + near - gap && (if (right) x > width - near else x < near)) right = !right
        val left = if (right) width - gap - side else gap
        return RectF(left, top, left + side, top + side)
    }

    /** [sheet] draws the sheet into the window, whose middle is under the finger. */
    fun draw(canvas: Canvas, window: RectF, sheet: () -> Unit) {
        val r = 14f * density
        canvas.save()
        round.rewind()
        round.addRoundRect(window, r, r, Path.Direction.CW)
        canvas.clipPath(round)
        sheet()
        val (x, y) = window.centerX() to window.centerY()
        val arm = 9f * density
        canvas.drawLine(x - arm, y, x + arm, y, cross)
        canvas.drawLine(x, y - arm, x, y + arm, cross)
        canvas.restore()
        canvas.drawRoundRect(window, r, r, edge)
    }

    companion object {
        const val TIMES = 3f

        /** A finger that rests or slides this long is looking for a place; a tap is over by then. */
        const val AFTER_MS = 130L
        private const val FILE = "view_options"
        private const val KEY = "loupe"

        fun isOn(context: Context): Boolean = context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE).getBoolean(KEY, true)

        fun set(context: Context, on: Boolean) =
            context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit().putBoolean(KEY, on).apply()
    }
}

/** Rounds a length that a finger gave to a number that a person would write (steps of 1, 2 or 5): it goes at most [off] away. */
fun roundLength(value: Double, off: Double): Double {
    if (!value.isFinite() || !(off > 0.0)) return value
    val pow = Math.pow(10.0, Math.floor(Math.log10(off * 2)))
    val step = (listOf(5.0, 2.0, 1.0).firstOrNull { it * pow <= off * 2 } ?: 1.0) * pow
    val n = Math.round(value / step)
    // a step below one is a whole part of one: dividing by it gives 0.3 where multiplying gives 0.30000000000000004
    return if (step >= 1.0) n * step else n / Math.round(1.0 / step).toDouble()
}
