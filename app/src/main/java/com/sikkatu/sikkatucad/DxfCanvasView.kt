// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.animation.ValueAnimator
import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.util.AttributeSet
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import android.view.animation.LinearInterpolator
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.sqrt
import kotlin.math.cos
import kotlin.math.sin
import kotlin.math.tan

/** H3: pinch-zoom ceiling (was 20f; too low for drawings in millimetres on a tablet). */
private const val MAX_ZOOM = 100f

/** And its floor, times the size that fits the canvas. */
private const val MIN_ZOOM = 0.25f

/** Live drawing: a finger this near (dp) to a placed point takes it, a finger that goes this far (dp) is dragging. */
private const val GRAB_DP = 28f
/** С25/С26: how much of an object that steps back is still seen (of 255). */
private const val FAINT_ALPHA = 70
private const val SLOP_DP = 10f

class DxfCanvasView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null
) : View(context, attrs) {

    interface Listener {
        fun onMeasureUpdated(text: String?)
        fun onSelectionChanged(selection: Picked?)
        /** A tap that [onSelectionChanged] did not take: model coordinates and the touch tolerance in drawing units. */
        fun onCanvasTap(x: Double, y: Double, tolerance: Double) {}
        /** Live drawing: the shape changed (a finger placed or moved a point); the numbers and buttons follow it. */
        fun onDrawChanged() {}
    }

    private val backgroundPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.canvasBg)
    }
    private val gridPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.canvasGrid)
        strokeWidth = 1f
    }
    private val linePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.entityLine)
        strokeWidth = 2f
        style = Paint.Style.STROKE
    }
    private val accentPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.entityAccent)
        strokeWidth = 2f
        style = Paint.Style.STROKE
    }
    private val axisXPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#ff5757")
        strokeWidth = 5f
        style = Paint.Style.STROKE
    }
    private val axisYPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#62ff6a")
        strokeWidth = 5f
        style = Paint.Style.STROKE
    }
    private val axisZPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#4f86ff")
        strokeWidth = 5f
        style = Paint.Style.STROKE
    }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        textSize = 28f
    }
    private val overlayFillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.entityAccent)
        style = Paint.Style.FILL
        alpha = 50
    }
    private val selectionEndPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#ff5d5d")
        style = Paint.Style.FILL
    }
    private val snapMarkerPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#6ee7ff")
        strokeWidth = 3f
        style = Paint.Style.STROKE
    }
    private val dimensionPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#ffcf5a")
        strokeWidth = 2.6f
        style = Paint.Style.STROKE
        pathEffect = DashPathEffect(floatArrayOf(12f, 8f), 0f)
    }
    private val dimensionSolidPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#ffcf5a")
        strokeWidth = 3f
        style = Paint.Style.STROKE
    }
    private val dimensionTextBgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#dd101820")
        style = Paint.Style.FILL
    }

    /** The shape being drawn: dashed, bright; its placed points are white dots. */
    private val toolPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#ffd54a")
        strokeWidth = 3.5f
        style = Paint.Style.STROKE
        pathEffect = DashPathEffect(floatArrayOf(16f, 9f), 0f)
    }
    private val toolDotPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.WHITE
        style = Paint.Style.FILL
    }
    private val toolRingPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = Color.parseColor("#ffd54a")
        strokeWidth = 3f
        style = Paint.Style.STROKE
    }

    private val scaleDetector = ScaleGestureDetector(context, ScaleListener())
    private val gestureDetector = GestureDetector(context, GestureListener())

    private var document: DxfDocument? = null
    private var hiddenLayers = emptySet<String>()
    private var zoom = 1f
    /** H3: false = fit the robust viewport (`DxfDocument.viewBounds`), true = fit the
     *  full extents (`DxfDocument.bounds`, includes far-away outliers). */
    private var fitAll = false
    private var panX = 0f
    private var panY = 0f
    private var lastTouchX = 0f
    private var lastTouchY = 0f
    private var measureMode = MeasureMode.NONE
    private var autoDimensionEnabled = false
    private var measureStart: Point2? = null
    private var measureEnd: Point2? = null
    private var anglePoints = mutableListOf<Point2>()
    private var areaPoints = mutableListOf<Point2>()
    private var areaAutoClose = true
    /** What is outlined: the object that the core found under a touch (stage С7: the canvas does not pick). */
    private var selected: Picked? = null

    /** The core of the drawing: where a touch lands and the numbers of a measurement come from it. */
    var core: DrawingEditor? = null
    private var snapPreview: SnapPreview? = null
    private var touchDownX = 0f
    private var touchDownY = 0f
    var listener: Listener? = null

    /** The shape that a finger is drawing now (null: the canvas selects and measures as before). */
    private var drawTool: DrawTool? = null
    private var drawMultiTouch = false
    private var lastFocusX = 0f
    private var lastFocusY = 0f

    /**
     * The area of the drawing that the screen shows. Null: the drawing's own (`viewBounds` or `bounds`). After an edit it
     * stays what it was, so zooming in on a corner and adding objects there does not throw the view back to the whole.
     */
    private var frame: RectBounds? = null

    /** [keepView]: the same drawing after an edit: keep the zoom, the move and the area on the screen. */
    fun setDocument(document: DxfDocument, keepView: Boolean = false) {
        val kept = if (keepView) this.document?.let { frame ?: activeBounds(it) } else null
        this.document = document
        hiddenLayers = emptySet()
        selected = null
        clearMeasurement()
        if (kept != null) {
            frame = kept
        } else {
            fitAll = false
            waitingView = null
            resetViewport()
        }
        invalidate()
    }

    fun setHiddenLayers(hiddenLayers: Set<String>) {
        this.hiddenLayers = hiddenLayers
        invalidate()
    }


    fun clearSelection(notify: Boolean = true) {
        selected = null
        if (notify) {
            listener?.onSelectionChanged(null)
        }
        invalidate()
    }

    fun setSelection(selection: Picked?) {
        selected = selection
        invalidate()
    }

    /** Mark an element that is known by its box only (a program asked to show it): the box is outlined. */
    fun selectBox(handle: String, kind: String, layer: String?, minX: Double, minY: Double, maxX: Double, maxY: Double) {
        selected = Picked.ofBox(handle, kind, layer, minX, minY, maxX, maxY)
        invalidate()
    }

    fun setMeasureMode(mode: MeasureMode) {
        measureMode = mode
        clearMeasurement(notify = false)
        snapPreview = null
        if (mode == MeasureMode.NONE) {
            listener?.onMeasureUpdated(null)
        } else {
            listener?.onMeasureUpdated(measureHint(mode))
        }
        invalidate()
    }

    fun setAutoDimensionEnabled(enabled: Boolean) {
        autoDimensionEnabled = enabled
        invalidate()
    }

    fun isAutoDimensionEnabled(): Boolean = autoDimensionEnabled

    fun autoDimensionSummary(): String? {
        val doc = document ?: return null
        val bounds = activeBounds(doc)
        return context.getString(R.string.s0008, length(bounds.width), length(bounds.height))
    }


    fun setAreaAutoClose(enabled: Boolean) {
        areaAutoClose = enabled
        if (measureMode == MeasureMode.AREA) {
            listener?.onMeasureUpdated(formatAreaState())
        }
        invalidate()
    }

    fun completeAreaMeasurement() {
        if (measureMode == MeasureMode.AREA) {
            listener?.onMeasureUpdated(formatAreaState(forceClosed = true))
            invalidate()
        }
    }

    fun undoMeasurementStep() {
        when (measureMode) {
            MeasureMode.DISTANCE -> {
                if (measureEnd != null) {
                    measureEnd = null
                } else {
                    measureStart = null
                }
                listener?.onMeasureUpdated(
                    if (measureStart != null) {
                        context.getString(R.string.s0009, DrawingUnits.number(measureStart!!.x), DrawingUnits.number(measureStart!!.y))
                    } else {
                        measureHint(MeasureMode.DISTANCE)
                    }
                )
            }

            MeasureMode.ANGLE -> {
                if (anglePoints.isNotEmpty()) {
                    anglePoints.removeAt(anglePoints.lastIndex)
                }
                listener?.onMeasureUpdated(formatAngleState())
            }

            MeasureMode.AREA -> {
                if (areaPoints.isNotEmpty()) {
                    areaPoints.removeAt(areaPoints.lastIndex)
                }
                listener?.onMeasureUpdated(formatAreaState())
            }

            MeasureMode.NONE -> Unit
        }
        invalidate()
    }

    fun clearMeasurement(notify: Boolean = true) {
        measureStart = null
        measureEnd = null
        anglePoints.clear()
        areaPoints.clear()
        snapPreview = null
        if (notify) {
            listener?.onMeasureUpdated(if (measureMode == MeasureMode.NONE) null else measureHint(measureMode))
        }
        invalidate()
    }

    fun resetToBounds() {
        resetViewport()
        invalidate()
    }

    /** H3: switch between the robust viewport and the full extents; resets zoom/pan. */
    fun setFitAll(all: Boolean) {
        fitAll = all
        resetViewport()
        invalidate()
    }

    fun isFitAll(): Boolean = fitAll

    /**
     * Where the sheet stands: the area it is fitted to ([frame], or everything with [fitAll]) and, once it was moved or
     * zoomed, the [place] on the screen. With it a canvas of another size, or of a screen made anew, shows the same.
     */
    class SheetView(val frame: RectBounds?, val fitAll: Boolean, val place: Place?)

    /** The point of the drawing in the middle of the canvas, and how many pixels its unit takes. */
    class Place(val x: Double, val y: Double, val pxPerUnit: Double)

    /** A view given before the canvas has a size: it is shown as soon as it has one. */
    private var waitingView: SheetView? = null

    fun sheetView(): SheetView = waitingView ?: SheetView(frame, fitAll, placeOn(width, height))

    fun showView(view: SheetView) {
        if (width == 0 || height == 0) {
            waitingView = view
            return
        }
        waitingView = null
        resetViewport()
        frame = view.frame
        fitAll = view.fitAll
        view.place?.let { goTo(it) }
        invalidate()
    }

    /** The place on a canvas of [w] x [h]; null for a drawing that is just fitted to it: it is fitted to the next one too. */
    private fun placeOn(w: Int, h: Int): Place? {
        val doc = document ?: return null
        if (w == 0 || h == 0 || (zoom == 1f && panX == 0f && panY == 0f)) return null
        val bounds = activeBounds(doc)
        val scale = baseScale(bounds, w, h) * zoom
        return Place(
            bounds.minX + (w / 2.0 - SheetPan.offset(w, bounds.width * scale) - panX) / scale,
            bounds.minY + (h / 2.0 - SheetPan.offset(h, bounds.height * scale) + panY) / scale,
            scale,
        )
    }

    /** Zooms and moves the sheet so that [place] is in the middle of the canvas as it is now, as large as it was. */
    private fun goTo(place: Place) {
        val bounds = activeBounds(document ?: return)
        val base = baseScale(bounds)
        zoom = (place.pxPerUnit / base).toFloat().coerceIn(MIN_ZOOM, MAX_ZOOM)
        val scale = base * zoom
        panX = (width / 2.0 - SheetPan.offset(width, bounds.width * scale) - (place.x - bounds.minX) * scale).toFloat()
        panY = ((place.y - bounds.minY) * scale + SheetPan.offset(height, bounds.height * scale) - height / 2.0).toFloat()
        clampPan(bounds, base)
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (oldw == 0 || oldh == 0) {
            val view = waitingView
            if (view != null) showView(view) else resetViewport()
        } else {
            // the tablet was turned or the window got another size: the same place stays in the middle
            placeOn(oldw, oldh)?.let { goTo(it) }
            invalidate()
        }
    }

    override fun onDraw(canvas: Canvas) {
        val t0 = System.nanoTime()
        try {
            drawAll(canvas)
        } finally {
            frameTimes.since(t0)
        }
    }

    private fun drawAll(canvas: Canvas) {
        super.onDraw(canvas)
        canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), backgroundPaint)
        val doc = document
        if (doc == null) {
            drawFixedGrid(canvas)
            scaleCorner?.update(null)
            return
        }
        val viewBounds = activeBounds(doc)
        val baseScale = baseScale(viewBounds)
        val cell = ScaleBar.cell(baseScale * zoom, ScaleBar.mmPerUnit(doc.units))
        backdrop.draw(canvas, if (moveKind == MoveKind.BACKDROP) moveShiftNow() else null) { mapPoint(it, viewBounds, baseScale) }
        drawGrid(canvas, cell, viewBounds, baseScale)
        scaleCorner?.update(cell)
        drawSelectionHalo(canvas, viewBounds, baseScale)
        val marks = emphasis
        val faintOf = faintLayer
        val faint = { e: DxfEntity -> faintOf?.invoke(e.layer) == true || (marks != null && !marks.isolate && !marks.has(e)) }
        val screen = sheetScreen(viewBounds, baseScale)
        val written = notes?.on(screen).orEmpty()
        val instead = written.mapNotNull { it.instead }.toSet()
        val replaced = { e: DxfEntity -> e is DxfText && instead.isNotEmpty() && e.handle?.substringBefore('/') in instead }
        val shown = { e: DxfEntity -> !isLayerHidden(e.layer) && (marks == null || !marks.isolate || marks.has(e)) && !replaced(e) }
        // С25/С26: what steps back (the other storeys of a sketch, the rest when something is highlighted) is drawn
        // first, through one translucent layer
        if (faintOf != null || (marks != null && !marks.isolate)) {
            val saved = canvas.saveLayerAlpha(null, FAINT_ALPHA)
            // the names of the rooms under a storey stood between its own names
            val names = { e: DxfEntity -> e is DxfText && faintOf?.invoke(e.layer) == true }
            doc.entities.forEach { if (shown(it) && faint(it) && !names(it)) drawEntity(canvas, it, viewBounds, baseScale) }
            canvas.restoreToCount(saved)
        }
        // what is highlighted gets a halo under it
        if (marks != null && marks.handles.isNotEmpty()) {
            haloPass = true
            doc.entities.forEach { if (!isLayerHidden(it.layer) && marks.has(it)) drawEntity(canvas, it, viewBounds, baseScale) }
            haloPass = false
        }
        doc.entities.forEach { if (shown(it) && !faint(it)) drawEntity(canvas, it, viewBounds, baseScale) }
        drawSelectionOverlay(canvas, viewBounds, baseScale)
        drawMarks(canvas, written, screen)
        drawSnapOverlay(canvas, viewBounds, baseScale)
        drawDimensionOverlay(canvas, viewBounds, baseScale)
        drawMeasureOverlay(canvas, viewBounds, baseScale)
        drawToolOverlay(canvas, viewBounds, baseScale)
        drawMoveGhost(canvas, viewBounds, baseScale)
    }

    /** One entity of the drawing, in its own colour, weight and pattern (or the halo colour in [haloPass]). */
    private fun drawEntity(canvas: Canvas, entity: DxfEntity, viewBounds: RectBounds, baseScale: Double) {
        when (entity) {
            is DxfLine -> {
                val a = mapPoint(entity.start, viewBounds, baseScale)
                val b = mapPoint(entity.end, viewBounds, baseScale)
                    canvas.drawLine(a.first, a.second, b.first, b.second, paintFor(entity, entity.lineWeight, 0.0, baseScale * zoom))
            }

            is DxfPolyline -> {
                drawPolylineEntity(canvas, entity, viewBounds, baseScale)
            }

            is DxfCircle -> {
                val center = mapPoint(entity.center, viewBounds, baseScale)
                canvas.drawCircle(center.first, center.second, (entity.radius * baseScale * zoom).toFloat(), paintFor(entity, entity.lineWeight, 0.0, baseScale * zoom))
            }

            is DxfArc -> {
                val sweep = normalizeSweep(entity.startAngle, entity.endAngle)
                val center = mapPoint(entity.center, viewBounds, baseScale)
                val radius = (entity.radius * baseScale * zoom).toFloat()
                val rect = RectF(
                    center.first - radius,
                    center.second - radius,
                    center.first + radius,
                    center.second + radius
                )
                val screenStart = cadAngleToCanvasAngle(entity.startAngle)
                val screenSweep = cadSweepToCanvasSweep(sweep)
                canvas.drawArc(rect, screenStart.toFloat(), screenSweep.toFloat(), false, paintFor(entity, entity.lineWeight, 0.0, baseScale * zoom))
            }

            is DxfText -> {
                textPaint.color = EntityColors.display(entity.color) ?: textColorForLayer(entity.layer)
                drawDrawingText(canvas, entity, viewBounds, baseScale)
            }
            // Spec 5.3.5: DxfPoint — 6px cross; DxfFace — XY polygon,
            // layer color with alpha when filled, outline minus the
            // invisible edges otherwise.
            is DxfPoint -> {
                val (cx, cy) = mapPoint(Point2(entity.position.x, entity.position.y), viewBounds, baseScale)
                val paint = paintOf(entity)
                canvas.drawLine(cx - 3f, cy, cx + 3f, cy, paint)
                canvas.drawLine(cx, cy - 3f, cx, cy + 3f, paint)
            }
            is DxfFill -> {
                // One path for all loops: even-odd leaves holes and islands as the file says.
                val path = android.graphics.Path().apply { fillType = android.graphics.Path.FillType.EVEN_ODD }
                for (loop in entity.loops) {
                    val first = mapPoint(loop.first(), viewBounds, baseScale)
                    path.moveTo(first.first, first.second)
                    for (i in 1 until loop.size) {
                        val q = mapPoint(loop[i], viewBounds, baseScale)
                        path.lineTo(q.first, q.second)
                    }
                    path.close()
                }
                val fillPaint = android.graphics.Paint(paintOf(entity)).apply {
                    alpha = (alpha * 0.5f).toInt().coerceIn(0, 255)
                    style = android.graphics.Paint.Style.FILL
                }
                canvas.drawPath(path, fillPaint)
            }
            is DxfFace -> {
                val paint = paintOf(entity)
                if (entity.points.isEmpty()) return
                val mapped = entity.points.map { mapPoint(Point2(it.x, it.y), viewBounds, baseScale) }
                val path = android.graphics.Path().apply {
                    moveTo(mapped.first().first, mapped.first().second)
                    for (i in 1 until mapped.size) lineTo(mapped[i].first, mapped[i].second)
                    close()
                }
                if (entity.filled) {
                    val fillPaint = android.graphics.Paint(paint).apply {
                        alpha = (alpha * 0.5f).toInt().coerceIn(0, 255)
                        style = android.graphics.Paint.Style.FILL
                    }
                    canvas.drawPath(path, fillPaint)
                } else {
                    val edgeCount = entity.points.size.coerceAtMost(4)
                    for (edge in 0 until edgeCount) {
                        if ((entity.invisibleMask shr edge) and 1 == 1) continue
                        val a = mapped[edge]
                        val b = mapped[(edge + 1) % mapped.size]
                        canvas.drawLine(a.first, a.second, b.first, b.second, paint)
                    }
                }
            }
        }
    }

    /**
     * С26: the objects shown on purpose (a request `show` of an outside program, a finding of the sketch): their handles
     * or GUIDs. [isolate]: only they are drawn; otherwise the rest steps back.
     */
    data class Emphasis(val handles: Set<String>, val isolate: Boolean) {
        fun has(e: DxfEntity): Boolean {
            val h = e.handle
            val g = e.guid
            return (h != null && (h in handles || h.substringBefore('/') in handles)) || (g != null && g in handles)
        }
    }

    /** What is highlighted or isolated now; null: everything as it is. */
    var emphasis: Emphasis? = null
        set(value) {
            field = value
            invalidate()
        }

    /** С25: layers whose objects step back (the other storeys of a house sketch); null: none. */
    var faintLayer: ((String?) -> Boolean)? = null
        set(value) {
            field = value
            invalidate()
        }

    /** С25: words and numbers written over the drawing (the areas of a sketch, an answer); they are not part of the file. */
    var notes: SheetMarks? = null
        set(value) {
            field = value
            invalidate()
        }

    /** The picture to draw over, or none. */
    val backdrop = Backdrop { invalidate() }

    /** The other shows in place of the one that was: what is on the screen stays where it is. */
    fun setBackdrop(picture: Backdrop.Picture?) {
        val doc = document
        // a view that was never moved is fitted to the sheet with its picture; one that was moved stays as it is
        if (doc != null && frame == null && (zoom != 1f || panX != 0f || panY != 0f)) frame = activeBounds(doc)
        backdrop.picture = picture
    }

    /** Fits [area] of the drawing to the screen. */
    fun showArea(area: RectBounds) {
        resetViewport()
        frame = area
        invalidate()
    }

    /** What the objects of the drawing take; null for an empty one. */
    fun drawnArea(): RectBounds? = document?.takeIf { it.entities.isNotEmpty() }?.entityBounds

    /** What the screen shows of the drawing now, in its units. */
    fun visibleArea(): RectBounds {
        val a = screenToModel(0f, height.toFloat())
        val b = screenToModel(width.toFloat(), 0f)
        return RectBounds(a.x, a.y, b.x, b.y)
    }

    /** The pass that draws the halo of highlighted objects: every line in the halo paint. */
    private var haloPass = false

    private val haloPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 10f
        strokeCap = Paint.Cap.ROUND
        color = Color.argb(150, 0xff, 0xc1, 0x07)
    }

    private val markPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER }

    private fun colorOf(tone: SheetMark.Tone): Int = when (tone) {
        SheetMark.Tone.AREA -> Color.parseColor("#ffd54f")
        SheetMark.Tone.SIDE -> Color.parseColor("#cfe8ff")
        SheetMark.Tone.ANSWER -> Color.parseColor("#8ef0b0")
        SheetMark.Tone.PLACE -> Color.parseColor("#ffab91")
    }

    private fun sheetScreen(bounds: RectBounds, baseScale: Double) = SheetScreen(
        width, height, baseScale * zoom, resources.displayMetrics.density,
        at = { mapPoint(it, bounds, baseScale) },
        measure = { text, size -> markPaint.textSize = size; markPaint.measureText(text) },
    )

    private fun drawMarks(canvas: Canvas, all: List<SheetMark>, screen: SheetScreen) {
        for (m in all) {
            val box = MarkBox.of(m.copy(angle = 0f), screen)
            val turned = maxOf(box.right - box.left, box.bottom - box.top)
            if (m.x < -turned || m.y < -turned || m.x > width + turned || m.y > height + turned) continue
            markPaint.textSize = m.size
            markPaint.color = colorOf(m.tone)
            canvas.save()
            if (m.angle != 0f) canvas.rotate(m.angle, m.x, m.y)
            val corner = 4f * screen.dp
            canvas.drawRoundRect(RectF(box.left, box.top, box.right, box.bottom), corner, corner, dimensionTextBgPaint)
            val row = m.size * MarkBox.ROW
            m.rows.forEachIndexed { i, text ->
                val middle = box.top + (i + 0.5f) * row
                canvas.drawText(text, m.x, middle - (markPaint.ascent() + markPaint.descent()) / 2, markPaint)
            }
            canvas.restore()
        }
    }

    /** Capitals of the screen's font over its em, measured once (С22: a row's capitals are as high as the file says). */
    private val capRatio: Double by lazy {
        val probe = Paint(textPaint).apply { textSize = 200f; textScaleX = 1f }
        val r = android.graphics.Rect()
        probe.getTextBounds("H", 0, 1, r)
        (r.height() / 200.0).takeIf { it > 0.3 && it < 1.0 } ?: DrawingText.DEFAULT_CAP_RATIO
    }

    /**
     * One row of a drawing's text (С22). The core gives the left end of its baseline with the alignment of the file
     * applied, the height of a capital and, when the place depended on it, its width: the capitals are drawn as high as
     * the file says at any zoom and the row is stretched to the core's width, so it sits where the file puts it.
     * Capitals under 3 px are a thin frame; under a pixel, nothing.
     */
    private fun drawDrawingText(canvas: Canvas, entity: DxfText, bounds: RectBounds, baseScale: Double) {
        if (entity.text.isEmpty()) return
        val k = baseScale * zoom
        val capPx = entity.height * k
        val look = DrawingText.look(capPx)
        if (look == DrawingText.Look.NONE) return
        val p = mapPoint(entity.position, bounds, baseScale)
        canvas.save()
        if (abs(entity.rotationDegrees) >= 0.01) canvas.rotate((-entity.rotationDegrees).toFloat(), p.first, p.second)
        if (look == DrawingText.Look.FRAME) {
            val w = (DrawingText.frameWidth(entity.text, entity.height, entity.width) * k).toFloat()
            val framePaint = Paint(textPaint).apply { style = Paint.Style.STROKE; strokeWidth = 1f; alpha = 140 }
            canvas.drawRect(p.first, p.second - capPx.toFloat(), p.first + w, p.second, framePaint)
        } else {
            textPaint.textSize = DrawingText.textSize(capPx, capRatio)
            textPaint.textScaleX = 1f
            val own = textPaint.measureText(entity.text).toDouble()
            textPaint.textScaleX = DrawingText.scaleX(entity.width?.times(k), own)
            canvas.drawText(entity.text, p.first, p.second, textPaint)
            textPaint.textScaleX = 1f
        }
        canvas.restore()
    }

    /** С28: how long each touch, each snap (the core included) and each frame of the canvas took. */
    val touchTimes = Timings()
    val snapTimes = Timings()
    val frameTimes = Timings()

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val t0 = System.nanoTime()
        try {
            return handleTouch(event)
        } finally {
            touchTimes.since(t0)
        }
    }

    /**
     * С28: the sheet goes round in a small circle for [ms] milliseconds, one frame after another: the times of the
     * frames (drawing the whole sheet) are the frame numbers of the drawing. [done] gets them on the UI thread.
     */
    fun runBenchmark(ms: Long, done: (Timings) -> Unit) {
        val times = Timings()
        val start = System.nanoTime()
        val (x0, y0) = panX to panY
        var last = 0L
        val step = object : Runnable {
            override fun run() {
                val now = System.nanoTime()
                if (last != 0L) times.add((now - last) / 1e6)
                last = now
                val t = (now - start) / 1e9
                if (t * 1000 >= ms) {
                    panX = x0
                    panY = y0
                    invalidate()
                    done(times)
                    return
                }
                panX = x0 + (40.0 * kotlin.math.cos(t * 3.0)).toFloat()
                panY = y0 + (40.0 * kotlin.math.sin(t * 3.0)).toFloat()
                invalidate()
                postOnAnimation(this)
            }
        }
        postOnAnimation(step)
    }

    private fun handleTouch(event: MotionEvent): Boolean {
        drawTool?.let { return handleDrawTouch(it, event) }
        moveListener?.let { return handleMoveTouch(it, event) }
        if (measureMode != MeasureMode.NONE) return handleMeasureTouch(event)
        scaleDetector.onTouchEvent(event)
        gestureDetector.onTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                lastTouchX = event.x
                lastTouchY = event.y
                touchDownX = event.x
                touchDownY = event.y
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                lastTouchX = event.getX(event.actionIndex)
                lastTouchY = event.getY(event.actionIndex)
                return true
            }

            MotionEvent.ACTION_MOVE -> {
                if (scaleDetector.isInProgress || event.pointerCount > 1) {
                    // Scaling is handled exclusively by ScaleGestureDetector; the current position is synchronized to prevent the next single-finger movement after scaling ends from using old coordinates and causing jitter.
                    lastTouchX = event.x
                    lastTouchY = event.y
                    return true
                }
                if (event.pointerCount == 1) {
                    panX += event.x - lastTouchX
                    panY += event.y - lastTouchY
                    val bounds = activeBounds(document ?: return true)
                    clampPan(bounds, baseScale(bounds))
                    invalidate()
                }
                lastTouchX = event.x
                lastTouchY = event.y
            }

            MotionEvent.ACTION_POINTER_UP -> {
                // Record the position of the remaining fingers to avoid sudden changes in displacement when zooming from two fingers back to one finger.
                val remainingIndex = if (event.actionIndex == 0) 1 else 0
                if (remainingIndex < event.pointerCount) {
                    lastTouchX = event.getX(remainingIndex)
                    lastTouchY = event.getY(remainingIndex)
                    touchDownX = lastTouchX
                    touchDownY = lastTouchY
                }
                return true
            }

            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                lastTouchX = event.x
                lastTouchY = event.y
            }
        }
        return true
    }

    // ---- measuring: a finger aims, the numbers follow it, lifting puts the point down

    private var measureAiming = false
    private var measureMulti = false

    /** The numbers that the small window at the finger shows (null: nothing to show yet) and where the finger is. */
    private var liveText: String? = null
    private var liveX = 0f
    private var liveY = 0f

    /** A finger down or moving aims (snaps to the drawing, shows the numbers of the measurement that this point would give); lifting puts the point down; two fingers move and zoom the sheet. */
    private fun handleMeasureTouch(event: MotionEvent): Boolean {
        scaleDetector.onTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                measureMulti = false
                measureAiming = true
                aimMeasurement(event.x, event.y)
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                // a second finger: a zoom or a move of the sheet, not an aim
                measureMulti = true
                measureAiming = false
                snapPreview = null
                liveText = null
                val f = focusOf(event)
                lastFocusX = f.first
                lastFocusY = f.second
            }

            MotionEvent.ACTION_MOVE -> {
                if (measureMulti || event.pointerCount > 1 || scaleDetector.isInProgress) {
                    val f = focusOf(event)
                    val doc = document
                    if (doc != null && !scaleDetector.isInProgress) {
                        panX += f.first - lastFocusX
                        panY += f.second - lastFocusY
                        val bounds = activeBounds(doc)
                        clampPan(bounds, baseScale(bounds))
                    }
                    lastFocusX = f.first
                    lastFocusY = f.second
                } else if (measureAiming) {
                    aimMeasurement(event.x, event.y)
                }
            }

            MotionEvent.ACTION_POINTER_UP -> {
                measureMulti = true
                val f = focusOf(event, skip = event.actionIndex)
                lastFocusX = f.first
                lastFocusY = f.second
            }

            MotionEvent.ACTION_UP -> {
                if (measureAiming && !measureMulti) {
                    val snap = snapMeasurementPoint(screenToModel(event.x, event.y))
                    commitMeasurementPoint(snap.point)
                }
                measureAiming = false
                measureMulti = false
                snapPreview = null
                liveText = null
            }

            MotionEvent.ACTION_CANCEL -> {
                measureAiming = false
                measureMulti = false
                snapPreview = null
                liveText = null
            }
        }
        invalidate()
        return true
    }

    /** A cursor over the sheet aims like a finger; the click puts the point down. */
    override fun onGenericMotionEvent(event: MotionEvent): Boolean {
        if (measureMode != MeasureMode.NONE && drawTool == null && moveListener == null) {
            when (event.actionMasked) {
                MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE -> {
                    aimMeasurement(event.x, event.y)
                    invalidate()
                    return true
                }

                MotionEvent.ACTION_HOVER_EXIT -> {
                    snapPreview = null
                    liveText = null
                    invalidate()
                    return true
                }
            }
        }
        return super.onGenericMotionEvent(event)
    }

    private fun aimMeasurement(x: Float, y: Float) {
        val snap = snapMeasurementPoint(screenToModel(x, y))
        snapPreview = snap
        liveX = x
        liveY = y
        liveText = liveMeasureText(snap.point)
    }

    /** The numbers of the measurement as it would be if [p] were put down now: shift, angle or area, from the core. */
    private fun liveMeasureText(p: Point2): String? {
        val n = { v: Double -> DrawingUnits.number(v) }
        return when (measureMode) {
            MeasureMode.NONE -> null
            MeasureMode.DISTANCE -> {
                val from = if (measureStart != null && measureEnd == null) measureStart else null
                if (from == null) return context.getString(R.string.meas_xy, n(p.x), n(p.y))
                val r = measured("distance", listOf(from, p)) ?: return null
                context.getString(R.string.meas_shift, length(r.optDouble("distance")), n(r.optDouble("dx")), n(r.optDouble("dy")))
            }

            MeasureMode.ANGLE -> when (anglePoints.size) {
                0, 3 -> context.getString(R.string.meas_xy, n(p.x), n(p.y))
                1 -> {
                    val r = measured("distance", listOf(anglePoints[0], p)) ?: return null
                    context.getString(R.string.meas_shift, length(r.optDouble("distance")), n(r.optDouble("dx")), n(r.optDouble("dy")))
                }
                else -> {
                    val r = measured("angle", listOf(anglePoints[0], anglePoints[1], p)) ?: return null
                    context.getString(R.string.meas_angle, n(r.optDouble("degrees")))
                }
            }

            MeasureMode.AREA -> when (areaPoints.size) {
                0 -> context.getString(R.string.meas_xy, n(p.x), n(p.y))
                1 -> {
                    val r = measured("distance", listOf(areaPoints[0], p)) ?: return null
                    context.getString(R.string.meas_shift, length(r.optDouble("distance")), n(r.optDouble("dx")), n(r.optDouble("dy")))
                }
                else -> {
                    val r = measured("area", areaPoints + p) ?: return null
                    context.getString(R.string.meas_area, area(r.optDouble("area")), length(r.optDouble("perimeter")))
                }
            }
        }
    }

    // ---- live drawing: a finger places the points of a shape, the shape follows the finger

    /** Start drawing [tool]: from now on a finger draws; two fingers still zoom and move the sheet. */
    fun startDraw(tool: DrawTool) {
        drawTool = tool
        drawMultiTouch = false
        selected = null
        setMeasureMode(MeasureMode.NONE)
        invalidate()
    }

    fun stopDraw() {
        drawTool = null
        drawMultiTouch = false
        snapPreview = null
        invalidate()
    }

    val isDrawing: Boolean get() = drawTool != null

    /** The shape was changed from outside (a number was typed): draw it again. */
    fun redrawTool() = invalidate()

    /** Where a shape that is typed in starts: the middle of the visible sheet, in drawing units. */
    fun viewCenter(): Point2 = screenToModel(width / 2f, height / 2f)

    /** About a fifth of the visible width in drawing units, rounded to 1, 2 or 5 times a power of ten. */
    fun niceSpan(): Double {
        val raw = pxToModel(width / 5f)
        if (!raw.isFinite() || raw <= 0.0) return 100.0
        val pow = Math.pow(10.0, Math.floor(Math.log10(raw)))
        val m = raw / pow
        return pow * when {
            m < 1.5 -> 1.0
            m < 3.5 -> 2.0
            m < 7.5 -> 5.0
            else -> 10.0
        }
    }

    /** How many drawing units [px] screen pixels are at the current zoom. */
    fun pxToModelUnits(px: Float): Double = pxToModel(px)

    private fun pxToModel(px: Float): Double {
        val doc = document ?: return px.toDouble()
        return px / (baseScale(activeBounds(doc)) * zoom)
    }

    private fun snapDrawPoint(x: Float, y: Float): SnapPreview = snapMeasurementPoint(screenToModel(x, y))

    private fun focusOf(event: MotionEvent, skip: Int = -1): Pair<Float, Float> {
        var sx = 0f
        var sy = 0f
        var n = 0
        for (i in 0 until event.pointerCount) {
            if (i == skip) continue
            sx += event.getX(i)
            sy += event.getY(i)
            n++
        }
        return if (n == 0) Pair(event.x, event.y) else Pair(sx / n, sy / n)
    }

    /** The point under the finger: snapped to the drawing, except for a free stroke (the smart pen) that must not jump. */
    private fun drawPoint(tool: DrawTool, x: Float, y: Float): Point2 {
        if (tool.freehand || !tool.snaps) {
            snapPreview = null
            return screenToModel(x, y)
        }
        val snap = snapDrawPoint(x, y)
        snapPreview = snap
        return snap.point
    }

    private fun handleDrawTouch(tool: DrawTool, event: MotionEvent): Boolean {
        scaleDetector.onTouchEvent(event)
        val density = resources.displayMetrics.density
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                drawMultiTouch = false
                tool.down(drawPoint(tool, event.x, event.y), pxToModel(GRAB_DP * density))
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                // a second finger: this is a zoom or a move of the sheet, not a point
                drawMultiTouch = true
                tool.cancelTouch()
                snapPreview = null
                val f = focusOf(event)
                lastFocusX = f.first
                lastFocusY = f.second
            }

            MotionEvent.ACTION_MOVE -> {
                if (drawMultiTouch || event.pointerCount > 1 || scaleDetector.isInProgress) {
                    // a pinch keeps its focus under the fingers by itself; fingers that only slide move the sheet
                    val f = focusOf(event)
                    val doc = document
                    if (doc != null && !scaleDetector.isInProgress) {
                        panX += f.first - lastFocusX
                        panY += f.second - lastFocusY
                        val bounds = activeBounds(doc)
                        clampPan(bounds, baseScale(bounds))
                    }
                    lastFocusX = f.first
                    lastFocusY = f.second
                } else {
                    tool.move(drawPoint(tool, event.x, event.y), pxToModel(SLOP_DP * density))
                }
            }

            MotionEvent.ACTION_POINTER_UP -> {
                drawMultiTouch = true
                val f = focusOf(event, skip = event.actionIndex)
                lastFocusX = f.first
                lastFocusY = f.second
            }

            MotionEvent.ACTION_UP -> {
                if (!drawMultiTouch) {
                    tool.up(drawPoint(tool, event.x, event.y))
                }
                drawMultiTouch = false
                snapPreview = null
            }

            MotionEvent.ACTION_CANCEL -> {
                tool.cancelTouch()
                drawMultiTouch = false
                snapPreview = null
            }
        }
        listener?.onDrawChanged()
        invalidate()
        return true
    }

    private fun drawToolOverlay(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        val tool = drawTool ?: return
        for (prim in tool.preview()) {
            when (prim) {
                is DrawTool.Prim.Poly -> {
                    val path = Path()
                    prim.points.forEachIndexed { i, p ->
                        val m = mapPoint(p, bounds, baseScale)
                        if (i == 0) path.moveTo(m.first, m.second) else path.lineTo(m.first, m.second)
                    }
                    if (prim.closed) path.close()
                    canvas.drawPath(path, toolPaint)
                }

                is DrawTool.Prim.Circle -> {
                    val c = mapPoint(prim.center, bounds, baseScale)
                    canvas.drawCircle(c.first, c.second, (prim.radius * baseScale * zoom).toFloat(), toolPaint)
                }

                is DrawTool.Prim.Arc -> {
                    val c = mapPoint(prim.center, bounds, baseScale)
                    val r = (prim.radius * baseScale * zoom).toFloat()
                    val rect = RectF(c.first - r, c.second - r, c.first + r, c.second + r)
                    canvas.drawArc(
                        rect,
                        cadAngleToCanvasAngle(prim.a0).toFloat(),
                        cadSweepToCanvasSweep(prim.a1 - prim.a0).toFloat(),
                        false,
                        toolPaint
                    )
                }

                is DrawTool.Prim.Mark -> {
                    val m = mapPoint(prim.at, bounds, baseScale)
                    canvas.drawLine(m.first - 12f, m.second, m.first + 12f, m.second, toolRingPaint)
                    canvas.drawLine(m.first, m.second - 12f, m.first, m.second + 12f, toolRingPaint)
                }

                is DrawTool.Prim.Text -> {
                    val m = mapPoint(prim.at, bounds, baseScale)
                    // the text being placed: as high as it will be, but readable while it is tiny
                    textPaint.textSize = max(14f, DrawingText.textSize(prim.height * baseScale * zoom, capRatio))
                    textPaint.color = toolRingPaint.color
                    canvas.save()
                    canvas.rotate((-prim.rotation).toFloat(), m.first, m.second)
                    canvas.drawText(prim.text, m.first, m.second, textPaint)
                    canvas.restore()
                }
            }
        }
        tool.points.forEach { p ->
            val m = mapPoint(p, bounds, baseScale)
            canvas.drawCircle(m.first, m.second, 8f, toolDotPaint)
            canvas.drawCircle(m.first, m.second, 8f, toolRingPaint)
        }
        // a line over a picture that has no scale yet is not so many units long
        val label = if (tool.snaps) tool.liveLabel() else null
        val at = tool.labelAt()
        if (label != null && at != null) {
            val m = mapPoint(at, bounds, baseScale)
            textPaint.textSize = 26f
            textPaint.color = Color.WHITE
            val w = textPaint.measureText(label)
            val x = (m.first - w / 2f).coerceIn(14f, max(14f, width - w - 14f))
            val y = (m.second - 70f).coerceAtLeast(44f)
            canvas.drawRoundRect(RectF(x - 10f, y - 30f, x + w + 10f, y + 12f), 12f, 12f, dimensionTextBgPaint)
            canvas.drawText(label, x, y, textPaint)
        }
    }

    private fun commitMeasurementPoint(point: Point2) {
        when (measureMode) {
            MeasureMode.DISTANCE -> {
                if (measureStart == null || measureEnd != null) {
                    measureStart = point
                    measureEnd = null
                    listener?.onMeasureUpdated(context.getString(R.string.s0010, DrawingUnits.number(point.x), DrawingUnits.number(point.y)))
                } else {
                    measureEnd = point
                    listener?.onMeasureUpdated(formatDistance())
                }
            }

            MeasureMode.ANGLE -> {
                if (anglePoints.size == 3) {
                    anglePoints.clear()
                }
                anglePoints.add(point)
                listener?.onMeasureUpdated(formatAngleState())
            }

            MeasureMode.AREA -> {
                areaPoints.add(point)
                listener?.onMeasureUpdated(formatAreaState())
            }

            MeasureMode.NONE -> Unit
        }
        invalidate()
    }

    private fun resetViewport() {
        frame = null
        zoom = 1f
        panX = 0f
        panY = 0f
    }

    /** The grid of an empty sheet: a plain 64 px net. */
    private fun drawFixedGrid(canvas: Canvas) {
        val step = 64
        var x = 0
        while (x <= width) {
            canvas.drawLine(x.toFloat(), 0f, x.toFloat(), height.toFloat(), gridPaint)
            x += step
        }
        var y = 0
        while (y <= height) {
            canvas.drawLine(0f, y.toFloat(), width.toFloat(), y.toFloat(), gridPaint)
            y += step
        }
    }

    /**
     * The grid of a drawing: lines at whole multiples of the cell (see [ScaleBar.cell]) from the origin of the drawing,
     * so the grid stays under the drawing when it is moved and has a size that can be read off the scale corner.
     */
    private fun drawGrid(canvas: Canvas, cell: ScaleBar.Cell?, bounds: RectBounds, baseScale: Double) {
        if (cell == null || cell.stepPx < 4.0) {
            drawFixedGrid(canvas)
            return
        }
        val s = baseScale * zoom
        val scaledWidth = bounds.width * s
        val scaledHeight = bounds.height * s
        val offsetX = ((width - scaledWidth) / 2.0).coerceAtLeast(32.0)
        val offsetY = ((height - scaledHeight) / 2.0).coerceAtLeast(32.0)
        // the screen position of the drawing origin (see mapPoint)
        val originX = offsetX + panX - bounds.minX * s
        val originY = height - offsetY + panY + bounds.minY * s
        val stepPx = cell.stepPx
        var k = Math.ceil(-originX / stepPx)
        while (originX + k * stepPx <= width) {
            val x = (originX + k * stepPx).toFloat()
            canvas.drawLine(x, 0f, x, height.toFloat(), gridPaint)
            k += 1.0
        }
        k = Math.ceil((originY - height) / stepPx)
        while (originY - k * stepPx >= 0.0) {
            val y = (originY - k * stepPx).toFloat()
            canvas.drawLine(0f, y, width.toFloat(), y, gridPaint)
            k += 1.0
        }
    }

    private fun baseScale(bounds: RectBounds, w: Int = width, h: Int = height): Double {
        if (w == 0 || h == 0) return 1.0
        val sx = (w - 64.0) / bounds.width
        val sy = (h - 64.0) / bounds.height
        return minOf(sx, sy).coerceAtLeast(0.0005)
    }

    private fun activeBounds(document: DxfDocument): RectBounds {
        // H2: robust fit (== bounds for ordinary drawings); H3: user can ask for all.
        return frame ?: (if (fitAll) document.bounds else document.viewBounds).with(backdrop.area)
    }

    private fun isLayerHidden(layer: String?): Boolean {
        val value = layer?.trim().orEmpty()
        if (value.isEmpty()) return false
        return hiddenLayers.contains(value) || hiddenLayers.contains(value.uppercase())
    }

    private fun mapPoint(point: Point2, bounds: RectBounds, baseScale: Double): Pair<Float, Float> {
        val scaledWidth = bounds.width * baseScale * zoom
        val scaledHeight = bounds.height * baseScale * zoom
        val contentOffsetX = ((width - scaledWidth) / 2.0).coerceAtLeast(32.0)
        val contentOffsetY = ((height - scaledHeight) / 2.0).coerceAtLeast(32.0)
        val x = ((point.x - bounds.minX) * baseScale * zoom + contentOffsetX + panX).toFloat()
        val y = (height - ((point.y - bounds.minY) * baseScale * zoom + contentOffsetY) + panY).toFloat()
        return x to y
    }

    /** The sheet stays within reach (see [SheetPan]), whichever way it was moved or zoomed. */
    private fun clampPan(bounds: RectBounds, baseScale: Double) {
        val x = SheetPan.limitsX(width, bounds.width * baseScale * zoom)
        val y = SheetPan.limitsY(height, bounds.height * baseScale * zoom)
        panX = panX.coerceIn(x.start.toFloat(), x.endInclusive.toFloat())
        panY = panY.coerceIn(y.start.toFloat(), y.endInclusive.toFloat())
    }

    private fun drawFlat2DEntity(canvas: Canvas, entity: DxfEntity, bounds: RectBounds, baseScale: Double) {
        when (entity) {
            is DxfLine -> {
                val a = mapPoint(entity.start, bounds, baseScale)
                val b = mapPoint(entity.end, bounds, baseScale)
                canvas.drawLine(a.first, a.second, b.first, b.second, paintFor(entity, entity.lineWeight, 0.0, baseScale * zoom))
            }
            is DxfPolyline -> {
                drawPolylineEntity(canvas, entity, bounds, baseScale)
            }
            is DxfCircle -> {
                val center = mapPoint(entity.center, bounds, baseScale)
                canvas.drawCircle(center.first, center.second, (entity.radius * baseScale * zoom).toFloat(), paintFor(entity, entity.lineWeight, 0.0, baseScale * zoom))
            }
            is DxfArc -> {
                val center = mapPoint(entity.center, bounds, baseScale)
                val radius = (entity.radius * baseScale * zoom).toFloat()
                val rect = RectF(
                    center.first - radius,
                    center.second - radius,
                    center.first + radius,
                    center.second + radius
                )
                val screenStart = cadAngleToCanvasAngle(entity.startAngle)
                val screenSweep = cadSweepToCanvasSweep(normalizeSweep(entity.startAngle, entity.endAngle))
                canvas.drawArc(rect, screenStart.toFloat(), screenSweep.toFloat(), false, paintFor(entity, entity.lineWeight, 0.0, baseScale * zoom))
            }
            is DxfText -> {
                textPaint.color = EntityColors.display(entity.color) ?: textColorForLayer(entity.layer)
                drawDrawingText(canvas, entity, bounds, baseScale)
            }
            // Spec 5.3.5: DxfPoint/DxfFace render only in onDraw; this is the
            // legacy preview path.
            else -> Unit
        }
    }
    private fun normalizeSweep(start: Double, end: Double): Double {
        var sweep = end - start
        if (sweep < 0) {
            sweep += 360.0
        }
        if (sweep == 0.0) {
            sweep = 360.0
        }
        return sweep
    }

    private fun cadAngleToCanvasAngle(angle: Double): Double {
        val converted = -angle
        return ((converted % 360.0) + 360.0) % 360.0
    }

    private fun cadSweepToCanvasSweep(sweep: Double): Double {
        return -sweep
    }

    /** Draw the lines with the weights of the file (the View panel switches it); off = every line is the plain stroke. */
    var lineWeightsOn: Boolean = true
        set(value) {
            if (field != value) {
                field = value
                invalidate()
            }
        }

    /** The scale corner of this canvas: it is told the cell of the grid at every draw. Null when there is none. */
    var scaleCorner: ScaleCornerView? = null

    // ---- carrying the picked object with a finger

    /** What the canvas tells while the move mode is on. */
    interface MoveListener {
        /** The picked object was carried by ([dx], [dy]) drawing units, by a drag or by two taps (from, to). */
        fun onMoveBy(dx: Double, dy: Double)

        /** The finger is down and carries the object by ([dx], [dy]) drawing units so far (from where it was grabbed). */
        fun onMoveProgress(dx: Double, dy: Double) {}

        /** The move mode was turned off, whoever did it. */
        fun onMoveStopped() {}
    }

    private var moveListener: MoveListener? = null
    /** Where the drag began (a drag carries from there). */
    private var moveFrom: Point2? = null
    /** Where the finger is while it drags; both points are snapped to the drawing like the measuring points are. */
    private var moveTo: Point2? = null
    /** The first of two taps (from), waiting for the second (to). */
    private var moveTapBase: Point2? = null
    private var moveDownPoint: Point2? = null
    private var moveDownX = 0f
    private var moveDownY = 0f
    private var moveDragging = false
    private var moveMulti = false
    /** The shift the object has so far (drawing units): its ghost stays there until the move is applied or cancelled. */
    private var moveShiftX = 0.0
    private var moveShiftY = 0.0

    /** What a move carries: the picked object (and the parts that go with it), or the picture under the drawing. */
    private enum class MoveKind { OBJECT, BACKDROP }

    private var moveKind = MoveKind.OBJECT

    /** The objects that go with the picked one (a room takes its name, its doors and its windows along). */
    private var moveParts: Set<String> = emptySet()

    /** A finger carries by whole steps of this many drawing units; 0: as it goes. */
    private var moveGrid = 0.0

    val isMoving: Boolean get() = moveListener != null

    private fun stepped(d: Double): Double = if (moveGrid > 0.0) Math.round(d / moveGrid) * moveGrid else d

    /** The shift so far and the finger's, while one carries. */
    private fun moveShiftNow(): Point2 {
        val from = moveFrom ?: return Point2(moveShiftX, moveShiftY)
        val to = moveTo ?: return Point2(moveShiftX, moveShiftY)
        return Point2(moveShiftX + stepped(to.x - from.x), moveShiftY + stepped(to.y - from.y))
    }

    /**
     * Where a touch of a move is. The picture is carried by what the eye sees on it, so the point it is taken by is the
     * one under the finger; the second of two taps may be a corner of the drawing that it has to come to.
     */
    private fun movePoint(x: Float, y: Float): SnapPreview {
        val raw = screenToModel(x, y)
        val free = moveKind == MoveKind.BACKDROP && (moveTapBase == null || moveDragging)
        return if (free) SnapPreview(raw, context.getString(R.string.s0017)) else snapMeasurementPoint(raw)
    }

    /** Where the ghost of the picked object stands, as a shift from the object (drawing units). */
    fun setMoveShift(dx: Double, dy: Double) {
        moveShiftX = dx
        moveShiftY = dy
        invalidate()
    }

    /**
     * Turns the move mode on: one finger carries the picked object, or two taps say from where to where. The ghost shows
     * the objects [parts] too; [grid] is the step a finger carries by.
     */
    fun startMove(listener: MoveListener, parts: Set<String> = emptySet(), grid: Double = 0.0) {
        moveKind = MoveKind.OBJECT
        moveParts = parts
        moveGrid = grid
        beginMove(listener)
    }

    /** The same for the picture under the drawing. */
    fun startBackdropMove(listener: MoveListener) {
        moveKind = MoveKind.BACKDROP
        moveParts = emptySet()
        moveGrid = 0.0
        beginMove(listener)
    }

    private fun beginMove(listener: MoveListener) {
        moveListener = listener
        moveTapBase = null
        moveShiftX = 0.0
        moveShiftY = 0.0
        clearMove()
        invalidate()
    }

    fun stopMove() {
        val stopped = moveListener
        moveListener = null
        moveKind = MoveKind.OBJECT
        moveParts = emptySet()
        moveTapBase = null
        moveShiftX = 0.0
        moveShiftY = 0.0
        clearMove()
        invalidate()
        stopped?.onMoveStopped()
    }

    private fun clearMove() {
        moveFrom = null
        moveTo = null
        moveDownPoint = null
        moveDragging = false
        moveMulti = false
        snapPreview = null
    }

    private fun finishMove(listener: MoveListener, from: Point2, to: Point2) {
        val dx = stepped(to.x - from.x)
        val dy = stepped(to.y - from.y)
        moveTapBase = null
        clearMove()
        if (Math.hypot(dx, dy) > 1e-9) listener.onMoveBy(dx, dy)
    }

    private fun handleMoveTouch(listener: MoveListener, event: MotionEvent): Boolean {
        scaleDetector.onTouchEvent(event)
        val density = resources.displayMetrics.density
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                moveMulti = false
                moveDragging = false
                moveTo = null
                moveDownX = event.x
                moveDownY = event.y
                val snap = movePoint(event.x, event.y)
                snapPreview = snap
                moveDownPoint = snap.point
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                // a second finger: a zoom or a move of the sheet, not a carry
                moveMulti = true
                moveDragging = false
                moveTo = null
                snapPreview = null
                val f = focusOf(event)
                lastFocusX = f.first
                lastFocusY = f.second
            }

            MotionEvent.ACTION_MOVE -> {
                if (moveMulti || event.pointerCount > 1 || scaleDetector.isInProgress) {
                    val f = focusOf(event)
                    val doc = document
                    if (doc != null && !scaleDetector.isInProgress) {
                        panX += f.first - lastFocusX
                        panY += f.second - lastFocusY
                        val bounds = activeBounds(doc)
                        clampPan(bounds, baseScale(bounds))
                    }
                    lastFocusX = f.first
                    lastFocusY = f.second
                } else {
                    val travelled = Math.hypot((event.x - moveDownX).toDouble(), (event.y - moveDownY).toDouble())
                    if (!moveDragging && travelled > SLOP_DP * density) {
                        moveDragging = true
                        moveFrom = moveDownPoint
                    }
                    if (moveDragging) {
                        val snap = movePoint(event.x, event.y)
                        snapPreview = snap
                        moveTo = snap.point
                        moveFrom?.let { f -> listener.onMoveProgress(stepped(snap.point.x - f.x), stepped(snap.point.y - f.y)) }
                    }
                }
            }

            MotionEvent.ACTION_POINTER_UP -> {
                moveMulti = true
                val f = focusOf(event, skip = event.actionIndex)
                lastFocusX = f.first
                lastFocusY = f.second
            }

            MotionEvent.ACTION_UP -> {
                if (!moveMulti) {
                    val snap = movePoint(event.x, event.y)
                    val from = moveFrom
                    if (moveDragging && from != null) {
                        finishMove(listener, from, snap.point)
                    } else {
                        val first = moveTapBase
                        if (first == null) {
                            moveTapBase = snap.point // the first tap: from here
                            clearMove()
                            snapPreview = snap
                        } else {
                            finishMove(listener, first, snap.point)
                        }
                    }
                } else {
                    clearMove()
                }
                moveMulti = false
            }

            MotionEvent.ACTION_CANCEL -> clearMove()
        }
        invalidate()
        return true
    }

    /**
     * The picked object where it will go: at the shift so far ([setMoveShift]) and, while a finger carries it, that
     * shift and the finger's, with a line from where it was grabbed.
     */
    private fun drawMoveGhost(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        if (moveListener == null || moveKind != MoveKind.OBJECT) return
        val picked = selected ?: return
        val from = moveFrom
        val to = moveTo
        val (dx, dy) = moveShiftNow()
        if (dx == 0.0 && dy == 0.0) return
        val s = baseScale * zoom
        accentPaint.strokeWidth = 3f
        accentPaint.color = Color.argb(230, 0xff, 0xd1, 0x66)
        if (from != null && to != null) {
            val a = mapPoint(from, bounds, baseScale)
            val b = mapPoint(to, bounds, baseScale)
            canvas.drawLine(a.first, a.second, b.first, b.second, accentPaint)
        }
        canvas.save()
        canvas.translate((dx * s).toFloat(), (-dy * s).toFloat())
        picked.shapes.forEach { strokePickShape(canvas, it, bounds, baseScale) }
        if (moveParts.isNotEmpty()) {
            document?.entities?.forEach { if (it.handle?.substringBefore('/') in moveParts) drawEntity(canvas, it, bounds, baseScale) }
        }
        canvas.restore()
        accentPaint.strokeWidth = 2f
        accentPaint.color = context.getColor(R.color.entityAccent)
    }

    private val weightedPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }

    /**
     * The paint of a line, circle, arc or polyline: the shared one of its layer, or one with the stroke of its
     * weight (and of its geometric width at [pxPerUnit]). One reusable paint is enough: every caller draws with it
     * before the next call.
     */
    /**
     * The paint of an entity: its weight (see below), its own colour when the scene gives one that is not the plain white
     * of a line that says nothing, and its linetype as a dash effect. The one reusable paint is returned when it has
     * something of its own.
     */
    private fun paintFor(entity: DxfEntity, weight: Int, geomWidth: Double, pxPerUnit: Double): Paint {
        if (haloPass) return haloPaint
        val base = paintFor(entity.layer, weight, geomWidth, pxPerUnit)
        val shown = EntityColors.display(entity.color)
        val dash = dashEffect(entity.dash, pxPerUnit)
        if (shown == null && dash == null) return base
        entityPaint.set(base)
        if (shown != null) entityPaint.color = shown
        entityPaint.pathEffect = dash
        return entityPaint
    }

    private val entityPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val dashCache = HashMap<List<Double>, DashPathEffect?>()
    private var dashCacheScale = Double.NaN

    /** The dash effect of a linetype pattern at [pxPerUnit] (one per pattern while the scale stays the same), null for a solid line. */
    private fun dashEffect(pattern: List<Double>?, pxPerUnit: Double): DashPathEffect? {
        if (pattern == null) return null
        if (pxPerUnit != dashCacheScale) {
            dashCache.clear()
            dashCacheScale = pxPerUnit
        }
        return dashCache.getOrPut(pattern) { LinePattern.intervals(pattern, pxPerUnit)?.let { DashPathEffect(it, 0f) } }
    }

    /** A polyline: segment by segment, but as one path when it has a linetype, so the dashes run on across the corners. */
    private fun drawPolylineEntity(canvas: Canvas, entity: DxfPolyline, bounds: RectBounds, baseScale: Double) {
        val paint = paintFor(entity, entity.lineWeight, entity.geomWidth, baseScale * zoom)
        if (paint.pathEffect != null && entity.points.size > 1) {
            val path = Path()
            entity.points.forEachIndexed { i, pt ->
                val m = mapPoint(pt, bounds, baseScale)
                if (i == 0) path.moveTo(m.first, m.second) else path.lineTo(m.first, m.second)
            }
            if (entity.closed && entity.points.size > 2) path.close()
            canvas.drawPath(path, paint)
            return
        }
        for (index in 0 until entity.points.lastIndex) {
            val a = mapPoint(entity.points[index], bounds, baseScale)
            val b = mapPoint(entity.points[index + 1], bounds, baseScale)
            canvas.drawLine(a.first, a.second, b.first, b.second, paint)
        }
        if (entity.closed && entity.points.size > 2) {
            val a = mapPoint(entity.points.first(), bounds, baseScale)
            val b = mapPoint(entity.points.last(), bounds, baseScale)
            canvas.drawLine(a.first, a.second, b.first, b.second, paint)
        }
    }

    private fun paintFor(layer: String?, weight: Int, geomWidth: Double = 0.0, pxPerUnit: Double = 0.0): Paint {
        val base = paintForLayer(layer)
        if (!lineWeightsOn || LineWeights.isPlain(weight, geomWidth)) return base
        weightedPaint.set(base)
        weightedPaint.strokeWidth = LineWeights.polylinePx(weight, geomWidth, pxPerUnit)
        return weightedPaint
    }

    /** The paint of a fill, a face or a point: its own colour, without a weight or a pattern. */
    private fun paintOf(entity: DxfEntity): Paint {
        if (haloPass) return haloPaint
        val shown = EntityColors.display(entity.color) ?: return paintForLayer(entity.layer)
        entityPaint.set(paintForLayer(entity.layer))
        entityPaint.color = shown
        return entityPaint
    }

    private fun paintForLayer(layer: String?): Paint {
        val value = layer.orEmpty().uppercase()
        return when {
            value.contains("MARK") -> accentPaint
            else -> linePaint
        }
    }

    private fun textColorForLayer(layer: String?): Int {
        return when {
            layer.orEmpty().uppercase().startsWith("GEN_RAW") -> Color.parseColor("#c8d2dc")
            else -> Color.WHITE
        }
    }

    private fun drawDimensionOverlay(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        if (autoDimensionEnabled) {
            drawOverallBoundsDimension(canvas, bounds, baseScale)
            drawDetailedAutoDimensions(canvas, bounds, baseScale)
        }
    }

    private fun drawOverallBoundsDimension(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        val widthValue = bounds.width
        val heightValue = bounds.height
        if (!widthValue.isFinite() || !heightValue.isFinite()) return

        val bottomLeft = mapPoint(Point2(bounds.minX, bounds.minY), bounds, baseScale)
        val bottomRight = mapPoint(Point2(bounds.maxX, bounds.minY), bounds, baseScale)
        val topLeft = mapPoint(Point2(bounds.minX, bounds.maxY), bounds, baseScale)
        val topRight = mapPoint(Point2(bounds.maxX, bounds.maxY), bounds, baseScale)

        val horizontalOffset = 36f
        val verticalOffset = 42f
        val tick = 14f
        val labelPaddingX = 12f
        val labelPaddingY = 7f
        val screenLeft = minOf(bottomLeft.first, topLeft.first)
        val screenRight = maxOf(bottomRight.first, topRight.first)
        val screenTop = minOf(topLeft.second, topRight.second)
        val screenBottom = maxOf(bottomLeft.second, bottomRight.second)
        val hY = (screenBottom + horizontalOffset).coerceAtMost(height - 16f)
        val vX = (screenRight + verticalOffset).coerceAtMost(width - 16f)

        canvas.drawLine(bottomLeft.first, bottomLeft.second, bottomLeft.first, hY, dimensionPaint)
        canvas.drawLine(bottomRight.first, bottomRight.second, bottomRight.first, hY, dimensionPaint)
        canvas.drawLine(bottomLeft.first, hY, bottomRight.first, hY, dimensionSolidPaint)
        canvas.drawLine(bottomLeft.first, hY - tick, bottomLeft.first, hY + tick, dimensionSolidPaint)
        canvas.drawLine(bottomRight.first, hY - tick, bottomRight.first, hY + tick, dimensionSolidPaint)
        drawDimensionLabel(canvas, context.getString(R.string.s0011, length(widthValue)), (screenLeft + screenRight) / 2f, hY - 10f, labelPaddingX, labelPaddingY)

        canvas.drawLine(topRight.first, topRight.second, vX, topRight.second, dimensionPaint)
        canvas.drawLine(bottomRight.first, bottomRight.second, vX, bottomRight.second, dimensionPaint)
        canvas.drawLine(vX, screenTop, vX, screenBottom, dimensionSolidPaint)
        canvas.drawLine(vX - tick, screenTop, vX + tick, screenTop, dimensionSolidPaint)
        canvas.drawLine(vX - tick, screenBottom, vX + tick, screenBottom, dimensionSolidPaint)
        drawDimensionLabel(canvas, context.getString(R.string.s0012, length(heightValue)), vX - 10f, (screenTop + screenBottom) / 2f, labelPaddingX, labelPaddingY, alignRight = true)
    }

    private fun drawDetailedAutoDimensions(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        val doc = document ?: return
        var drawnCount = 0
        val maxAutoLabels = 90
        doc.entities.forEach { entity ->
            if (drawnCount >= maxAutoLabels) return@forEach
            if (entity.layer != null && hiddenLayers.contains(entity.layer)) return@forEach
            if (!isSelectableLayer(entity.layer)) return@forEach
            when (entity) {
                is DxfLine -> {
                    val len = distance(entity.start, entity.end)
                    if (len > 0.0001) {
                        drawLineDimension(canvas, bounds, baseScale, entity.start, entity.end, formatDimensionValue(len), 22f)
                        drawnCount++
                    }
                }
                is DxfPolyline -> {
                    for (index in 0 until entity.points.lastIndex) {
                        if (drawnCount >= maxAutoLabels) break
                        val start = entity.points[index]
                        val end = entity.points[index + 1]
                        val len = distance(start, end)
                        if (len > 0.0001) {
                            drawLineDimension(canvas, bounds, baseScale, start, end, formatDimensionValue(len), 18f)
                            drawnCount++
                        }
                    }
                    if (entity.closed && entity.points.size > 2 && drawnCount < maxAutoLabels) {
                        val start = entity.points.last()
                        val end = entity.points.first()
                        val len = distance(start, end)
                        if (len > 0.0001) {
                            drawLineDimension(canvas, bounds, baseScale, start, end, formatDimensionValue(len), 18f)
                            drawnCount++
                        }
                    }
                }
                is DxfArc -> {
                    val sweep = normalizeSweep(entity.startAngle, entity.endAngle)
                    val arcLength = entity.radius * Math.toRadians(sweep)
                    val label = context.getString(R.string.s0013, formatDimensionValue(entity.radius), formatDimensionValue(arcLength))
                    drawRadialDimension(canvas, bounds, baseScale, entity.center, entity.radius, entity.startAngle + sweep / 2.0, label, 28f)
                    drawnCount++
                }
                is DxfCircle -> {
                    drawRadialDimension(canvas, bounds, baseScale, entity.center, entity.radius, 45.0, "Φ ${formatDimensionValue(entity.radius * 2.0)}", 28f)
                    drawnCount++
                }
                else -> Unit
            }
        }
    }


    private fun drawLineDimension(
        canvas: Canvas,
        bounds: RectBounds,
        baseScale: Double,
        start: Point2,
        end: Point2,
        label: String,
        offset: Float
    ) {
        val a = mapPoint(start, bounds, baseScale)
        val b = mapPoint(end, bounds, baseScale)
        val dx = b.first - a.first
        val dy = b.second - a.second
        val screenLength = sqrt((dx * dx + dy * dy).toDouble()).toFloat()
        if (screenLength <= 1f) return
        val nx = -dy / screenLength
        val ny = dx / screenLength
        val ax = a.first + nx * offset
        val ay = a.second + ny * offset
        val bx = b.first + nx * offset
        val by = b.second + ny * offset
        val tick = 10f
        canvas.drawLine(a.first, a.second, ax, ay, dimensionPaint)
        canvas.drawLine(b.first, b.second, bx, by, dimensionPaint)
        canvas.drawLine(ax, ay, bx, by, dimensionSolidPaint)
        canvas.drawLine(ax - nx * tick, ay - ny * tick, ax + nx * tick, ay + ny * tick, dimensionSolidPaint)
        canvas.drawLine(bx - nx * tick, by - ny * tick, bx + nx * tick, by + ny * tick, dimensionSolidPaint)
        drawDimensionLabel(canvas, label, (ax + bx) / 2f, (ay + by) / 2f - 8f, 10f, 6f)
    }

    private fun drawRadialDimension(
        canvas: Canvas,
        bounds: RectBounds,
        baseScale: Double,
        center: Point2,
        radius: Double,
        angleDegrees: Double,
        label: String,
        extensionPx: Float
    ) {
        if (radius <= 0.0) return
        val angle = Math.toRadians(angleDegrees)
        val edge = Point2(center.x + radius * cos(angle), center.y + radius * sin(angle))
        val c = mapPoint(center, bounds, baseScale)
        val e = mapPoint(edge, bounds, baseScale)
        val dx = e.first - c.first
        val dy = e.second - c.second
        val length = sqrt((dx * dx + dy * dy).toDouble()).toFloat()
        if (length <= 1f) return
        val ux = dx / length
        val uy = dy / length
        val lx = e.first + ux * extensionPx
        val ly = e.second + uy * extensionPx
        canvas.drawCircle(c.first, c.second, 5f, dimensionSolidPaint)
        canvas.drawLine(c.first, c.second, e.first, e.second, dimensionSolidPaint)
        canvas.drawLine(e.first, e.second, lx, ly, dimensionPaint)
        drawDimensionLabel(canvas, label, lx + ux * 10f, ly + uy * 10f, 10f, 6f)
    }


    private fun drawDimensionLabel(
        canvas: Canvas,
        label: String,
        anchorX: Float,
        anchorY: Float,
        paddingX: Float,
        paddingY: Float,
        alignRight: Boolean = false
    ) {
        textPaint.color = Color.parseColor("#ffcf5a")
        textPaint.textSize = 24f
        val metrics = textPaint.fontMetrics
        val textWidth = textPaint.measureText(label)
        val left = if (alignRight) anchorX - textWidth - paddingX * 2f else anchorX - textWidth / 2f - paddingX
        val top = anchorY + metrics.ascent - paddingY
        val right = left + textWidth + paddingX * 2f
        val bottom = anchorY + metrics.descent + paddingY
        canvas.drawRoundRect(RectF(left, top, right, bottom), 10f, 10f, dimensionTextBgPaint)
        canvas.drawText(label, left + paddingX, anchorY, textPaint)
    }

    /** The words for [DrawingUnits]. */
    private val say: Say = { id, args -> context.getString(id, *args) }

    /** A length that was measured, in the unit of the drawing and to its thousandth: `2.354 m`. */
    private fun length(v: Double): String = DrawingUnits.length(v, document?.units, say)

    private fun area(v: Double): String = DrawingUnits.area(v, document?.units, say)

    /** The number on a dimension line that the canvas adds by itself: there are many of them, so without the unit. */
    private fun formatDimensionValue(value: Double): String = DrawingUnits.number(value, if (abs(value) >= 1000.0) 1 else 3)

    private val rubberPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.getColor(R.color.entityAccent)
        strokeWidth = 2f
        style = Paint.Style.STROKE
        pathEffect = android.graphics.DashPathEffect(floatArrayOf(14f, 10f), 0f)
    }

    /** The line from the last point that is down to the point that is aimed at, and the small window with the numbers. */
    private fun drawMeasureAim(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        val aim = snapPreview?.point
        if (aim != null) {
            val last = when (measureMode) {
                MeasureMode.DISTANCE -> if (measureEnd == null) measureStart else null
                MeasureMode.ANGLE -> if (anglePoints.size in 1..2) anglePoints.last() else null
                MeasureMode.AREA -> areaPoints.lastOrNull()
                MeasureMode.NONE -> null
            }
            if (last != null) {
                val a = mapPoint(last, bounds, baseScale)
                val b = mapPoint(aim, bounds, baseScale)
                canvas.drawLine(a.first, a.second, b.first, b.second, rubberPaint)
                if (measureMode == MeasureMode.AREA && areaAutoClose && areaPoints.size >= 2) {
                    val first = mapPoint(areaPoints.first(), bounds, baseScale)
                    canvas.drawLine(b.first, b.second, first.first, first.second, rubberPaint)
                }
            }
        }
        val text = liveText ?: return
        if (snapPreview == null) return
        val lines = text.split('\n')
        textPaint.textSize = 26f
        textPaint.color = Color.WHITE
        val w = (lines.maxOfOrNull { textPaint.measureText(it) } ?: 0f)
        val lineH = 34f
        val x = (liveX - w / 2f).coerceIn(14f, max(14f, width - w - 14f))
        var top = liveY - 90f - lineH * (lines.size - 1)
        if (top < 44f) top = liveY + 80f
        canvas.drawRoundRect(RectF(x - 10f, top - 30f, x + w + 10f, top + lineH * (lines.size - 1) + 12f), 12f, 12f, dimensionTextBgPaint)
        lines.forEachIndexed { i, line -> canvas.drawText(line, x, top + lineH * i, textPaint) }
    }

    private fun drawMeasureOverlay(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        drawMeasureAim(canvas, bounds, baseScale)
        when (measureMode) {
            MeasureMode.DISTANCE -> {
                val start = measureStart ?: return
                val end = measureEnd ?: return
                val a = mapPoint(start, bounds, baseScale)
                val b = mapPoint(end, bounds, baseScale)
                canvas.drawLine(a.first, a.second, b.first, b.second, accentPaint)
                canvas.drawCircle(a.first, a.second, 8f, accentPaint)
                canvas.drawCircle(b.first, b.second, 8f, accentPaint)
            }

            MeasureMode.ANGLE -> {
                anglePoints.forEach { point ->
                    val mapped = mapPoint(point, bounds, baseScale)
                    canvas.drawCircle(mapped.first, mapped.second, 8f, accentPaint)
                }
                if (anglePoints.size >= 2) {
                    val a = mapPoint(anglePoints[0], bounds, baseScale)
                    val b = mapPoint(anglePoints[1], bounds, baseScale)
                    canvas.drawLine(a.first, a.second, b.first, b.second, accentPaint)
                }
                if (anglePoints.size == 3) {
                    val b = mapPoint(anglePoints[1], bounds, baseScale)
                    val c = mapPoint(anglePoints[2], bounds, baseScale)
                    canvas.drawLine(b.first, b.second, c.first, c.second, accentPaint)
                }
            }

            MeasureMode.AREA -> {
                if (areaPoints.isEmpty()) return
                val path = Path()
                areaPoints.forEachIndexed { index, point ->
                    val mapped = mapPoint(point, bounds, baseScale)
                    if (index == 0) {
                        path.moveTo(mapped.first, mapped.second)
                    } else {
                        path.lineTo(mapped.first, mapped.second)
                    }
                    canvas.drawCircle(mapped.first, mapped.second, 7f, accentPaint)
                }
                val shouldClose = areaAutoClose && areaPoints.size >= 3
                if (shouldClose) {
                    path.close()
                    canvas.drawPath(path, overlayFillPaint)
                }
                canvas.drawPath(path, accentPaint)
                if (shouldClose) {
                    val first = mapPoint(areaPoints.first(), bounds, baseScale)
                    val last = mapPoint(areaPoints.last(), bounds, baseScale)
                    canvas.drawLine(last.first, last.second, first.first, first.second, accentPaint)
                }
            }

            MeasureMode.NONE -> Unit
        }
    }

    private fun drawSnapOverlay(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        val preview = snapPreview ?: return
        val mapped = mapPoint(preview.point, bounds, baseScale)
        canvas.drawCircle(mapped.first, mapped.second, 11f, snapMarkerPaint)
        canvas.drawLine(mapped.first - 14f, mapped.second, mapped.first + 14f, mapped.second, snapMarkerPaint)
        canvas.drawLine(mapped.first, mapped.second - 14f, mapped.first, mapped.second + 14f, snapMarkerPaint)
        textPaint.color = Color.parseColor("#9fe8ff")
        textPaint.textSize = 24f
        canvas.drawText(preview.label, mapped.first + 16f, mapped.second - 12f, textPaint)
    }

    /** Where the core draws a point to (`snap_at`); a point that nothing is near stays where it is. */
    private fun snapMeasurementPoint(rawPoint: Point2): SnapPreview {
        val t0 = System.nanoTime()
        try {
            return snapMeasurementPointTimed(rawPoint)
        } finally {
            snapTimes.since(t0)
        }
    }

    private fun snapMeasurementPointTimed(rawPoint: Point2): SnapPreview {
        val free = SnapPreview(rawPoint, context.getString(R.string.s0017))
        val ed = core ?: return free
        val hit = ed.snapAt(rawPoint.x, rawPoint.y, selectionTolerance() * 1.25, hiddenLayers).getOrNull()?.optJSONObject("snap") ?: return free
        val x = hit.optDouble("x")
        val y = hit.optDouble("y")
        if (!x.isFinite() || !y.isFinite()) return free
        val label = when (hit.optString("kind")) {
            "end" -> R.string.s0018
            "mid" -> R.string.s0019
            "center" -> R.string.snap_center
            "node" -> R.string.snap_node
            "intersection" -> R.string.snap_cross
            else -> R.string.s0020
        }
        return SnapPreview(Point2(x, y), context.getString(label))
    }

    /**
     * A pale wide stroke along the picked object, drawn **under** the entities: the object keeps its own colour, weight and
     * linetype on top of it, so a change of colour can be seen at once and the selection is still plain.
     */
    private fun drawSelectionHalo(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        val picked = selected ?: return
        accentPaint.strokeWidth = 11f
        accentPaint.color = Color.argb(150, 0x8b, 0xe9, 0xfd)
        picked.shapes.forEach { if (it !is PickShape.Dot) strokePickShape(canvas, it, bounds, baseScale) }
        accentPaint.strokeWidth = 2f
        accentPaint.color = context.getColor(R.color.entityAccent)
    }

    /** What marks the picked object above the drawing: the frame of a whole object (a block, a hatch) and the end points. */
    private fun drawSelectionOverlay(canvas: Canvas, bounds: RectBounds, baseScale: Double) {
        val picked = selected ?: return
        for ((width, color) in listOf(9f to Color.parseColor("#8be9fd"), 4f to context.getColor(R.color.entityAccent))) {
            accentPaint.strokeWidth = width
            accentPaint.color = color
            picked.shapes.forEach { if (it is PickShape.Dot) strokePickShape(canvas, it, bounds, baseScale) }
            val box = picked.box
            if (picked.outlineBox && box != null) {
                val a = mapPoint(Point2(box[0], box[1]), bounds, baseScale)
                val b = mapPoint(Point2(box[2], box[3]), bounds, baseScale)
                val pad = 6f
                canvas.drawRect(
                    minOf(a.first, b.first) - pad, minOf(a.second, b.second) - pad,
                    maxOf(a.first, b.first) + pad, maxOf(a.second, b.second) + pad, accentPaint
                )
            }
        }
        accentPaint.strokeWidth = 2f
        accentPaint.color = context.getColor(R.color.entityAccent)
    }

    private fun strokePickShape(canvas: Canvas, shape: PickShape, bounds: RectBounds, baseScale: Double) {
        when (shape) {
            is PickShape.Line -> {
                val a = mapPoint(Point2(shape.x0, shape.y0), bounds, baseScale)
                val b = mapPoint(Point2(shape.x1, shape.y1), bounds, baseScale)
                canvas.drawLine(a.first, a.second, b.first, b.second, accentPaint)
            }
            is PickShape.Poly -> {
                val path = Path()
                for (i in 0 until shape.xy.size / 2) {
                    val m = mapPoint(Point2(shape.xy[i * 2], shape.xy[i * 2 + 1]), bounds, baseScale)
                    if (i == 0) path.moveTo(m.first, m.second) else path.lineTo(m.first, m.second)
                }
                if (shape.closed) path.close()
                canvas.drawPath(path, accentPaint)
            }
            is PickShape.Circle -> {
                val c = mapPoint(Point2(shape.x, shape.y), bounds, baseScale)
                canvas.drawCircle(c.first, c.second, (shape.r * baseScale * zoom).toFloat(), accentPaint)
            }
            is PickShape.Arc -> {
                val c = mapPoint(Point2(shape.x, shape.y), bounds, baseScale)
                val radius = (shape.r * baseScale * zoom).toFloat()
                val rect = RectF(c.first - radius, c.second - radius, c.first + radius, c.second + radius)
                val start = cadAngleToCanvasAngle(shape.a0)
                val sweep = cadSweepToCanvasSweep(normalizeSweep(shape.a0, shape.a1))
                canvas.drawArc(rect, start.toFloat(), sweep.toFloat(), false, accentPaint)
            }
            is PickShape.Dot -> {
                val c = mapPoint(Point2(shape.x, shape.y), bounds, baseScale)
                canvas.drawCircle(c.first, c.second, 7f, selectionEndPaint)
            }
        }
    }

    private fun screenToModel(x: Float, y: Float): Point2 {
        val doc = document ?: return Point2(0.0, 0.0)
        val bounds = activeBounds(doc)
        val baseScale = baseScale(bounds)
        val scaledWidth = bounds.width * baseScale * zoom
        val scaledHeight = bounds.height * baseScale * zoom
        val contentOffsetX = ((width - scaledWidth) / 2.0).coerceAtLeast(32.0)
        val contentOffsetY = ((height - scaledHeight) / 2.0).coerceAtLeast(32.0)
        val modelX = ((x - contentOffsetX.toFloat() - panX) / (baseScale * zoom)) + bounds.minX
        val modelY = (((height - y) + panY - contentOffsetY.toFloat()) / (baseScale * zoom)) + bounds.minY
        return Point2(modelX, modelY)
    }

    /** Why the last call of [measured] failed (the core refused); null when it worked or there is no core. */
    private var measureError: Throwable? = null

    /** The numbers of a measurement come from the core (`measure_points`); null when there is no core or it refuses. */
    private fun measured(kind: String, points: List<Point2>): org.json.JSONObject? {
        measureError = null
        val result = core?.measurePoints(kind, points) ?: return null
        return result.onFailure { measureError = it }.getOrNull()
    }

    /** What the readout says when the numbers could not be had: the reason, never a zero that looks like a result. */
    private fun measureFailed(): String {
        val why = measureError?.let { DrawingEditor.message(it) }?.takeIf { it.isNotBlank() }
        return if (why != null) context.getString(R.string.measure_failed_why, why) else context.getString(R.string.measure_failed)
    }

    private fun formatDistance(): String? {
        val start = measureStart ?: return null
        val end = measureEnd ?: return null
        val d = measured("distance", listOf(start, end))?.optDouble("distance") ?: return measureFailed()
        return context.getString(R.string.s0021, length(d))
    }

    private fun formatAngleState(): String {
        return when (anglePoints.size) {
            0 -> measureHint(MeasureMode.ANGLE)
            1 -> context.getString(R.string.s0022, DrawingUnits.number(anglePoints[0].x), DrawingUnits.number(anglePoints[0].y))
            2 -> context.getString(R.string.s0023)
            else -> {
                val degrees = measured("angle", anglePoints)?.optDouble("degrees") ?: return measureFailed()
                context.getString(R.string.s0024).format(degrees)
            }
        }
    }

    private fun formatAreaState(forceClosed: Boolean = false): String {
        if (areaPoints.isEmpty()) return measureHint(MeasureMode.AREA)
        if (areaPoints.size < 2) return context.getString(R.string.s0025, areaPoints.size)
        val closed = forceClosed || (areaAutoClose && areaPoints.size >= 3)
        if (!closed) {
            return context.getString(R.string.s0026, areaPoints.size)
        }
        val numbers = measured("area", areaPoints) ?: return measureFailed()
        return context.getString(R.string.s0027, area(numbers.optDouble("area")), length(numbers.optDouble("perimeter")))
    }

    private fun measureHint(mode: MeasureMode): String {
        return when (mode) {
            MeasureMode.NONE -> ""
            MeasureMode.DISTANCE -> context.getString(R.string.s0028)
            MeasureMode.ANGLE -> context.getString(R.string.s0029)
            MeasureMode.AREA -> context.getString(R.string.s0030)
        }
    }




    private fun distance(a: Point2, b: Point2): Double {
        val dx = b.x - a.x
        val dy = b.y - a.y
        return sqrt(dx * dx + dy * dy)
    }




    private fun selectionTolerance(): Double {
        val doc = document ?: return 24.0
        val scale = baseScale(activeBounds(doc)) * zoom
        return (40.0 / scale.coerceAtLeast(0.0001))
    }

    private fun isSelectableLayer(layer: String?): Boolean {
        return true
    }




    private inner class ScaleListener : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(detector: ScaleGestureDetector): Boolean {
            val doc = document ?: return true
            val bounds = activeBounds(doc)
            val baseScale = baseScale(bounds)
            val focusModel = screenToModel(detector.focusX, detector.focusY)
            val newZoom = (zoom * detector.scaleFactor).coerceIn(MIN_ZOOM, MAX_ZOOM) // H3: was 20f

            val scaledWidth = bounds.width * baseScale * newZoom
            val scaledHeight = bounds.height * baseScale * newZoom
            val contentOffsetX = ((width - scaledWidth) / 2.0).coerceAtLeast(32.0)
            val contentOffsetY = ((height - scaledHeight) / 2.0).coerceAtLeast(32.0)

            panX = (detector.focusX - ((focusModel.x - bounds.minX) * baseScale * newZoom + contentOffsetX)).toFloat()
            panY = (detector.focusY - (height - ((focusModel.y - bounds.minY) * baseScale * newZoom + contentOffsetY))).toFloat()
            zoom = newZoom
            clampPan(bounds, baseScale)
            invalidate()
            return true
        }
    }

    private inner class GestureListener : GestureDetector.SimpleOnGestureListener() {
        override fun onSingleTapConfirmed(e: MotionEvent): Boolean {
            // what is under the finger is the core's to say: the screen hears of it through `onCanvasTap`
            val model = screenToModel(e.x, e.y)
            listener?.onCanvasTap(model.x, model.y, selectionTolerance())
            return true
        }

        override fun onDoubleTap(e: MotionEvent): Boolean {
            resetViewport()
            invalidate()
            return true
        }
    }
}

private data class SnapPreview(
    val point: Point2,
    val label: String
)
