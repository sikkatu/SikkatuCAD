// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.os.Bundle
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.Toast
import androidx.activity.addCallback
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import java.io.File
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

/**
 * A photograph of a note, to look at from near by and to draw on: a finger shows what is meant. What is drawn becomes a part
 * of the picture when it is kept.
 */
class PhotoActivity : AppCompatActivity(), UnsavedEdits {
    /** There is a note under it that is being written. */
    override fun hasUnsavedEdits(): Boolean = true

    private lateinit var board: PhotoBoard
    private lateinit var tools: FlowLayout
    private lateinit var file: File

    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLanguageContext.wrap(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        file = File(intent.getStringExtra(EXTRA_FILE).orEmpty())
        val picture = runCatching { UnderlayPictures.photo(file) }.getOrElse {
            Toast.makeText(this, getString(R.string.nt_no_picture), Toast.LENGTH_LONG).show()
            return finish()
        }
        board = PhotoBoard(this, picture) { showTools() }
        tools = FlowLayout(this).apply {
            hGap = CadUi.dp(context, 8)
            vGap = CadUi.dp(context, 6)
            setPadding(CadUi.dp(context, 12), CadUi.dp(context, 8), CadUi.dp(context, 12), CadUi.dp(context, 10))
        }
        val match = ViewGroup.LayoutParams.MATCH_PARENT
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(getColor(R.color.panelDark))
            addView(board, LinearLayout.LayoutParams(match, 0, 1f))
            addView(tools, LinearLayout.LayoutParams(match, ViewGroup.LayoutParams.WRAP_CONTENT))
        })
        onBackPressedDispatcher.addCallback(this) { leave() }
        showTools()
    }

    private fun pill(label: Int, look: CadUi.Look = CadUi.Look.NORMAL, act: () -> Unit) = tools.addView(CadUi.pill(this, getString(label), look, ButtonGlyphs.of(label), act))

    private fun lit(on: Boolean) = if (on) CadUi.Look.PRIMARY else CadUi.Look.NORMAL

    private fun showTools() {
        tools.removeAllViews()
        if (intent.getBooleanExtra(EXTRA_CHANGE, false)) {
            pill(R.string.nt_line, lit(board.pen == PhotoBoard.Pen.LINE)) { choose(PhotoBoard.Pen.LINE) }
            pill(R.string.nt_arrow, lit(board.pen == PhotoBoard.Pen.ARROW)) { choose(PhotoBoard.Pen.ARROW) }
            if (board.pen != null) for ((name, color) in COLORS) tools.addView(CadUi.iconButton(this, getString(name), lit(board.color == color), Glyph(R.drawable.ic_t_point, name)) {
                board.color = color
                showTools()
            }.apply { (this as? android.widget.ImageView)?.imageTintList = android.content.res.ColorStateList.valueOf(color) }, ViewGroup.LayoutParams(CadUi.dp(this, 42), CadUi.dp(this, 42)))
            if (board.isDrawnOn) pill(R.string.nt_undo) { board.undo() }
            pill(R.string.nt_photo_remove, CadUi.Look.DANGER) { answer(REMOVE) }
        }
        pill(if (board.isDrawnOn) R.string.nt_photo_keep else R.string.viewer_back, CadUi.Look.PRIMARY) { if (board.isDrawnOn) keep() else finish() }
    }

    /** The same pen once more puts it down: one finger moves the picture again. */
    private fun choose(pen: PhotoBoard.Pen) {
        board.pen = if (board.pen == pen) null else pen
        showTools()
    }

    private fun leave() {
        if (!board.isDrawnOn) return finish()
        AlertDialog.Builder(this)
            .setMessage(R.string.nt_photo_ask)
            .setPositiveButton(R.string.nt_photo_keep) { _, _ -> keep() }
            .setNegativeButton(R.string.nt_leave) { _, _ -> finish() }
            .setNeutralButton(R.string.s0134, null)
            .show()
    }

    private fun keep() {
        val done = runCatching { UnderlayPictures.write(board.whole(), file) }
        done.onSuccess { answer(DRAWN) }.onFailure { Toast.makeText(this, getString(R.string.ed_save_failed, it.message.orEmpty()), Toast.LENGTH_LONG).show() }
    }

    private fun answer(what: String) {
        setResult(RESULT_OK, Intent().putExtra(EXTRA_FILE, file.path).putExtra(EXTRA_ANSWER, what))
        finish()
    }

    companion object {
        const val EXTRA_FILE = "file"
        const val EXTRA_ANSWER = "answer"
        private const val EXTRA_CHANGE = "change"
        const val REMOVE = "remove"
        const val DRAWN = "drawn"
        private val COLORS = listOf(R.string.nt_red to 0xffff1744.toInt(), R.string.nt_yellow to 0xffffea00.toInt(), R.string.nt_blue to 0xff2979ff.toInt(), R.string.nt_white to 0xffffffff.toInt())

        /** Shows [file]; with [change] it may be drawn on ([DRAWN]: the file is another one now) or taken away ([REMOVE]). */
        fun intent(c: Context, file: File, change: Boolean): Intent = Intent(c, PhotoActivity::class.java).putExtra(EXTRA_FILE, file.path).putExtra(EXTRA_CHANGE, change)
    }
}

/** The picture under the pen. One finger draws while there is a [pen], and moves the picture without one; two bring it nearer. */
@SuppressLint("ViewConstructor")
class PhotoBoard(context: Context, private val picture: Bitmap, private val changed: () -> Unit) : View(context) {
    enum class Pen { LINE, ARROW }

    private class Stroke(val pen: Pen, val color: Int, val points: ArrayList<Pair<Float, Float>>)

    var pen: Pen? = null
    var color = 0xffff1744.toInt()

    private val strokes = ArrayList<Stroke>()
    private var now: Stroke? = null

    val isDrawnOn: Boolean get() = strokes.isNotEmpty()

    /** From pixels of the picture to those of the view. */
    private val at = Matrix()
    private val back = Matrix()
    private val smooth = Paint(Paint.FILTER_BITMAP_FLAG)
    private val ink = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
        // as wide on every picture
        strokeWidth = maxOf(picture.width, picture.height) / 160f
    }

    fun undo() {
        if (strokes.isEmpty()) return
        strokes.removeAt(strokes.size - 1)
        invalidate()
        changed()
    }

    /** The picture with what is drawn on it. */
    fun whole(): Bitmap = picture.copy(Bitmap.Config.ARGB_8888, true).also { b -> Canvas(b).let { c -> strokes.forEach { draw(c, it) } } }

    private fun draw(canvas: Canvas, s: Stroke) {
        val path = Path()
        val p = s.points
        p.forEachIndexed { i, (x, y) -> if (i == 0) path.moveTo(x, y) else path.lineTo(x, y) }
        if (s.pen == Pen.ARROW && p.size > 1) {
            val (tip, tail) = p.last() to p.first()
            val back = atan2(tail.second - tip.second, tail.first - tip.first)
            val head = maxOf(ink.strokeWidth * 4, hypot(tail.first - tip.first, tail.second - tip.second) * 0.16f)
            for (side in listOf(0.45f, -0.45f)) {
                path.moveTo(tip.first, tip.second)
                path.lineTo(tip.first + head * cos(back + side), tip.second + head * sin(back + side))
            }
        }
        ink.color = s.color
        canvas.drawPath(path, ink)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        val k = minOf(w.toFloat() / picture.width, h.toFloat() / picture.height)
        at.setScale(k, k)
        at.postTranslate((w - picture.width * k) / 2, (h - picture.height * k) / 2)
    }

    override fun onDraw(canvas: Canvas) {
        canvas.save()
        canvas.concat(at)
        canvas.drawBitmap(picture, 0f, 0f, smooth)
        strokes.forEach { draw(canvas, it) }
        now?.let { draw(canvas, it) }
        canvas.restore()
    }

    private val pinch = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(d: ScaleGestureDetector): Boolean {
            at.postScale(d.scaleFactor, d.scaleFactor, d.focusX, d.focusY)
            invalidate()
            return true
        }
    })

    private var last = 0f to 0f
    private var many = false

    private fun middle(e: MotionEvent): Pair<Float, Float> {
        var (x, y) = 0f to 0f
        for (i in 0 until e.pointerCount) {
            x += e.getX(i)
            y += e.getY(i)
        }
        return x / e.pointerCount to y / e.pointerCount
    }

    private fun onPicture(x: Float, y: Float): Pair<Float, Float> {
        at.invert(back)
        val p = floatArrayOf(x, y)
        back.mapPoints(p)
        return p[0] to p[1]
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        pinch.onTouchEvent(event)
        val p = pen
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                many = false
                last = event.x to event.y
                now = p?.let { Stroke(it, color, arrayListOf(onPicture(event.x, event.y))) }
            }
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_POINTER_UP -> {
                many = true
                now = null
                last = middle(event)
                invalidate()
            }
            MotionEvent.ACTION_MOVE -> {
                val s = now
                if (s != null) {
                    val q = onPicture(event.x, event.y)
                    if (s.pen == Pen.ARROW && s.points.size > 1) s.points[1] = q else s.points += q
                } else {
                    val m = middle(event)
                    if (event.pointerCount > 1 || !many) at.postTranslate(m.first - last.first, m.second - last.second)
                    last = m
                }
                invalidate()
            }
            MotionEvent.ACTION_UP -> {
                now?.takeIf { it.points.size > 1 }?.let {
                    strokes += it
                    changed()
                }
                now = null
                invalidate()
            }
            MotionEvent.ACTION_CANCEL -> now = null
        }
        return true
    }
}
