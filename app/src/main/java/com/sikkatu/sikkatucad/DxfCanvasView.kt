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
import java.util.Collections
import java.util.IdentityHashMap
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
        /** A finger rests on the sheet: model coordinates and the touch tolerance, as in [onCanvasTap]. */
        fun onCanvasHold(x: Double, y: Double, tolerance: Double) {}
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
    private val sizePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = SIZE_COLOR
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
        if (keepView) {
            if (late.isNotEmpty()) { // the edit may have taken some of them away
                val had = Collections.newSetFromMap(IdentityHashMap<DxfEntity, Boolean>()).apply { addAll(late) }
                late.clear()
                document.entities.filterTo(late) { it in had }
            }
            late += document.fresh
        } else {
            picture.forget()
            late.clear()
        }
        this.document = document
        chosenAt = null
        movePartsAt = null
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
        measureStroke.over = true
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
        val bounds = extent(doc)
        return context.getString(R.string.s0008, length(bounds.width), length(bounds.height))
    }


    fun setAreaAutoClose(enabled: Boolean) {
        areaAutoClose = enabled
        if (measureMode == MeasureMode.AREA) tellMeasurement()
        invalidate()
    }

    fun completeAreaMeasurement() {
        if (measureMode == MeasureMode.AREA) {
            tellMeasurement(closed = true)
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
                measureTold++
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
                tellMeasurement()
            }

            MeasureMode.AREA -> {
                if (areaPoints.isNotEmpty()) {
                    areaPoints.removeAt(areaPoints.lastIndex)
                }
                tellMeasurement()
            }

            MeasureMode.NONE -> Unit
        }
        invalidate()
    }

    fun clearMeasurement(notify: Boolean = true) {
        measureStroke.over = true
        measureTold++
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
        val place = placeOf(viewBounds, baseScale)
        val screen = SheetScreen.of(place, resources.displayMetrics.density, markPaint, sized = autoDimensionEnabled)
        val written = notes?.on(screen).orEmpty()
        val look = SheetLook(hiddenLayers, emphasis, faintLayer, written.mapNotNull { it.instead }.toSet(), lineWeightsOn)
        val visible = doc.index.within(place.seen(SheetPicture.EDGE_PX))
        drawChosen(canvas, doc, place)
        drawObjects(canvas, doc, visible, look, place)
        drawSelectionOverlay(canvas, viewBounds, baseScale)
        drawMarks(canvas, written, screen)
        drawSnapOverlay(canvas, viewBounds, baseScale)
        if (autoDimensionEnabled) drawSizes(canvas, SheetSizer.Want(doc, look, extent(doc), place, visible, boxesOf(written, screen)), screen) else sizer.forget()
        drawMeasureOverlay(canvas, viewBounds, baseScale)
        drawToolOverlay(canvas, viewBounds, baseScale)
        drawMoveGhost(canvas, viewBounds, baseScale)
        over?.draw(canvas, place)
        hand?.draw(pen.on(canvas, place))
        loupe.at?.let { drawLoupe(canvas, doc, viewBounds, baseScale, look, it) }
    }

    /**
     * What the finger covers, larger, in the window of the [loupe]: the same drawing and the same marks over it, once more
     * for a sheet that stands three times as near with its middle at the finger.
     */
    private fun drawLoupe(canvas: Canvas, doc: DxfDocument, bounds: RectBounds, baseScale: Double, look: SheetLook, at: Pair<Float, Float>) {
        val window = loupe.window(width, height)
        val middle = screenToModel(at.first, at.second)
        val (z, x, y) = Triple(zoom, panX, panY)
        zoom = z * Loupe.TIMES
        panX = 0f
        panY = 0f
        val there = placeOf(bounds, baseScale)
        panX = window.centerX() - there.x(middle.x)
        panY = window.centerY() - there.y(middle.y)
        try {
            val place = placeOf(bounds, baseScale)
            val half = window.width() / 2 / place.k
            val seen = doc.index.within(RectBounds(middle.x - half, middle.y - half, middle.x + half, middle.y + half))
            loupe.draw(canvas, window) {
                canvas.drawRect(window, backgroundPaint)
                backdrop.draw(canvas, if (moveKind == MoveKind.BACKDROP) moveShiftNow() else null) { mapPoint(it, bounds, baseScale) }
                drawSelectionHalo(canvas, bounds, baseScale)
                if (seen.size <= SheetPicture.CROWD) painter.paint(canvas, doc, seen, look, place)
                drawSnapOverlay(canvas, bounds, baseScale, words = false)
                drawToolOverlay(canvas, bounds, baseScale)
                drawMoveGhost(canvas, bounds, baseScale)
                hand?.draw(pen.on(canvas, place))
            }
        } finally {
            zoom = z
            panX = x
            panY = y
        }
    }

    // ---- many objects chosen at once

    /** The objects that are chosen, by their handles in the drawing: they stand on a halo. */
    var chosen: Set<String> = emptySet()
        set(value) {
            field = value
            chosenAt = null
            invalidate()
        }

    /** Their numbers in the drawing on the screen, found when they are first drawn. */
    private var chosenAt: IntArray? = null

    private fun drawChosen(canvas: Canvas, doc: DxfDocument, place: SheetPlace) {
        if (chosen.isEmpty()) return
        val all = chosenAt ?: numbersOf(doc, chosen).also { chosenAt = it }
        val area = place.seen(SheetPicture.EDGE_PX)
        val list = ArrayList<DxfEntity>()
        for (i in all) if (doc.index.touches(i, area) && !isLayerHidden(doc.entities[i].layer)) {
            if (list.size == MOST_HALOS) break
            list += doc.entities[i]
        }
        painter.halo(canvas, list, CHOSEN_COLOR, place)
    }

    private fun numbersOf(doc: DxfDocument, handles: Set<String>): IntArray =
        doc.entities.indices.filter { i -> doc.entities[i].handle?.substringBefore('/') in handles }.toIntArray()

    // ---- a tool holds the finger

    private var hand: SheetHand? = null
    private val pen by lazy {
        SheetPen(context, object : SheetPainterOf {
            override val capRatio get() = painter.capRatio
            override fun objects(canvas: Canvas, handles: Set<String>, place: SheetPlace, mirror: Double?) {
                val doc = document ?: return
                val at = if (handles == chosen) chosenAt ?: numbersOf(doc, handles).also { chosenAt = it } else numbersOf(doc, handles)
                painter.mirror = mirror
                for (i in 0 until minOf(at.size, MOST_HALOS)) painter.draw(canvas, doc.entities[at[i]], place)
                painter.mirror = null
            }
        })
    }

    val isHeld: Boolean get() = hand != null

    /** From now on one finger is for [tool]; null: the canvas selects and moves as before. */
    fun hold(tool: SheetHand?) {
        hand?.drop()
        handStroke.over = true
        handStroke = LiveAnswers.Stroke() // a finger that is down already goes on with the new tool
        handMulti = false
        hand = tool
        snapPreview = null
        loupe.away()
        invalidate()
    }

    private var handStroke = LiveAnswers.Stroke()
    private var handMulti = false

    private fun handleHandTouch(tool: SheetHand, event: MotionEvent): Boolean {
        scaleDetector.onTouchEvent(event)
        val aim = { Aim(screenToModel(event.x, event.y), selectionTolerance(), event.eventTime - event.downTime) }
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                handStroke = LiveAnswers.Stroke()
                handMulti = false
                tool.down(aim())
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                handStroke.over = true
                handMulti = true
                snapPreview = null
                tool.drop()
                focusOf(event).let { (x, y) -> lastFocusX = x; lastFocusY = y }
            }
            MotionEvent.ACTION_MOVE -> if (handMulti || event.pointerCount > 1 || scaleDetector.isInProgress) {
                val f = focusOf(event)
                document?.takeIf { !scaleDetector.isInProgress }?.let { doc ->
                    panX += f.first - lastFocusX
                    panY += f.second - lastFocusY
                    val bounds = activeBounds(doc)
                    clampPan(bounds, baseScale(bounds))
                }
                lastFocusX = f.first
                lastFocusY = f.second
            } else {
                tool.move(aim())
            }
            MotionEvent.ACTION_POINTER_UP -> {
                handMulti = true
                focusOf(event, skip = event.actionIndex).let { (x, y) -> lastFocusX = x; lastFocusY = y }
            }
            MotionEvent.ACTION_UP -> {
                if (!handMulti) tool.up(aim())
                snapPreview = null
                handMulti = false
            }
            MotionEvent.ACTION_CANCEL -> {
                handStroke.over = true
                snapPreview = null
                tool.drop()
                handMulti = false
            }
        }
        invalidate()
        return true
    }

    /**
     * For the tool that holds the finger: the point of the drawing near [raw], or [raw] when there is none; it is marked on
     * the sheet. A finger that [pulls] is drawn to ends, middles, centres and crossings only: some line is near everywhere,
     * and what is pulled out of a line ([own]) must not be drawn back to it.
     */
    fun drawnTo(raw: Point2, passing: Boolean, pulls: Boolean = false, own: String? = null, then: (point: Point2, found: Boolean) -> Unit) {
        val stroke = handStroke
        snapped(stroke, raw, passing, false, if (pulls) POINTS else null, own, { null }) { snap, _ ->
            snapPreview = snap.takeIf { passing }
            then(snap.point, snap.point != raw)
        }
    }

    /** The layers that the screen does not show. */
    val layersAway: Set<String> get() = hiddenLayers

    // ---- the magnifier

    private val loupe = Loupe(context)
    private val showLoupe = Runnable {
        loupeAim?.let { (x, y) -> loupe.aim(x, y) }
        invalidate()
    }
    private var loupeAim: Pair<Float, Float>? = null

    /** A finger looks for a place on the sheet: after a moment the magnifier shows what it covers. A pen and a mouse cover nothing. */
    private fun followLoupe(event: MotionEvent) {
        val looks = hand?.seeks == true || (drawTool != null && drawTool?.freehand != true) || measureMode != MeasureMode.NONE || moveListener != null
        val covers = event.getToolType(0).let { it != MotionEvent.TOOL_TYPE_STYLUS && it != MotionEvent.TOOL_TYPE_MOUSE }
        val down = event.actionMasked == MotionEvent.ACTION_DOWN || event.actionMasked == MotionEvent.ACTION_MOVE
        if (!looks || !covers || !down || event.pointerCount > 1 || drawMultiTouch || measureMulti || moveMulti || handMulti || !Loupe.isOn(context)) {
            removeCallbacks(showLoupe)
            loupeAim = null
            loupe.away()
            return
        }
        loupeAim = event.x to event.y
        if (event.actionMasked == MotionEvent.ACTION_DOWN) postDelayed(showLoupe, Loupe.AFTER_MS) else if (loupe.at != null) loupe.aim(event.x, event.y)
    }

    private val painter = SheetPainter(context)
    private val picture = SheetPicture(context) { invalidate() }

    /** The objects that came after the picture of a crowded sheet was painted: they are drawn over it until the next one. */
    private val late = ArrayList<DxfEntity>()

    /** The canvas draws every object itself, whatever it takes: for a picture that is made once and kept. */
    private var wholeOnce = false

    /** Draws what the canvas shows, complete and sharp (a crowded sheet on the screen may be on its way to that). */
    fun drawComplete(canvas: Canvas) {
        wholeOnce = true
        try {
            draw(canvas)
        } finally {
            wholeOnce = false
        }
    }

    /** The objects of the drawing with the numbers [visible]: one by one, or as a picture when the sheet is crowded. */
    private fun drawObjects(canvas: Canvas, doc: DxfDocument, visible: IntArray, look: SheetLook, place: SheetPlace) {
        if (wholeOnce || visible.size <= SheetPicture.CROWD || picture.refused) {
            painter.paint(canvas, doc, visible, look, place)
            if (!wholeOnce && visible.size <= SheetPicture.CROWD) {
                picture.forget()
                late.clear()
            }
            return
        }
        if (picture.document === doc) late.clear()
        picture.draw(canvas, doc, look, place)
        if (picture.document != null) painter.paint(canvas, late, look, place)
    }

    private fun placeOf(bounds: RectBounds, baseScale: Double): SheetPlace {
        val k = baseScale * zoom
        val x = ((width - bounds.width * k) / 2.0).coerceAtLeast(32.0)
        val y = ((height - bounds.height * k) / 2.0).coerceAtLeast(32.0)
        return SheetPlace(k, x + panX - bounds.minX * k, height - y + panY + bounds.minY * k, width, height)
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

    /** What its owner draws over the sheet: the pins of the notes. */
    var over: SheetOver? = null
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

    /** Fits [area] of the drawing to the screen, or to what a panel over the right side of it leaves free: it takes [covered] pixels. */
    fun showArea(area: RectBounds, covered: Int = 0) {
        resetViewport()
        val free = width - covered
        frame = if (covered <= 0 || free <= 0) {
            area
        } else {
            val k = baseScale(area, free, height)
            val (w, h) = (width - 2 * RIM) / k to (height - 2 * RIM) / k
            val x = area.minX + area.width / 2 - (free / 2.0 - RIM) / k
            val y = area.minY + area.height / 2 - h / 2
            RectBounds(x, y, x + w, y + h)
        }
        invalidate()
    }

    /** What the objects of the drawing take; null for an empty one. */
    fun drawnArea(): RectBounds? = document?.takeIf { it.entities.isNotEmpty() }?.entityBounds

    /** Where the sheet is on the screen now; null: there is none. */
    val place: SheetPlace? get() = document?.let { doc -> activeBounds(doc).let { placeOf(it, baseScale(it)) } }

    /** What the screen shows of the drawing now, in its units. */
    fun visibleArea(): RectBounds {
        val a = screenToModel(0f, height.toFloat())
        val b = screenToModel(width.toFloat(), 0f)
        return RectBounds(a.x, a.y, b.x, b.y)
    }

    private val markPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER }

    private fun colorOf(tone: SheetMark.Tone): Int = when (tone) {
        SheetMark.Tone.AREA -> Color.parseColor("#ffd54f")
        SheetMark.Tone.SIDE -> Color.parseColor("#cfe8ff")
        SheetMark.Tone.SIZE -> SIZE_COLOR
        SheetMark.Tone.ANSWER -> Color.parseColor("#8ef0b0")
        SheetMark.Tone.PLACE -> Color.parseColor("#ffab91")
    }

    private fun drawMarks(canvas: Canvas, all: List<SheetMark>, screen: SheetScreen) {
        for (m in all) {
            if (m.text.isEmpty()) continue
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

    /** С28: how long each touch, each snap (the core included) and each frame of the canvas took. */
    val touchTimes = Timings()
    val snapTimes = Timings()
    val frameTimes = Timings()

    override fun onTouchEvent(event: MotionEvent): Boolean {
        val t0 = System.nanoTime()
        try {
            return handleTouch(event)
        } finally {
            followLoupe(event)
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
        hand?.let { return handleHandTouch(it, event) }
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

    /** What the fingers of this canvas ask the core. */
    private val answers = LiveAnswers()

    /** The touch that measures, the one that draws, the one that moves. */
    private var measureStroke = LiveAnswers.Stroke()
    private var drawStroke = LiveAnswers.Stroke()
    private var moveStroke = LiveAnswers.Stroke()

    /** The numbers that the small window at the finger shows (null: nothing to show yet) and where the finger is. */
    private var liveText: String? = null
    private var liveX = 0f
    private var liveY = 0f

    /** A finger down or moving aims (snaps to the drawing, shows the numbers of the measurement that this point would give); lifting puts the point down; two fingers move and zoom the sheet. */
    private fun handleMeasureTouch(event: MotionEvent): Boolean {
        scaleDetector.onTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                measureStroke = LiveAnswers.Stroke()
                measureMulti = false
                measureAiming = true
                aimMeasurement(event.x, event.y)
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                // a second finger: a zoom or a move of the sheet, not an aim
                measureStroke.over = true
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
                    snapped(measureStroke, screenToModel(event.x, event.y), passing = false) {
                        snapPreview = null
                        liveText = null
                        commitMeasurementPoint(it.point)
                    }
                }
                measureAiming = false
                measureMulti = false
            }

            MotionEvent.ACTION_CANCEL -> {
                measureStroke.over = true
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
                    measureStroke.over = true
                    measureStroke = LiveAnswers.Stroke()
                    snapPreview = null
                    liveText = null
                    invalidate()
                    return true
                }
            }
        }
        return super.onGenericMotionEvent(event)
    }

    /** The finger (or the cursor) is at ([x], [y]): the point it is drawn to, and the numbers that this point would give. */
    private fun aimMeasurement(x: Float, y: Float) {
        val fixed = placed()
        val kind = kindWith(fixed.size + 1)
        val ed = core
        snapped(measureStroke, screenToModel(x, y), passing = true, more = { p -> kind?.let { ed?.measurePoints(it, fixed + p)?.getOrNull() } }) { snap, numbers ->
            snapPreview = snap
            liveX = x
            liveY = y
            liveText = if (kind == null) context.getString(R.string.meas_xy, DrawingUnits.number(snap.point.x), DrawingUnits.number(snap.point.y))
            else numbers?.let { liveMeasureText(kind, it) }
        }
    }

    /** The points of the measurement that are down already; none when the next one begins another. */
    private fun placed(): List<Point2> = when (measureMode) {
        MeasureMode.NONE -> emptyList()
        MeasureMode.DISTANCE -> listOfNotNull(measureStart).filter { measureEnd == null }
        MeasureMode.ANGLE -> if (anglePoints.size == 3) emptyList() else anglePoints.toList()
        MeasureMode.AREA -> areaPoints.toList()
    }

    /** What the core measures of so many points: two are a distance, whatever they are the beginning of. */
    private fun kindWith(points: Int): String? = when {
        measureMode == MeasureMode.NONE || points < 2 -> null
        points == 2 -> "distance"
        measureMode == MeasureMode.ANGLE -> "angle"
        else -> "area"
    }

    /** The numbers of the measurement as it would be if the finger were lifted now: shift, angle or area. */
    private fun liveMeasureText(kind: String, r: org.json.JSONObject): String {
        val n = { key: String -> DrawingUnits.number(r.optDouble(key)) }
        return when (kind) {
            "distance" -> context.getString(R.string.meas_shift, length(r.optDouble("distance")), n("dx"), n("dy"))
            "angle" -> context.getString(R.string.meas_angle, n("degrees"))
            else -> context.getString(R.string.meas_area, area(r.optDouble("area")), length(r.optDouble("perimeter")))
        }
    }

    // ---- live drawing: a finger places the points of a shape, the shape follows the finger

    /** Start drawing [tool]: from now on a finger draws; two fingers still zoom and move the sheet. */
    fun startDraw(tool: DrawTool) {
        drawStroke.over = true
        drawTool = tool
        drawMultiTouch = false
        selected = null
        setMeasureMode(MeasureMode.NONE)
        invalidate()
    }

    fun stopDraw() {
        drawStroke.over = true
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

    /**
     * The point under the finger goes to [then]: snapped to the drawing, except for a free stroke (the smart pen) that
     * must not jump.
     */
    private fun drawPoint(tool: DrawTool, x: Float, y: Float, passing: Boolean, then: (Point2) -> Unit) {
        if (tool.freehand || !tool.snaps) {
            snapPreview = null
            then(screenToModel(x, y))
            return
        }
        snapped(drawStroke, screenToModel(x, y), passing) {
            snapPreview = it
            then(it.point)
            listener?.onDrawChanged()
        }
    }

    private fun handleDrawTouch(tool: DrawTool, event: MotionEvent): Boolean {
        scaleDetector.onTouchEvent(event)
        val density = resources.displayMetrics.density
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                drawStroke = LiveAnswers.Stroke()
                drawMultiTouch = false
                val grab = pxToModel(GRAB_DP * density)
                drawPoint(tool, event.x, event.y, passing = false) { tool.down(it, grab) }
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                // a second finger: this is a zoom or a move of the sheet, not a point
                drawStroke.over = true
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
                    val slop = pxToModel(SLOP_DP * density)
                    drawPoint(tool, event.x, event.y, passing = true) { tool.move(it, slop) }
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
                    drawPoint(tool, event.x, event.y, passing = false) {
                        tool.up(it)
                        snapPreview = null
                    }
                }
                drawMultiTouch = false
            }

            MotionEvent.ACTION_CANCEL -> {
                drawStroke.over = true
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
                    textPaint.textSize = max(14f, DrawingText.textSize(prim.height * baseScale * zoom, painter.capRatio))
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
                    measureTold++
                    listener?.onMeasureUpdated(context.getString(R.string.s0010, DrawingUnits.number(point.x), DrawingUnits.number(point.y)))
                } else {
                    measureEnd = point
                    tellMeasurement()
                }
            }

            MeasureMode.ANGLE -> {
                if (anglePoints.size == 3) {
                    anglePoints.clear()
                }
                anglePoints.add(point)
                tellMeasurement()
            }

            MeasureMode.AREA -> {
                areaPoints.add(point)
                tellMeasurement()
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
        return SheetPainter.isHidden(layer, hiddenLayers)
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

    private fun normalizeSweep(start: Double, end: Double): Double = SheetPainter.sweepOf(start, end)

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
        set(value) {
            field = value
            movePartsAt = null
        }
    private var movePartsAt: IntArray? = null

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
     * Where a touch of a move is goes to [then]. The picture is carried by what the eye sees on it, so the point it is
     * taken by is the one under the finger; the second of two taps may be a corner of the drawing that it has to come to.
     */
    private fun movePoint(x: Float, y: Float, passing: Boolean, then: (SnapPreview) -> Unit) {
        val free = moveKind == MoveKind.BACKDROP && (moveTapBase == null || moveDragging)
        snapped(moveStroke, screenToModel(x, y), passing, free, then)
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
        moveStroke.over = true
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
                moveStroke = LiveAnswers.Stroke()
                moveMulti = false
                moveDragging = false
                moveTo = null
                moveDownX = event.x
                moveDownY = event.y
                movePoint(event.x, event.y, passing = false) {
                    snapPreview = it
                    moveDownPoint = it.point
                }
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                // a second finger: a zoom or a move of the sheet, not a carry
                moveStroke.over = true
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
                    if (!moveDragging && travelled > SLOP_DP * density) moveDragging = true
                    if (moveDragging) {
                        movePoint(event.x, event.y, passing = true) { snap ->
                            val from = moveDownPoint ?: return@movePoint
                            moveFrom = from
                            snapPreview = snap
                            moveTo = snap.point
                            listener.onMoveProgress(stepped(snap.point.x - from.x), stepped(snap.point.y - from.y))
                        }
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
                    val dragged = moveDragging
                    movePoint(event.x, event.y, passing = false) { snap ->
                        val first = if (dragged) moveDownPoint else moveTapBase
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
        selected?.shapes?.forEach { strokePickShape(canvas, it, bounds, baseScale) }
        val doc = document
        if (moveParts.isNotEmpty() && doc != null) {
            val place = placeOf(bounds, baseScale)
            val at = movePartsAt ?: numbersOf(doc, moveParts).also { movePartsAt = it }
            for (i in 0 until minOf(at.size, MOST_HALOS)) painter.draw(canvas, doc.entities[at[i]], place)
        }
        canvas.restore()
        accentPaint.strokeWidth = 2f
        accentPaint.color = context.getColor(R.color.entityAccent)
    }

    private val sizer = SheetSizer(context, markPaint) { invalidate() }

    /**
     * What the drawing takes: its objects as they are now, whatever part of them the screen shows and whatever the header
     * of the file said when it was read. Stray objects far away count when the whole is looked at.
     */
    private fun extent(doc: DxfDocument): RectBounds = doc.viewBoundsOverride?.takeIf { !fitAll } ?: doc.entityBounds

    /** Where nothing may be written over: what is [written] on the sheet, and the scale in the corner. */
    private fun boxesOf(written: List<SheetMark>, screen: SheetScreen): List<MarkBox> {
        val corner = scaleCorner?.takeIf { it.visibility == VISIBLE && it.width > 0 }?.let { MarkBox(it.x - x, it.y - y, it.x - x + it.width, it.y - y + it.height) }
        return written.filter { it.text.isNotEmpty() }.map { MarkBox.of(it, screen) } + listOfNotNull(corner)
    }

    /** The sizes along the lines, beside everything else that is written. */
    private fun drawSizes(canvas: Canvas, want: SheetSizer.Want, screen: SheetScreen) {
        val all = sizer.of(want, atOnce = wholeOnce)
        fun draw(s: Stroke) = canvas.drawLine(s.x0, s.y0, s.x1, s.y1, sizePaint)
        sizePaint.strokeWidth = 0.8f * screen.dp
        sizePaint.alpha = 150
        all.forEach { it.feet.forEach(::draw) }
        sizePaint.strokeWidth = 1.2f * screen.dp
        sizePaint.alpha = 255
        all.forEach { s -> draw(s.line); s.ticks.forEach(::draw) }
        drawMarks(canvas, all.map { it.mark }, screen)
    }

    /** The words for [DrawingUnits]. */
    private val say: Say = { id, args -> context.getString(id, *args) }

    /** A length that was measured, in the unit of the drawing and to its thousandth: `2.354 m`. */
    private fun length(v: Double): String = DrawingUnits.length(v, document?.units, say)

    private fun area(v: Double): String = DrawingUnits.area(v, document?.units, say)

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

    private fun drawSnapOverlay(canvas: Canvas, bounds: RectBounds, baseScale: Double, words: Boolean = true) {
        val preview = snapPreview ?: return
        val mapped = mapPoint(preview.point, bounds, baseScale)
        canvas.drawCircle(mapped.first, mapped.second, 11f, snapMarkerPaint)
        canvas.drawLine(mapped.first - 14f, mapped.second, mapped.first + 14f, mapped.second, snapMarkerPaint)
        canvas.drawLine(mapped.first, mapped.second - 14f, mapped.first, mapped.second + 14f, snapMarkerPaint)
        if (!words) return
        textPaint.color = Color.parseColor("#9fe8ff")
        textPaint.textSize = 24f
        canvas.drawText(preview.label, mapped.first + 16f, mapped.second - 12f, textPaint)
    }

    /**
     * Where the core draws [raw] to (`snap_at`) goes to [then], on the screen and not at once ([LiveAnswers]): a point that
     * nothing is near, or a [free] one, stays where it is.
     */
    private fun snapped(stroke: LiveAnswers.Stroke, raw: Point2, passing: Boolean, free: Boolean = false, then: (SnapPreview) -> Unit) =
        snapped(stroke, raw, passing, free, more = { null }) { snap, _ -> then(snap) }

    /** The same; only to points of these [kinds], and to none of the object [own]; [more] is asked of the core with the point that was found. */
    private fun <T> snapped(
        stroke: LiveAnswers.Stroke, raw: Point2, passing: Boolean, free: Boolean = false, kinds: Collection<String>? = null, own: String? = null,
        more: (Point2) -> T?, then: (SnapPreview, T?) -> Unit,
    ) {
        val asked = System.nanoTime()
        val ed = core.takeIf { !free }
        val tolerance = selectionTolerance() * 1.25
        val hidden = hiddenLayers
        answers.ask(stroke, passing, {
            val hit = ed?.snapAt(raw.x, raw.y, tolerance, hidden, kinds)?.getOrNull()?.optJSONObject("snap")
                ?.takeIf { it.optDouble("x").isFinite() && it.optDouble("y").isFinite() && (own == null || it.optString("h") != own) }
            val point = hit?.let { Point2(it.optDouble("x"), it.optDouble("y")) } ?: raw
            Triple(point, hit?.optString("kind"), more(point))
        }) { (point, kind, answer) ->
            if (ed != null) snapTimes.since(asked)
            val label = when (kind) {
                null -> R.string.s0017
                "end" -> R.string.s0018
                "mid" -> R.string.s0019
                "center" -> R.string.snap_center
                "node" -> R.string.snap_node
                "intersection" -> R.string.snap_cross
                else -> R.string.s0020
            }
            then(SnapPreview(point, context.getString(label)), answer)
            invalidate()
        }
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
            is PickShape.Words -> Unit // a picked text is outlined by its box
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

    /** Which state of the measurement was told last: an answer of the core to an earlier one comes too late. */
    private var measureTold = 0

    /**
     * Tells the readout what the measurement is as it stands. The numbers come from the core (`measure_points`); when they
     * cannot be had the reason is told, never a zero that looks like a result. [closed]: the area is that of the
     * points as they are, closed or not.
     */
    private fun tellMeasurement(closed: Boolean = false) {
        val told = ++measureTold
        val (kind, points) = when (measureMode) {
            MeasureMode.NONE -> return
            MeasureMode.DISTANCE -> "distance" to listOf(measureStart ?: return, measureEnd ?: return)
            MeasureMode.ANGLE -> {
                val p = anglePoints.toList()
                if (p.size < 3) {
                    listener?.onMeasureUpdated(
                        when (p.size) {
                            0 -> measureHint(MeasureMode.ANGLE)
                            1 -> context.getString(R.string.s0022, DrawingUnits.number(p[0].x), DrawingUnits.number(p[0].y))
                            else -> context.getString(R.string.s0023)
                        }
                    )
                    return
                }
                "angle" to p
            }
            MeasureMode.AREA -> {
                val p = areaPoints.toList()
                if (p.size < 2 || !(closed || (areaAutoClose && p.size >= 3))) {
                    listener?.onMeasureUpdated(
                        when {
                            p.isEmpty() -> measureHint(MeasureMode.AREA)
                            p.size < 2 -> context.getString(R.string.s0025, p.size)
                            else -> context.getString(R.string.s0026, p.size)
                        }
                    )
                    return
                }
                "area" to p
            }
        }
        val ed = core
        answers.ask(LiveAnswers.Stroke(), passing = false, { ed?.measurePoints(kind, points) }) { answer ->
            if (told != measureTold) return@ask
            val r = answer?.getOrNull()
            listener?.onMeasureUpdated(
                when {
                    r == null -> {
                        val why = answer?.exceptionOrNull()?.let { DrawingEditor.message(it) }?.takeIf { it.isNotBlank() }
                        if (why != null) context.getString(R.string.measure_failed_why, why) else context.getString(R.string.measure_failed)
                    }
                    kind == "distance" -> context.getString(R.string.s0021, length(r.optDouble("distance")))
                    kind == "angle" -> context.getString(R.string.s0024).format(r.optDouble("degrees"))
                    else -> context.getString(R.string.s0027, area(r.optDouble("area")), length(r.optDouble("perimeter")))
                }
            )
        }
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

        override fun onLongPress(e: MotionEvent) {
            val model = screenToModel(e.x, e.y)
            listener?.onCanvasHold(model.x, model.y, selectionTolerance())
        }

        override fun onDoubleTap(e: MotionEvent): Boolean {
            resetViewport()
            invalidate()
            return true
        }
    }
}

/** The sizes of the drawing: their lines and their numbers. */
private const val SIZE_COLOR = 0xffffcf5a.toInt()

/** The halo of the chosen objects, and how many of them get one: more are too much for a frame, and the finger waits. */
private const val CHOSEN_COLOR = 0xb08be9fd.toInt()
private const val MOST_HALOS = 6000

/** What the sheet leaves free round a drawing that is fitted to it. */
private const val RIM = 32.0

/** The kinds of `snap_at` that are points of the drawing, and not the nearest place on some line. */
private val POINTS = listOf("end", "intersection", "mid", "center", "node")

private data class SnapPreview(
    val point: Point2,
    val label: String
)
