// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import kotlin.math.abs
import kotlin.math.cos

/** What of a drawing is shown, and how: the layers that are hidden, what steps back, what stands out. */
data class SheetLook(
    val hidden: Set<String> = emptySet(),
    val emphasis: DxfCanvasView.Emphasis? = null,
    val faint: ((String?) -> Boolean)? = null,
    /** The texts, by their handles, that a mark over the sheet is written in place of. */
    val replaced: Set<String> = emptySet(),
    val weights: Boolean = true,
) {
    /** [e] is drawn, and does not step back. */
    fun isPlain(e: DxfEntity): Boolean = !SheetPainter.isHidden(e.layer, hidden) && (emphasis == null || emphasis.has(e)) &&
        faint?.invoke(e.layer) != true && !isReplaced(e)

    fun isReplaced(e: DxfEntity): Boolean = e is DxfText && replaced.isNotEmpty() && e.handle?.substringBefore('/') in replaced
}

/**
 * Paints the objects of a drawing. The canvas has one of these for its frames, and the picture of a crowded sheet
 * ([SheetPicture]) one of its own: the paints change from object to object, so a painter belongs to one thread.
 */
internal class SheetPainter(context: Context) {
    private val linePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.entityLine)
        strokeWidth = 2f
        style = Paint.Style.STROKE
    }
    private val markPaint = Paint(linePaint).apply { color = context.getColor(R.color.entityAccent) }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { textSize = 28f }
    private val framePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1f
    }

    /** The halo under what is highlighted. */
    private val haloPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.argb(150, 0xff, 0xc1, 0x07)
        style = Paint.Style.STROKE
        strokeWidth = 10f
        strokeCap = Paint.Cap.ROUND
    }
    private val weightedPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val entityPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val sheetPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = context.getColor(R.color.canvasBg) }
    private val picturePaint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
    private val matrix = Matrix()
    private val path = Path()
    private val box = RectF()

    private var haloPass = false
    private var weights = true

    /** What does not change from one object of a layer to the next, nor from frame to frame. */
    private val marks = HashMap<String, Boolean>()
    private val shownColors = HashMap<Int, Int?>()
    private val dashes = HashMap<List<Double>, DashPathEffect?>()
    private var dashesAt = Double.NaN

    /** Capitals of the screen's font over its em, measured once (С22: a row's capitals are as high as the file says). */
    val capRatio: Double by lazy {
        val probe = Paint(textPaint).apply { textSize = 200f; textScaleX = 1f }
        val r = Rect()
        probe.getTextBounds("H", 0, 1, r)
        (r.height() / 200.0).takeIf { it > 0.3 && it < 1.0 } ?: DrawingText.DEFAULT_CAP_RATIO
    }

    /** The objects of [doc] with the numbers [which], as [look] shows them. [stop] is asked now and then: true breaks off. */
    fun paint(canvas: Canvas, doc: DxfDocument, which: IntArray, look: SheetLook, place: SheetPlace, stop: () -> Boolean = { false }) =
        paint(canvas, which.size, { doc.entities[which[it]] }, look, place, stop)

    /** The objects of [list]. */
    fun paint(canvas: Canvas, list: List<DxfEntity>, look: SheetLook, place: SheetPlace) = paint(canvas, list.size, { list[it] }, look, place) { false }

    private fun paint(canvas: Canvas, n: Int, at: (Int) -> DxfEntity, look: SheetLook, place: SheetPlace, stop: () -> Boolean) {
        weights = look.weights
        val hidden = HashMap<String?, Boolean>()
        val emphasis = look.emphasis
        val isHidden = { e: DxfEntity -> hidden.getOrPut(e.layer) { isHidden(e.layer, look.hidden) } }
        val faint = { e: DxfEntity -> look.faint?.invoke(e.layer) == true || (emphasis != null && !emphasis.isolate && !emphasis.has(e)) }
        val shown = { e: DxfEntity -> !isHidden(e) && (emphasis == null || !emphasis.isolate || emphasis.has(e)) && !look.isReplaced(e) }
        fun pass(which: (DxfEntity) -> Boolean) {
            for (i in 0 until n) {
                if (i % STOP_EVERY == 0 && stop()) return
                val e = at(i)
                if (which(e)) draw(canvas, e, place)
            }
        }
        // С25/С26: what steps back (the other storeys of a sketch, the rest when something is highlighted) is drawn
        // first, through one translucent layer
        val back = look.faint != null || (emphasis != null && !emphasis.isolate)
        if (back) {
            val saved = canvas.saveLayerAlpha(null, FAINT_ALPHA)
            // the names of the rooms under a storey stood between its own names
            val names = { e: DxfEntity -> e is DxfText && look.faint?.invoke(e.layer) == true }
            pass { shown(it) && faint(it) && !names(it) }
            canvas.restoreToCount(saved)
        }
        // what is highlighted gets a halo under it
        if (emphasis != null && emphasis.handles.isNotEmpty()) {
            haloPass = true
            pass { !isHidden(it) && emphasis.has(it) }
            haloPass = false
        }
        pass { shown(it) && !(back && faint(it)) }
    }

    /** A pale halo of [color] under the objects of [list]: they are chosen. */
    fun halo(canvas: Canvas, list: List<DxfEntity>, color: Int, place: SheetPlace) {
        val own = haloPaint.color
        haloPaint.color = color
        haloPass = true
        for (e in list) if (e is DxfText) underText(canvas, e, place) else draw(canvas, e, place)
        haloPass = false
        haloPaint.color = own
    }

    /** The halo of a text is a bar under its letters. */
    private fun underText(canvas: Canvas, e: DxfText, place: SheetPlace) {
        val w = (DrawingText.frameWidth(e.text, e.height, e.width) * place.k).toFloat()
        val (x, y) = place.x(e.position.x) to place.y(e.position.y)
        val mid = y - (e.height * place.k / 2).toFloat()
        val width = haloPaint.strokeWidth
        haloPaint.strokeWidth = (e.height * place.k).toFloat() + width / 2
        canvas.save()
        if (abs(e.rotationDegrees) >= 0.01) canvas.rotate((-e.rotationDegrees).toFloat(), x, y)
        canvas.drawLine(x, mid, x + w, mid, haloPaint)
        canvas.restore()
        haloPaint.strokeWidth = width
    }

    /** One entity of the drawing, in its own colour, weight and pattern. */
    fun draw(canvas: Canvas, entity: DxfEntity, place: SheetPlace) {
        when (entity) {
            is DxfLine -> canvas.drawLine(
                place.x(entity.start.x), place.y(entity.start.y), place.x(entity.end.x), place.y(entity.end.y),
                paintFor(entity, entity.lineWeight, 0.0, place.k),
            )
            is DxfPolyline -> polyline(canvas, entity, place)
            is DxfCircle -> canvas.drawCircle(
                place.x(entity.center.x), place.y(entity.center.y), (entity.radius * place.k).toFloat(),
                paintFor(entity, entity.lineWeight, 0.0, place.k),
            )
            is DxfArc -> {
                val (x, y, r) = Triple(place.x(entity.center.x), place.y(entity.center.y), (entity.radius * place.k).toFloat())
                box.set(x - r, y - r, x + r, y + r)
                // the angles of a drawing go the other way round than those of the screen
                canvas.drawArc(box, -entity.startAngle.toFloat(), -sweepOf(entity).toFloat(), false, paintFor(entity, entity.lineWeight, 0.0, place.k))
            }
            is DxfText -> text(canvas, entity, place)
            // Spec 5.3.5: DxfPoint: a cross of 6 px; DxfFace: a polygon, translucent when it is filled, else its outline
            // without the invisible edges.
            is DxfPoint -> {
                val (x, y, paint) = Triple(place.x(entity.position.x), place.y(entity.position.y), paintOf(entity))
                canvas.drawLine(x - 3f, y, x + 3f, y, paint)
                canvas.drawLine(x, y - 3f, x, y + 3f, paint)
            }
            is DxfFill -> {
                // One path for all loops: even-odd leaves holes and islands as the file says.
                path.rewind()
                path.fillType = Path.FillType.EVEN_ODD
                for (loop in entity.loops) {
                    loop.forEachIndexed { i, p -> if (i == 0) path.moveTo(place.x(p.x), place.y(p.y)) else path.lineTo(place.x(p.x), place.y(p.y)) }
                    path.close()
                }
                canvas.drawPath(path, if (entity.mask && !haloPass) sheetPaint else filled(paintOf(entity)))
            }
            is DxfPicture -> picture(canvas, entity, place)
            is DxfFace -> face(canvas, entity, place)
        }
    }

    /** A picture between its three corners, cut to its outline; one that did not load leaves its frame, which is a line of its own. */
    private fun picture(canvas: Canvas, entity: DxfPicture, place: SheetPlace) {
        if (haloPass || entity.at.size < 3 || entity.edge.size < 3) return
        val image = SheetImages.get(entity.file) ?: return
        val (w, h) = image.width.toFloat() to image.height.toFloat()
        val to = entity.at.take(3).flatMap { listOf(place.x(it.x), place.y(it.y)) }.toFloatArray()
        if (!matrix.setPolyToPoly(floatArrayOf(0f, h, w, h, 0f, 0f), 0, to, 0, 3)) return
        path.rewind()
        entity.edge.forEachIndexed { i, p -> if (i == 0) path.moveTo(place.x(p.x), place.y(p.y)) else path.lineTo(place.x(p.x), place.y(p.y)) }
        path.close()
        val saved = canvas.save()
        canvas.clipPath(path)
        canvas.drawBitmap(image, matrix, picturePaint)
        canvas.restoreToCount(saved)
    }

    private fun face(canvas: Canvas, entity: DxfFace, place: SheetPlace) {
        val points = entity.points
        if (points.isEmpty()) return
        val paint = paintOf(entity)
        if (entity.filled) {
            path.rewind()
            path.fillType = Path.FillType.WINDING
            points.forEachIndexed { i, p -> if (i == 0) path.moveTo(place.x(p.x), place.y(p.y)) else path.lineTo(place.x(p.x), place.y(p.y)) }
            path.close()
            canvas.drawPath(path, filled(paint))
            return
        }
        for (edge in 0 until points.size.coerceAtMost(4)) {
            if ((entity.invisibleMask shr edge) and 1 == 1) continue
            val a = points[edge]
            val b = points[(edge + 1) % points.size]
            canvas.drawLine(place.x(a.x), place.y(a.y), place.x(b.x), place.y(b.y), paint)
        }
    }

    /** A polyline: segment by segment, but as one path when it has a linetype, so the dashes run on across the corners. */
    private fun polyline(canvas: Canvas, entity: DxfPolyline, place: SheetPlace) {
        val paint = paintFor(entity, entity.lineWeight, entity.geomWidth, place.k)
        val points = entity.points
        val closed = entity.closed && points.size > 2
        if (paint.pathEffect != null && points.size > 1) {
            path.rewind()
            points.forEachIndexed { i, p -> if (i == 0) path.moveTo(place.x(p.x), place.y(p.y)) else path.lineTo(place.x(p.x), place.y(p.y)) }
            if (closed) path.close()
            canvas.drawPath(path, paint)
            return
        }
        for (i in 0 until if (closed) points.size else points.lastIndex) {
            val a = points[i]
            val b = points[(i + 1) % points.size]
            canvas.drawLine(place.x(a.x), place.y(a.y), place.x(b.x), place.y(b.y), paint)
        }
    }

    /** The canvas is one that mirrors, over a line of this direction (degrees, as angles of the drawing are); null: it does not. */
    var mirror: Double? = null

    /**
     * One row of a drawing's text (С22). The core gives the left end of its baseline with the alignment of the file
     * applied, the height of a capital and, when the place depended on it, its width: the capitals are drawn as high as
     * the file says at any zoom and the row is stretched to the core's width, so it sits where the file puts it.
     * Capitals under 3 px are a thin frame; under a pixel, nothing.
     */
    private fun text(canvas: Canvas, entity: DxfText, place: SheetPlace) {
        if (entity.text.isEmpty()) return
        val capPx = entity.height * place.k
        val look = DrawingText.look(capPx)
        if (look == DrawingText.Look.NONE) return
        val color = shownColor(entity.color) ?: if (entity.layer.orEmpty().startsWith("GEN_RAW", ignoreCase = true)) RAW_TEXT else Color.WHITE
        val x = place.x(entity.position.x)
        val y = place.y(entity.position.y)
        canvas.save()
        if (abs(entity.rotationDegrees) >= 0.01) canvas.rotate((-entity.rotationDegrees).toFloat(), x, y)
        if (look == DrawingText.Look.FRAME) {
            val w = (DrawingText.frameWidth(entity.text, entity.height, entity.width) * place.k).toFloat()
            framePaint.color = color
            framePaint.alpha = 140
            canvas.drawRect(x, y - capPx.toFloat(), x + w, y, framePaint)
        } else {
            textPaint.color = color
            textPaint.textSize = DrawingText.textSize(capPx, capRatio)
            textPaint.textScaleX = 1f
            val own = textPaint.measureText(entity.text).toDouble()
            textPaint.textScaleX = DrawingText.scaleX(entity.width?.times(place.k), own)
            mirror?.let { axis ->
                // the letters are turned back in their place: a copy in the mirror stays a text that can be read
                val upright = cos(Math.toRadians(2 * axis - entity.rotationDegrees)) > -1e-9
                val (cx, cy) = x + (own * textPaint.textScaleX / 2).toFloat() to y - (capPx / 2).toFloat()
                canvas.translate(cx, cy)
                canvas.scale(if (upright) 1f else -1f, if (upright) -1f else 1f)
                canvas.translate(-cx, -cy)
            }
            canvas.drawText(entity.text, x, y, textPaint)
        }
        canvas.restore()
    }

    /**
     * The paint of an entity: its weight, its own colour when the scene gives one that is not the plain white of a line
     * that says nothing, and its linetype as a dash effect. One reusable paint is enough: whoever asks draws with it
     * before the next one asks.
     */
    private fun paintFor(entity: DxfEntity, weight: Int, geomWidth: Double, pxPerUnit: Double): Paint {
        if (haloPass) return haloPaint
        val base = when {
            !weights || LineWeights.isPlain(weight, geomWidth) -> paintForLayer(entity.layer)
            else -> weightedPaint.apply {
                set(paintForLayer(entity.layer))
                strokeWidth = LineWeights.polylinePx(weight, geomWidth, pxPerUnit)
            }
        }
        val shown = shownColor(entity.color)
        val dash = dashEffect(entity.dash, pxPerUnit)
        if (shown == null && dash == null) return base
        entityPaint.set(base)
        if (shown != null) entityPaint.color = shown
        entityPaint.pathEffect = dash
        return entityPaint
    }

    /** The paint of a fill, a face or a point: its own colour, without a weight or a pattern. */
    private fun paintOf(entity: DxfEntity): Paint {
        if (haloPass) return haloPaint
        val shown = shownColor(entity.color) ?: return paintForLayer(entity.layer)
        entityPaint.set(paintForLayer(entity.layer))
        entityPaint.color = shown
        return entityPaint
    }

    private fun filled(paint: Paint): Paint = fillPaint.apply {
        set(paint)
        alpha = (paint.alpha * 0.5f).toInt().coerceIn(0, 255)
        style = Paint.Style.FILL
    }

    private fun paintForLayer(layer: String?): Paint =
        if (layer != null && marks.getOrPut(layer) { layer.uppercase().contains("MARK") }) markPaint else linePaint

    private fun shownColor(color: Int?): Int? = if (color == null) null else shownColors.getOrPut(color) { EntityColors.display(color) }

    /** The dash effect of a linetype pattern at [pxPerUnit] (one per pattern while the scale stays the same), null for a solid line. */
    private fun dashEffect(pattern: List<Double>?, pxPerUnit: Double): DashPathEffect? {
        if (pattern == null) return null
        if (pxPerUnit != dashesAt) {
            dashes.clear()
            dashesAt = pxPerUnit
        }
        return dashes.getOrPut(pattern) { LinePattern.intervals(pattern, pxPerUnit)?.let { DashPathEffect(it, 0f) } }
    }

    companion object {
        /** С25/С26: how much of an object that steps back is still seen (of 255). */
        private const val FAINT_ALPHA = 70
        private val RAW_TEXT = Color.parseColor("#c8d2dc")
        private const val STOP_EVERY = 1024

        /** Whether [layer] is one of the [hidden] ones. */
        fun isHidden(layer: String?, hidden: Set<String>): Boolean {
            if (hidden.isEmpty()) return false
            val name = layer?.trim().orEmpty()
            return name.isNotEmpty() && (name in hidden || name.uppercase() in hidden)
        }

        /** How far an arc goes, counter-clockwise, in degrees; a start and an end at one place are the whole round. */
        fun sweepOf(arc: DxfArc): Double = sweepOf(arc.startAngle, arc.endAngle)

        fun sweepOf(start: Double, end: Double): Double {
            val sweep = end - start
            return if (sweep < 0) sweep + 360.0 else if (sweep == 0.0) 360.0 else sweep
        }
    }
}
