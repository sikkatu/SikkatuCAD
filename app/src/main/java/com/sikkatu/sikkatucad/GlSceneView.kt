// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.opengl.GLES20
import android.opengl.GLES30
import android.opengl.GLSurfaceView
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.util.AttributeSet
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.ViewConfiguration
import java.nio.ByteBuffer
import java.nio.ByteOrder
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin
import kotlin.math.tan

/** Where the camera stands: [eye] and [target] in world coordinates, [fovDeg] the vertical field of view. */
class CameraView(val eye: DoubleArray, val target: DoubleArray, val fovDeg: Double)

/**
 * The ghost of the element with image id [id]: where a move, a turn or a copy will put it, drawn translucent over the
 * model before anything is written. The element is turned by [deg] (counter-clockwise seen from above) about the
 * vertical line through ([pivotX], [pivotY]) and shifted by ([dx], [dy], [dz]), all centre-relative metres like the
 * model; [count] copies stand one shift apart (a copy with a count).
 */
class Ghost(
    val id: Int,
    val dx: Double,
    val dy: Double,
    val dz: Double,
    val deg: Double = 0.0,
    val pivotX: Double = 0.0,
    val pivotY: Double = 0.0,
    val count: Int = 1,
)

/**
 * OpenGL ES 3.0 view of a [MeshModel] (phase 4B): orbit / pan / zoom with the fingers, a level and a
 * free cut, the look of each element ([LookTable]), tap-to-select through an id pass, a frame-rate benchmark.
 *
 * Threads: the public methods are called on the UI thread; everything that touches the camera, the
 * model or GL runs on the GL thread (`queueEvent`). Results come back on the UI thread.
 */
class GlSceneView @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) : GLSurfaceView(context, attrs) {

    interface Listener {
        /** A tap: [id] is the image id of the element under the finger, 0 = nothing there. */
        fun onPicked(id: Int)

        /** GL could not be set up or the model could not be uploaded. */
        fun onGlError(message: String)
    }

    class BenchResult(
        val frames: Int,
        val seconds: Double,
        val averageFps: Double,
        /** Frame time that 95 % of the frames beat. */
        val p95Ms: Double,
        val worstMs: Double,
    )

    var listener: Listener? = null

    /** С28: told once on the UI thread when the first frame with a model is on the screen. */
    var onFirstFrame: (() -> Unit)? = null

    /** Told on the UI thread when the scale at the orbit target changes: pixels per metre (the scale corner shows it). */
    var onScale: ((Double) -> Unit)? = null

    /** What the view asks while an element is carried with a finger (see [startMove]); all calls come on the UI thread. */
    interface MoveListener {
        /** Height of the horizontal plane the finger slides the element on (centre-relative, like the model). */
        fun planeZ(): Double

        /** The middle of the element on that plane (centre-relative x, y): a tap puts the middle of the element there. */
        fun centreXY(): DoubleArray

        /** The finger is down and the element is carried by ([dx], [dy]) metres so far. */
        fun onMoveProgress(dx: Double, dy: Double)

        /** Carry the element by ([dx], [dy]) metres: the finger was lifted, or the place was tapped. */
        fun onMoveBy(dx: Double, dy: Double)

        /**
         * A tap on the plane at ([x], [y]) (centre-relative). True: the listener took it as a tap of its own (a corner
         * of a run); false: it is a carry to that point, told through [onMoveBy].
         */
        fun onPlaneTap(x: Double, y: Double): Boolean = false

        /**
         * True: the finger carries the element up and down the vertical line through [centreXY] (the Z axis of the
         * element) instead of along the plane; then [onLiftProgress] and [onLiftBy] are told, and a tap places nothing.
         */
        fun alongZ(): Boolean = false

        /** The finger is down and the element is carried up or down by [dz] metres so far (see [alongZ]); 0: nothing. */
        fun onLiftProgress(dz: Double) {}

        /** Carry the element up or down by [dz] metres: the finger was lifted (see [alongZ]). */
        fun onLiftBy(dz: Double) {}

        /** Up and down cannot be told from the finger: the view looks (nearly) straight down the Z axis. */
        fun onLiftBlocked() {}
    }

    private var mover: MoveListener? = null

    /** Stage C10: taps give points of a horizontal plane (placing a ready element, the points of a route). */
    fun interface PointListener {
        /** The tapped point of the plane, centre-relative like the model. */
        fun onPoint(x: Double, y: Double)
    }

    private var pointer: PointListener? = null
    private var pointerZ = 0.0

    /** Taps give points of the horizontal plane at [zRel] (centre-relative) instead of picking; the camera keeps its gestures. */
    fun startPoints(zRel: Double, l: PointListener) {
        pointer = l
        pointerZ = zRel
    }

    fun stopPoints() {
        pointer = null
    }

    val pointsActive: Boolean get() = pointer != null

    /** The measuring tool of the viewer (see [startAim]); all calls come on the UI thread. */
    interface AimListener {
        /**
         * The point of the model under the finger or the cursor at the pixel ([x], [y]): [point] (centre-relative; null when
         * the finger is not on the model), [corner] true when it was drawn to a corner of the element it is on.
         */
        fun onAim(point: DoubleArray?, corner: Boolean, x: Float, y: Float)

        /** The finger was lifted on [point]: the point is put down. */
        fun onCommit(point: DoubleArray, corner: Boolean)

        /** The aim is gone: a second finger came (it is a gesture of the camera now), or the touch was cancelled. */
        fun onAimEnd()
    }

    private var aimer: AimListener? = null

    /** The model that rays are cast against, the planes beyond which nothing is drawn (so nothing can be hit), and the look. */
    @Volatile private var castModel: MeshModel? = null
    @Volatile private var castCuts: List<CutPlane> = emptyList()
    @Volatile private var castLook: LookTable? = null
    private var aimDown = false
    private var aimMulti = false
    private var aimHover = false
    private var aimThread: HandlerThread? = null
    private var aimHandler: Handler? = null

    /** True: one finger turns the camera while the measuring tool is on (it does not aim then); false: one finger aims. */
    var aimOrbit = false

    /**
     * A finger down or moving aims at the model ([AimListener.onAim]) and the point is put down when it is lifted
     * ([AimListener.onCommit]); two fingers keep the camera (pan and pinch). The rays are cast off the UI thread.
     */
    fun startAim(l: AimListener) {
        aimer = l
        aimDown = false
        aimMulti = false
        aimHover = false
        rays()
    }

    /** The thread that rays are cast on. */
    private fun rays(): Handler = aimHandler ?: HandlerThread("sikkatu-aim").let { t ->
        t.start()
        aimThread = t
        Handler(t.looper).also { aimHandler = it }
    }

    /** A place on the model: the point (centre-relative), where the surface looks there, and the id of what it is of. */
    class Surface(val point: DoubleArray, val normal: DoubleArray, val element: Int)

    private var surfaceAsker: ((Surface?) -> Unit)? = null
    private var surfaceOf: ((Int) -> Boolean)? = null

    /**
     * The next tap asks for the surface under the finger (null: there is none) instead of picking; null: no more. [among]:
     * the ids of the elements that count, pale ones too; what is before them is looked through.
     */
    fun askSurface(among: ((Int) -> Boolean)? = null, done: ((Surface?) -> Unit)?) {
        surfaceOf = among
        surfaceAsker = done
    }

    private fun surfaceAt(x: Float, y: Float, done: (Surface?) -> Unit) {
        val w = width
        val h = height
        val handler = rays()
        val among = surfaceOf
        queueEvent {
            val ray = renderer.camera.ray(x, y, w, h)
            handler.post {
                val m = castModel
                val found = if (ray == null || m == null) null else {
                    val d = doubleArrayOf(ray[3], ray[4], ray[5])
                    castRay(m, doubleArrayOf(ray[0], ray[1], ray[2]), d, among)?.let { Surface(it.point, MeshRay.normal(m, it, d), it.element) }
                }
                main.post { done(found) }
            }
        }
    }

    /** What is under a finger at ([x], [y]), the nearest first, pale things too; [corner]: the ray of the corner of the view, so of its camera. */
    class Under(val x: Float, val y: Float, val corner: DoubleArray, val ids: List<Int>) {
        /** Whether [o] is the same finger again: the camera has not moved, and the place is the same to [within] pixels. */
        fun again(o: Under, within: Float) = corner.contentEquals(o.corner) && Math.hypot((x - o.x).toDouble(), (y - o.y).toDouble()) <= within
    }

    /** Where the last tap that picks was. */
    private var tapped = floatArrayOf(0f, 0f)

    /** Everything under the last tap and close beside it, for a second one at the same place. */
    fun under(done: (Under) -> Unit) {
        val (x, y) = tapped
        val w = width
        val h = height
        val density = resources.displayMetrics.density
        val handler = rays()
        queueEvent {
            val camera = renderer.camera
            val corner = camera.ray(0f, 0f, w, h) ?: return@queueEvent
            val beside = RINGS_DP.flatMap { ring ->
                val r = ring * density
                (0 until 8).map { (r * cos(it * Math.PI / 4)).toFloat() to (r * sin(it * Math.PI / 4)).toFloat() }
            }
            val fan = (listOf(0f to 0f) + beside).mapNotNull { (dx, dy) -> camera.ray(x + dx, y + dy, w, h) }
            handler.post {
                val look = castLook
                val ids = castModel?.let { m -> MeshRay.along(m, fan, castCuts) { look == null || look.shows(it) } }.orEmpty()
                main.post { done(Under(x, y, corner, ids)) }
            }
        }
    }

    private fun castRay(m: MeshModel, o: DoubleArray, d: DoubleArray, among: ((Int) -> Boolean)? = null): MeshRay.Hit? {
        val look = castLook
        return MeshRay.cast(m, o, d, castCuts) { if (among == null) look == null || look.touches(it) else among(it) && (look == null || look.shows(it)) }
    }

    fun stopAim() {
        aimer = null
        aimDown = false
        aimHover = false
        aimHandler?.removeCallbacksAndMessages(null)
    }

    val aimActive: Boolean get() = aimer != null

    /** What is drawn over the model, as pixels for the camera of each frame (UI thread); see [setOverlay]. */
    var onOverlay: ((ScreenOverlay) -> Unit)? = null

    /** The axes of the building that are shown: a measurement takes hold of them. */
    @Volatile var axes: List<GridAxis> = emptyList()

    /** What belongs to the look and is drawn over the model as well: the numbers on the elements, the place of a cut. */
    fun setMarks(items: List<OverlayItem>) {
        queueEvent { renderer.marks = items }
        requestRender()
    }

    /**
     * What a calculation puts over the model (the loads of a house), null takes it away; [flows]: the stripes of its
     * streams run. A tap on a thing of it comes to [Listener.onPicked] as its number with [SceneLayer.PICKED].
     */
    fun setLayer(layer: SceneLayer?, flows: Boolean = false) {
        queueEvent { renderer.layer.set(layer, flows) }
        requestRender()
    }

    /** Items drawn over the model (the points and lines of a measurement, the window with its numbers); empty clears them. */
    fun setOverlay(items: List<OverlayItem>) {
        queueEvent { renderer.overlay = items }
        requestRender()
    }

    override fun onDetachedFromWindow() {
        aimHandler?.removeCallbacksAndMessages(null)
        aimThread?.quitSafely()
        aimThread = null
        aimHandler = null
        super.onDetachedFromWindow()
    }
    private var carryDownX = 0f
    private var carryDownY = 0f
    private var carryDragging = false
    private var carryMulti = false
    private val touchSlop = ViewConfiguration.get(context).scaledTouchSlop

    val isMoving: Boolean get() = mover != null

    /** One finger carries the element (the camera keeps pinch and two-finger pan); a tap puts it down. */
    fun startMove(l: MoveListener) {
        mover = l
        carryDragging = false
        carryMulti = false
    }

    fun stopMove() {
        mover = null
        carryDragging = false
    }

    private val main = Handler(Looper.getMainLooper())
    private val renderer = SceneRenderer()

    init {
        setEGLContextClientVersion(3)
        setEGLConfigChooser(8, 8, 8, 8, 24, 0)
        preserveEGLContextOnPause = true
        setRenderer(renderer)
        renderMode = GLSurfaceView.RENDERMODE_WHEN_DIRTY
    }

    // ---------------------------------------------------------------- UI-thread API

    /**
     * Shows [model] (null clears the view) and frames it. [keepView]: the model is the same one rebuilt after an edit,
     * so the camera stays where it is (it is taken over in world coordinates, the centre of the model may have moved).
     * [look]: what its elements look like; it comes with the model, so that nothing hidden is seen in between.
     */
    fun setModel(model: MeshModel?, keepView: Boolean = false, look: LookTable? = null) {
        castModel = model
        castLook = look
        val space = space()
        queueEvent {
            renderer.look(look)
            renderer.setModel(model, keepView, space)
        }
        requestRender()
    }

    /** The part of the view that no bar and no panel lies over (left, top, right, bottom in pixels), asked when something is framed. */
    var free: (() -> FloatArray)? = null

    /** A view of [w] x [h] pixels and what of it is to be filled. */
    private class Space(val w: Int, val h: Int, val room: FloatArray)

    /** With a little air round it. Null: the view has no size yet. */
    private fun space(): Space? {
        val (w, h) = width to height
        if (w <= 0 || h <= 0) return null
        val whole = floatArrayOf(0f, 0f, w.toFloat(), h.toFloat())
        // hardly anything is free on a narrow screen with a panel: the panel goes, the picture stays
        val r = free?.invoke()?.takeIf { it[2] - it[0] > 0.25f * w && it[3] - it[1] > 0.25f * h } ?: whole
        val air = AIR * min(r[2] - r[0], r[3] - r[1])
        return Space(w, h, floatArrayOf(r[0] + air, r[1] + air, r[2] - air, r[3] - air))
    }

    /** Other colours, other elements hidden: the geometry stays where it is. */
    fun setLook(look: LookTable) {
        castLook = look
        queueEvent { renderer.look(look) }
        requestRender()
    }

    /** Goes near to the box, looking from the same side; what stands round it is seen as well. */
    fun lookAt(lo: FloatArray, hi: FloatArray) {
        val s = space()
        queueEvent {
            if (s == null) {
                renderer.camera.lookAt(lo, hi)
            } else {
                val c = FloatArray(3) { 0.5f * (lo[it] + hi[it]) }
                // a bar 12 m long needs less round it than a socket
                val half = 0.5f * (0..2).maxOf { hi[it] - lo[it] }
                val more = max(0.4f * half, LEAST_ROUND)
                renderer.camera.frame(FloatArray(3) { min(lo[it], c[it]) - more }, FloatArray(3) { max(hi[it], c[it]) + more }, s.w, s.h, s.room)
            }
        }
        requestRender()
    }

    // ---------------------------------------------------------------- walking

    /** One walks through the model: the finger turns the head, a touch of the floor goes there. */
    val walking: Boolean get() = walker != null
    private var walker: Walker? = null
    private var walkPlan: WalkPlan? = null

    /** Where the feet are after every bit of the way (centre-relative), on the UI thread. */
    var onWalk: ((DoubleArray) -> Unit)? = null

    /** There is no way to the place that was touched. */
    var onNoWay: (() -> Unit)? = null

    /** One cannot go on because of what is overhead; it is so high above the feet. */
    var onLow: ((Double) -> Unit)? = null

    /** Begins at the start of [plan], or goes on with it where one stands: the model was made anew. */
    fun walk(plan: WalkPlan) {
        val m = castModel ?: return
        val w = walker?.also { it.world = plan.world } ?: Walker(plan.world, plan.start[0], plan.start[1], plan.start[2], plan.heading)
        walker = w
        walkPlan = plan
        queueEvent { renderer.walk(w, plan, m) }
        requestRender()
    }

    fun stopWalking() {
        val m = castModel
        walker = null
        walkPlan = null
        queueEvent { renderer.stopWalking(m) }
        requestRender()
    }

    /** What the pad under the left thumb or the keys ask for, -1 to 1 each. */
    fun stride(ahead: Float, aside: Float, turning: Float = 0f) {
        val w = walker ?: return
        w.ahead = ahead
        w.aside = aside
        w.turning = turning
        requestRender()
    }

    fun throughWalls(on: Boolean) {
        walker?.through = on
    }

    /**
     * Stands on the floor between two heights, at the nearest place to where one is or to [near], and looks where it is farthest
     * to see; [none]: there is no such floor.
     */
    fun standOn(lo: Double, hi: Double, near: DoubleArray? = null, none: () -> Unit) {
        val w = walker ?: return
        val world = walkPlan?.world ?: return
        val x = near?.get(0) ?: w.x
        val y = near?.get(1) ?: w.y
        val m = castModel ?: return
        rays().post {
            val p = world.Steps().standing(x, y, lo, hi)
            if (p == null) {
                main.post { if (walker === w) none() }
                return@post
            }
            val eye = doubleArrayOf(p[0], p[1], p[2] + WalkWorld.EYE)
            val far = (0 until WAYS_TO_LOOK).maxByOrNull { k ->
                val a = k * 2 * Math.PI / WAYS_TO_LOOK
                min(castRay(m, eye, doubleArrayOf(sin(a), cos(a), 0.0))?.t ?: 0.0, 12.0)
            }!!
            queueEvent { w.put(p, far * 360.0 / WAYS_TO_LOOK) }
            requestRender()
        }
    }

    /** A touch while walking: of a floor, a stair or the ground one goes there, of a door through it; anything else is selected. */
    private fun walkTap(x: Float, y: Float) {
        val w = walker ?: return
        val plan = walkPlan ?: return
        val m = castModel ?: return
        val (vw, vh) = width to height
        val handler = rays()
        val from = doubleArrayOf(w.x, w.y, w.z)
        queueEvent {
            val r = renderer.camera.ray(x, y, vw, vh) ?: return@queueEvent
            handler.post {
                val o = doubleArrayOf(r[0], r[1], r[2])
                val d = doubleArrayOf(r[3], r[4], r[5])
                val hit = castRay(m, o, d)
                val ground = if (!plan.ownGround && d[2] < -1e-6) (plan.world.ground - o[2]) / d[2] else Double.POSITIVE_INFINITY
                val door = hit?.let { h -> plan.doors.firstOrNull { it.first == h.element } }?.second
                val to = when {
                    door != null -> {
                        // a step behind it, on the other side than one is
                        val off = Math.hypot(door[0] - from[0], door[1] - from[1]).coerceAtLeast(1e-6)
                        val p = doubleArrayOf(door[0] + (door[0] - from[0]) / off * BEHIND_DOOR, door[1] + (door[1] - from[1]) / off * BEHIND_DOOR, door[2])
                        p[2] = plan.world.floorAt(p[0], p[1], door[2] + WalkWorld.STEP) ?: door[2]
                        p
                    }
                    hit != null && hit.t < ground -> if (MeshRay.normal(m, hit, d)[2] > 0.7) hit.point else null
                    ground in 0.0..FARTHEST -> doubleArrayOf(o[0] + ground * d[0], o[1] + ground * d[1], plan.world.ground)
                    else -> null
                }
                if (to == null) {
                    main.post { if (walker === w) pick(x, y) }
                    return@post
                }
                val way = plan.world.Steps().way(from, to)
                // one goes as near as one can, and is told
                if (way == null || way.last().let { Math.hypot(it[0] - to[0], it[1] - to[1]) > 0.6 || abs(it[2] - to[2]) > 1.0 }) {
                    main.post { if (walker === w) onNoWay?.invoke() }
                }
                queueEvent { if (way != null) w.follow(way) }
                requestRender()
            }
        }
    }

    /**
     * What is left on the screen after the rest was hidden is brought near when little of it is seen: it lies outside, or it is
     * small. [backAgain] undoes it.
     */
    fun showLeft() {
        val s = space() ?: return
        queueEvent { renderer.showLeft(s) }
        requestRender()
    }

    /** The camera goes back to where it was before [showLeft] moved it. */
    fun backAgain() {
        queueEvent { renderer.backAgain() }
        requestRender()
    }

    /** The camera as it is now, for a viewer that is closed by the system and comes back; [done] runs on the UI thread. */
    fun cameraPose(centre: DoubleArray, done: (CameraPose) -> Unit) {
        queueEvent {
            val pose = renderer.camera.pose(centre)
            post { done(pose) }
        }
    }

    /** Puts the camera back after [setModel] of the model whose centre is [centre]. */
    fun restoreCamera(pose: CameraPose, centre: DoubleArray) {
        queueEvent { renderer.camera.restore(pose, centre) }
        requestRender()
    }

    /** Back to the start view: the bulk of the model (see [MeshModel.fitLo]). */
    /**
     * The camera as it is now, in world coordinates (`centre` of the model added back), the way the Rust `view` takes it.
     * The camera belongs to the GL thread, so it is read there; [done] runs on the UI thread.
     */
    fun cameraWorld(centre: DoubleArray, done: (CameraView) -> Unit) {
        queueEvent {
            val c = renderer.camera
            val eye = c.eye()
            val view = CameraView(
                eye = DoubleArray(3) { eye[it] + centre[it] },
                target = doubleArrayOf(c.targetX + centre[0], c.targetY + centre[1], c.targetZ + centre[2]),
                fovDeg = c.fovDeg
            )
            post { done(view) }
        }
    }

    fun fitView() {
        val s = space()
        queueEvent { renderer.fitTo(false, s) }
        requestRender()
    }

    /** [fitView], unless the place [at] (centre-relative) is on the screen already. */
    fun keepInSight(at: DoubleArray) {
        val (w, h) = width to height
        val s = space()
        queueEvent {
            val p = renderer.camera.project(at[0], at[1], at[2], w, h)
            if (p == null || p[0] !in 0.0..w.toDouble() || p[1] !in 0.0..h.toDouble()) renderer.fitTo(false, s)
        }
        requestRender()
    }

    /** The whole model, far-away stray geometry included. Only differs from [fitView] if [MeshModel.hasOutliers]. */
    fun fitAll() {
        val s = space()
        queueEvent { renderer.fitTo(true, s) }
        requestRender()
    }

    /** C14.2: the layers of walls for the cut ([SectionBands.pack]); `null` takes them away. */
    fun setBands(b: SectionBands.Packed?) {
        queueEvent { renderer.pendingBands = b ?: EMPTY_BANDS }
        requestRender()
    }

    /** At most two planes (centre-relative) that cut the model; what lies beyond any of them is not drawn. */
    fun setCuts(planes: List<CutPlane>) {
        castCuts = planes
        queueEvent { renderer.cuts = planes }
        requestRender()
    }

    /**
     * The ghost of what is not in the model yet ([shapes]: the box of an element being placed, the pieces of a run being
     * drawn), in the same colour as [setGhost]; null hides it.
     */
    fun setPreview(shapes: PreviewShapes?) {
        val tri = shapes?.triangles
        val lin = shapes?.edges
        queueEvent { renderer.setPreview(tri, lin) }
        requestRender()
    }

    // C12.9: markers at the free ports of the selected element; a tap near one is told to [markerTap], not picked
    private var markerPoints: List<DoubleArray> = emptyList()
    private var markerTap: ((Int) -> Unit)? = null

    /**
     * Markers drawn like the preview ([shapes]) at [points] (centre-relative); a tap within 32 dp of one calls [onTap]
     * with its index instead of picking. Empty [points] hide them.
     */
    fun setMarkers(points: List<DoubleArray>, shapes: PreviewShapes?, onTap: ((Int) -> Unit)?) {
        markerPoints = points
        markerTap = if (points.isEmpty()) null else onTap
        val tri = shapes?.triangles
        val lin = shapes?.edges
        queueEvent { renderer.setMarkers(if (points.isEmpty()) null else tri, if (points.isEmpty()) null else lin) }
        requestRender()
    }

    /** The marker near the pixel, asked on the GL thread (the camera lives there); [done] runs on the UI thread. */
    private fun markerAt(xPx: Float, yPx: Float, done: (Int) -> Unit) {
        val pts = markerPoints
        val w = width
        val h = height
        val reach = 32f * resources.displayMetrics.density
        queueEvent {
            var best = -1
            var bestD = reach.toDouble()
            for ((i, p) in pts.withIndex()) {
                val q = renderer.camera.project(p[0], p[1], p[2], w, h) ?: continue
                val d = hypot(q[0] - xPx, q[1] - yPx)
                if (d < bestD) {
                    bestD = d
                    best = i
                }
            }
            post { done(best) }
        }
    }

    private var pins: List<OverlayItem.Pin> = emptyList()
    private var pinTap: ((String) -> Unit)? = null
    private val pinShape = PinPainter(resources.displayMetrics.density)

    /** A tap is for what is under a pin: an element is being asked for. */
    var throughPins = false

    /** The pins of the notes: seen through everything, whatever else is over the model. A tap on one tells its guid to [onTap]. */
    fun setPins(items: List<OverlayItem.Pin>, onTap: (String) -> Unit) {
        pins = items
        pinTap = onTap
        queueEvent { renderer.pins = items }
        requestRender()
    }

    /** The pin under the pixel, the one drawn last first; like [markerAt]. */
    private fun pinAt(xPx: Float, yPx: Float, done: (OverlayItem.Pin?) -> Unit) {
        val all = pins
        if (throughPins || all.isEmpty()) return done(null)
        val (w, h) = width to height
        queueEvent {
            val hit = all.lastOrNull { p -> renderer.camera.project(p.at[0], p.at[1], p.at[2], w, h)?.let { pinShape.isUnder(xPx, yPx, it[0].toFloat(), it[1].toFloat()) } == true }
            post { done(hit) }
        }
    }

    /** Shows [ghost] over the model (null hides it). */
    fun setGhost(ghost: Ghost?) {
        queueEvent { renderer.ghost = ghost }
        requestRender()
    }

    /** Highlights the element with image id [id] (0 = none). */
    /** [through]: the element shows through what stands before it, for one who has not touched it but found it in a list. */
    fun setSelected(id: Int, through: Boolean = false) {
        queueEvent {
            renderer.selectedId = id
            renderer.through = through
        }
        requestRender()
    }

    /** Asks which element is under the pixel; the answer comes through [Listener.onPicked]. */
    fun pick(xPx: Float, yPx: Float) {
        queueEvent { renderer.pendingPick = floatArrayOf(xPx, yPx) }
        requestRender()
    }

    /** Orbits at 60 degrees per second for [durationMs], drawing continuously, and reports the frame rate. */
    fun runBenchmark(durationMs: Long, done: (BenchResult) -> Unit) {
        queueEvent { renderer.startBenchmark(durationMs, done) }
        requestRender()
    }

    // ---------------------------------------------------------------- touch

    private val scale = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(detector: ScaleGestureDetector): Boolean {
            if (walking) return true
            val f = detector.scaleFactor
            queueEvent { renderer.camera.zoomBy(f) }
            requestRender()
            return true
        }
    })

    private val gestures = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent): Boolean = true

        override fun onScroll(e1: MotionEvent?, e2: MotionEvent, distanceX: Float, distanceY: Float): Boolean {
            val dx = -distanceX
            val dy = -distanceY
            val h = height
            walker?.let { w ->
                // what is seen goes with the finger
                queueEvent {
                    val k = renderer.camera.fovDeg / max(h, 1) * TURN_GAIN
                    w.look(-dx * k, dy * k)
                }
                requestRender()
                return true
            }
            if (e2.pointerCount >= 2) {
                queueEvent { renderer.camera.panByPixels(dx, dy, h) }
            } else if (!scale.isInProgress && mover == null && (aimer == null || aimOrbit)) {
                queueEvent { renderer.camera.orbitByPixels(dx, dy) }
            }
            requestRender()
            return true
        }

        override fun onSingleTapUp(e: MotionEvent): Boolean {
            val l = mover
            val pl = pointer
            val asker = surfaceAsker
            if (asker != null) {
                surfaceAt(e.x, e.y) { if (surfaceAsker === asker) asker(it) }
            } else if (pl != null) {
                pointAt(pl, e.x, e.y)
            } else if (l != null) {
                placeAt(l, e.x, e.y)
            } else if (aimer != null) {
                // while measuring, a tap puts a point down when it is released (see [aim]); nothing is picked
            } else {
                val x = e.x
                val y = e.y
                tapped = floatArrayOf(x, y)
                if (walking) {
                    walkTap(x, y)
                    return true
                }
                val rest = { pinAt(x, y) { p -> if (p != null) pinTap?.invoke(p.guid) else pick(x, y) } }
                if (markerTap == null) rest() else markerAt(x, y) { i -> if (i >= 0) markerTap?.invoke(i) else rest() }
            }
            return true
        }

        override fun onDoubleTap(e: MotionEvent): Boolean {
            if (aimer == null && !walking) fitView() // two quick points of a measurement are no "fit"
            return true
        }
    })

    override fun onTouchEvent(event: MotionEvent): Boolean {
        scale.onTouchEvent(event)
        gestures.onTouchEvent(event)
        mover?.let { carry(it, event) }
        aimer?.let { if (!aimOrbit) aim(it, event) }
        return true
    }

    /** A cursor over the view aims too (no button down); the click that follows puts the point down like a finger. */
    override fun onGenericMotionEvent(event: MotionEvent): Boolean {
        val l = aimer
        if (l != null && !aimOrbit) {
            when (event.actionMasked) {
                MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE -> {
                    aimHover = true
                    aimAt(l, event.x, event.y, commit = false)
                    return true
                }

                MotionEvent.ACTION_HOVER_EXIT -> {
                    aimHover = false
                    l.onAim(null, false, event.x, event.y)
                    return true
                }
            }
        }
        return super.onGenericMotionEvent(event)
    }

    /** One finger aims: down and moving show the point under it, lifting puts it down; a second finger hands over to the camera. */
    private fun aim(l: AimListener, e: MotionEvent) {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                aimDown = true
                aimMulti = false
                aimAt(l, e.x, e.y, commit = false)
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                aimMulti = true
                if (aimDown) {
                    aimDown = false
                    l.onAimEnd()
                }
            }

            MotionEvent.ACTION_MOVE -> if (aimDown && !aimMulti && e.pointerCount == 1) aimAt(l, e.x, e.y, commit = false)

            MotionEvent.ACTION_UP -> {
                if (aimDown && !aimMulti) {
                    aimDown = false
                    aimAt(l, e.x, e.y, commit = true)
                }
                aimDown = false
                aimMulti = false
            }

            MotionEvent.ACTION_CANCEL -> {
                aimDown = false
                aimMulti = false
                aimHandler?.removeCallbacksAndMessages(AIM_TOKEN)
                l.onAimEnd()
            }
        }
    }

    /**
     * The ray through the pixel is made on the GL thread (the camera is there) and cast against the model on the aim thread;
     * of several moves that wait only the last one is worked on. [commit]: put the point down when it is found.
     */
    private fun aimAt(l: AimListener, x: Float, y: Float, commit: Boolean) {
        val w = width
        val h = height
        queueEvent {
            val cam = renderer.camera
            val ray = cam.ray(x, y, w, h)
            // the size of a pixel one metre from the eye: it grows with the distance (read here, the camera is not shared)
            val pixelPerMetre = cam.pixelSizeAt(1.0, h)
            val handler = aimHandler ?: return@queueEvent
            val work = Runnable {
                val m = castModel
                var point: DoubleArray? = null
                var corner = false
                if (ray != null && m != null && !m.isEmpty) {
                    val hit = castRay(m, doubleArrayOf(ray[0], ray[1], ray[2]), doubleArrayOf(ray[3], ray[4], ray[5]))
                    if (hit != null) {
                        val p = MeshRay.snap(m, hit, pixelPerMetre * hit.t * SNAP_PX)
                        val axis = if (MeshRay.isCorner(hit, p)) null else GridAxes.snap(axes, p, pixelPerMetre * hit.t * SNAP_PX)
                        point = axis ?: p
                        corner = axis != null || MeshRay.isCorner(hit, p)
                    }
                }
                main.post {
                    if (aimer !== l) return@post
                    if (commit) {
                        if (point != null) l.onCommit(point, corner) else l.onAim(null, false, x, y)
                    } else if (aimDown || aimHover) {
                        l.onAim(point, corner, x, y)
                    }
                }
            }
            if (commit) {
                handler.post(work)
            } else {
                handler.removeCallbacksAndMessages(AIM_TOKEN)
                handler.postAtTime(work, AIM_TOKEN, SystemClock.uptimeMillis())
            }
        }
    }

    /** The shift on the plane between the pixel ([x0], [y0]) and the pixel ([x], [y]), found on the GL thread (the camera is there). */
    private fun shiftBetween(x0: Float, y0: Float, x: Float, y: Float, z: Double, done: (Double, Double) -> Unit) {
        val w = width
        val h = height
        queueEvent {
            val cam = renderer.camera
            val a = cam.hitHorizontalPlane(x0, y0, w, h, z)
            val b = cam.hitHorizontalPlane(x, y, w, h, z)
            if (a != null && b != null) {
                val dx = b[0] - a[0]
                val dy = b[1] - a[1]
                main.post { done(dx, dy) }
            }
        }
    }

    /**
     * The rise along the vertical line through ([ax], [ay]) between the pixel ([x0], [y0]) and the pixel ([x], [y]):
     * the points of that line nearest to the two rays, found on the GL thread. Null when the view looks along the line.
     */
    private fun liftBetween(x0: Float, y0: Float, x: Float, y: Float, ax: Double, ay: Double, done: (Double?) -> Unit) {
        val w = width
        val h = height
        queueEvent {
            val cam = renderer.camera
            val a = cam.heightOnVertical(x0, y0, w, h, ax, ay)
            val b = cam.heightOnVertical(x, y, w, h, ax, ay)
            val dz = if (a != null && b != null) b - a else null
            main.post { done(dz) }
        }
    }

    /** The finger is lifted or a second finger came: the carry so far is no more, along the plane and up and down. */
    private fun carryReset(l: MoveListener) {
        l.onMoveProgress(0.0, 0.0)
        if (l.alongZ()) l.onLiftProgress(0.0)
    }

    private fun carry(l: MoveListener, e: MotionEvent) {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                carryDownX = e.x
                carryDownY = e.y
                carryDragging = false
                carryMulti = false
            }

            MotionEvent.ACTION_POINTER_DOWN -> {
                carryMulti = true
                if (carryDragging) {
                    carryDragging = false
                    carryReset(l)
                }
            }

            MotionEvent.ACTION_MOVE -> {
                if (carryMulti || e.pointerCount > 1) return
                if (!carryDragging && hypot(e.x - carryDownX, e.y - carryDownY) > touchSlop) carryDragging = true
                if (carryDragging) {
                    if (l.alongZ()) {
                        val c = l.centreXY()
                        liftBetween(carryDownX, carryDownY, e.x, e.y, c[0], c[1]) { dz ->
                            if (mover === l && carryDragging) {
                                if (dz != null) l.onLiftProgress(dz) else l.onLiftBlocked()
                            }
                        }
                    } else {
                        shiftBetween(carryDownX, carryDownY, e.x, e.y, l.planeZ()) { dx, dy ->
                            if (mover === l && carryDragging) l.onMoveProgress(dx, dy)
                        }
                    }
                }
            }

            MotionEvent.ACTION_UP -> {
                if (carryDragging && !carryMulti) {
                    carryDragging = false
                    if (l.alongZ()) {
                        val c = l.centreXY()
                        liftBetween(carryDownX, carryDownY, e.x, e.y, c[0], c[1]) { dz ->
                            if (mover === l) {
                                if (dz != null) l.onLiftBy(dz) else l.onLiftProgress(0.0)
                            }
                        }
                    } else {
                        shiftBetween(carryDownX, carryDownY, e.x, e.y, l.planeZ()) { dx, dy ->
                            if (mover === l) l.onMoveBy(dx, dy)
                        }
                    }
                }
                carryMulti = false
            }

            MotionEvent.ACTION_CANCEL -> {
                carryDragging = false
                carryMulti = false
                carryReset(l)
            }
        }
    }

    /** A tap while points are asked for: the tapped point of the plane goes to the listener. */
    private fun pointAt(l: PointListener, x: Float, y: Float) {
        val z = pointerZ
        val w = width
        val h = height
        queueEvent {
            val hit = renderer.camera.hitHorizontalPlane(x, y, w, h, z)
            if (hit != null) {
                main.post { if (pointer === l) l.onPoint(hit[0], hit[1]) }
            }
        }
    }

    /** A tap while an element is carried: its middle goes to the tapped point of the plane. */
    private fun placeAt(l: MoveListener, x: Float, y: Float) {
        if (l.alongZ()) return // up and down is carried with the finger: a tap has no place on the vertical line
        val z = l.planeZ()
        val c = l.centreXY()
        val w = width
        val h = height
        queueEvent {
            val hit = renderer.camera.hitHorizontalPlane(x, y, w, h, z)
            if (hit != null) {
                main.post {
                    if (mover === l && !l.onPlaneTap(hit[0], hit[1])) l.onMoveBy(hit[0] - c[0], hit[1] - c[1])
                }
            }
        }
    }

    // ---------------------------------------------------------------- GL thread

    private inner class SceneRenderer : GLSurfaceView.Renderer {
        val camera = OrbitCamera()
        var cuts: List<CutPlane> = emptyList()
        private val cutValues = FloatArray(MAX_CUTS * 4)

        val layer = LayerPainter()

        /** What the elements look like, and the same as a texture. */
        private var look: LookTable? = null
        private var lookDirty = false
        private var lookTex = 0
        /** C14.2: bands to upload on the GL thread; [EMPTY_BANDS] takes them away. */
        var pendingBands: SectionBands.Packed? = null
        private var bandTex = 0
        private var lastBands: SectionBands.Packed? = null
        private var bandsOn = false
        private var uBands = -1
        private var uBandsOn = -1
        private var uBandPer = -1
        private var uEye = -1
        private val invView = FloatArray(16)
        var selectedId = 0
        var through = false
        var pendingPick: FloatArray? = null
        var ghost: Ghost? = null

        /** What is drawn over the model (set on the GL thread); [overlayShown]: the view still shows something of it. */
        var overlay: List<OverlayItem> = emptyList()
        var marks: List<OverlayItem> = emptyList()
        var pins: List<OverlayItem> = emptyList()
        private var overlayShown = false

        private var model: MeshModel? = null
        private var needsUpload = false
        private var width = 1
        private var height = 1

        private var program = 0
        private var uView = -1
        private var uProj = -1
        private var uMode = -1
        private var uCuts = -1
        private var uCutCount = -1
        private var uLook = -1
        private var uLookOn = -1
        private var uSun = -1
        private var uSky = -1
        private var uApart = -1
        private var uFloors = -1
        private var uFloorCount = -1
        private var uPass = -1
        private var uSelected = -1
        private var uSelColor = -1
        private var uGhost = -1
        private var uOffset = -1
        private var uRot = -1
        private var uPivot = -1
        private var uGhostColor = -1
        private var uPixel = -1

        /** Bars are drawn with four samples to a pixel: thin lines without steps. */
        private val smooth = SmoothTarget()

        // 0 = triangles, 1 = lines, 2 / 3 = preview triangles / lines, 4 / 5 = marker triangles / lines
        private val vaos = IntArray(7)
        // vertex, index, line vertex, preview triangle and line vertex, marker triangle and line vertex, the ground
        private val buffers = IntArray(8)
        private var markerTris: FloatArray? = null
        private var markerLines: FloatArray? = null
        private var markerDirty = false
        private var markerTriCount = 0
        private var markerLineCount = 0
        private var previewTris: FloatArray? = null
        private var previewLines: FloatArray? = null
        private var previewDirty = false
        private var previewTriCount = 0
        private var previewLineCount = 0
        private var uploadedIndexCount = 0
        private var uploadedLineCount = 0
        private var uploadedOpaque = 0

        private val view = FloatArray(16)
        private val proj = FloatArray(16)
        private val eye = DoubleArray(3)

        private var bench: Bench? = null

        private inner class Bench(val durationMs: Long, val done: (BenchResult) -> Unit) {
            val startNs = System.nanoTime()
            var lastNs = 0L
            val frameMs = ArrayList<Float>()
            val saveAz = camera.azimuthDeg
            val saveEl = camera.elevationDeg
        }

        fun setModel(m: MeshModel?, keepView: Boolean, space: Space?) {
            val old = model
            // An empty model on the screen keeps its camera as well: the first element stays where the tap put it,
            // instead of the view jumping onto that one small element.
            val pose = if (keepView && old != null && m != null && !m.isEmpty) camera.pose(old.centre) else null
            model = m
            ghost = null
            needsUpload = true
            // the bands belong to the ids of the old model; the new ones follow from the core
            bandsOn = false
            lastBands = null
            if (m != null && !m.isEmpty) frame(m.fitLo, m.fitHi, space) else frame(EMPTY_LO, EMPTY_HI, space)
            if (pose != null && m != null) camera.restore(pose, m.centre) else before = null
            selectedId = 0
        }

        fun look(l: LookTable?) {
            look = l
            lookDirty = true
        }

        /** GL thread. [all]: frame the full bounding box, otherwise what is shown, or the box of the bulk of the model. */
        fun fitTo(all: Boolean, space: Space?) {
            val m = model
            before = null
            when {
                m == null || m.isEmpty -> frame(EMPTY_LO, EMPTY_HI, space)
                all -> frame(m.lo, m.hi, space)
                else -> shownBox(m).let { (lo, hi) -> frame(lo, hi, space) }
            }
        }

        // ---- walking

        private inner class Walk(val who: Walker, val plan: WalkPlan, val pose: CameraPose, val centre: DoubleArray) {
            var last = 0L
            var open: Set<Int> = emptySet()
            var told: DoubleArray? = null
            var low = false
        }

        private var walk: Walk? = null
        private var groundDirty = false

        fun walk(w: Walker, plan: WalkPlan, m: MeshModel) {
            val old = walk
            // the centre of a model that was made anew may have moved
            if (old != null) w.put(DoubleArray(3) { k -> doubleArrayOf(w.x, w.y, w.z)[k] + old.centre[k] - m.centre[k] })
            walk = Walk(w, plan, old?.pose ?: camera.pose(m.centre), m.centre)
            groundDirty = true
            lookDirty = true
        }

        fun stopWalking(m: MeshModel?) {
            val w = walk ?: return
            walk = null
            lookDirty = true
            camera.stopWalking()
            if (m != null) camera.restore(w.pose, m.centre)
        }

        /** The next bit of the way; true: another picture has to follow. */
        private fun stepWalk(w: Walk): Boolean {
            val now = System.nanoTime()
            val moves = w.who.step(if (w.last == 0L) 1 / 60.0 else (now - w.last) / 1e9)
            w.last = if (moves) now else 0L
            camera.stand(w.who.eye, w.who.heading, w.who.pitch, if (width > height) FOV_WIDE else FOV_HIGH)
            val open = w.plan.open(w.who.x, w.who.y, w.who.z)
            if (open != w.open) {
                w.open = open
                lookDirty = true
            }
            val low = w.who.low
            if (low != null && !w.low) main.post { onLow?.invoke(low) }
            w.low = low != null
            val at = doubleArrayOf(w.who.x, w.who.y, w.who.z)
            if (w.told?.let { Math.hypot(it[0] - at[0], it[1] - at[1]) > 0.1 || abs(it[2] - at[2]) > 0.1 } != false) {
                w.told = at
                main.post { onWalk?.invoke(at) }
            }
            return moves
        }

        private fun drawGround(plan: WalkPlan) {
            if (plan.ownGround) return
            if (groundDirty) {
                groundDirty = false
                val z = plan.world.ground.toFloat()
                val r = GROUND_REACH
                uploadXyz(floatArrayOf(-r, -r, z, r, -r, z, r, r, z, -r, -r, z, r, r, z, -r, r, z), vaos[6], buffers[7])
            }
            GLES20.glUniform1i(uMode, 5)
            val floors = plan.world.floors.take(MOST_FLOORS)
            GLES20.glUniform1i(uFloorCount, floors.size)
            if (floors.isNotEmpty()) GLES20.glUniform4fv(uFloors, floors.size, FloatArray(floors.size * 4) { floors[it / 4][it % 4] }, 0)
            GLES30.glBindVertexArray(vaos[6])
            GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, 6)
        }

        private fun shownBox(m: MeshModel) = look?.box?.takeIf { !m.hasOutliers } ?: (m.fitLo to m.fitHi)

        /** The start view of the box, as near as the room allows. */
        private fun frame(lo: FloatArray, hi: FloatArray, space: Space?) {
            camera.fitBox(lo, hi)
            space?.let { camera.frame(lo, hi, it.w, it.h, it.room) }
        }

        /** Where the camera stood, and of which model, before [showLeft] took it away. */
        private var before: Pair<CameraPose, MeshModel>? = null

        fun showLeft(s: Space) {
            val m = model?.takeIf { !it.isEmpty } ?: return
            val (lo, hi) = shownBox(m)
            if (camera.sees(lo, hi, s.w, s.h, s.room, WELL)) return
            if (before?.second !== m) before = camera.pose(m.centre) to m
            camera.frame(lo, hi, s.w, s.h, s.room)
        }

        fun backAgain() {
            val (pose, m) = before ?: return
            before = null
            if (model === m) camera.restore(pose, m.centre)
        }

        override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
            program = 0
            layer.forget()
            try {
                program = buildProgram(readRaw(R.raw.viewer3d_vert), readRaw(R.raw.viewer3d_frag))
            } catch (e: RuntimeException) {
                fail(e.message ?: "shader")
                return
            }
            uView = GLES20.glGetUniformLocation(program, "uView")
            uProj = GLES20.glGetUniformLocation(program, "uProj")
            uMode = GLES20.glGetUniformLocation(program, "uMode")
            uCuts = GLES20.glGetUniformLocation(program, "uCuts")
            uCutCount = GLES20.glGetUniformLocation(program, "uCutCount")
            uLook = GLES20.glGetUniformLocation(program, "uLook")
            uLookOn = GLES20.glGetUniformLocation(program, "uLookOn")
            uSun = GLES20.glGetUniformLocation(program, "uSun")
            uApart = GLES20.glGetUniformLocation(program, "uApart")
            uSky = GLES20.glGetUniformLocation(program, "uSky")
            uFloors = GLES20.glGetUniformLocation(program, "uFloors")
            uFloorCount = GLES20.glGetUniformLocation(program, "uFloorCount")
            groundDirty = true
            uPass = GLES20.glGetUniformLocation(program, "uPass")
            lookTex = 0
            lookDirty = true
            uBands = GLES20.glGetUniformLocation(program, "uBands")
            uBandsOn = GLES20.glGetUniformLocation(program, "uBandsOn")
            uBandPer = GLES20.glGetUniformLocation(program, "uBandPer")
            uEye = GLES20.glGetUniformLocation(program, "uEye")
            bandTex = 0
            // a new context has no textures: the last bands go up again
            bandsOn = false
            if (pendingBands == null) pendingBands = lastBands
            uSelected = GLES20.glGetUniformLocation(program, "uSelected")
            uSelColor = GLES20.glGetUniformLocation(program, "uSelColor")
            uGhost = GLES20.glGetUniformLocation(program, "uGhost")
            uOffset = GLES20.glGetUniformLocation(program, "uOffset")
            uRot = GLES20.glGetUniformLocation(program, "uRot")
            uPivot = GLES20.glGetUniformLocation(program, "uPivot")
            uGhostColor = GLES20.glGetUniformLocation(program, "uGhostColor")
            uPixel = GLES20.glGetUniformLocation(program, "uPixel")
            smooth.forget()
            GLES30.glGenVertexArrays(vaos.size, vaos, 0)
            GLES20.glGenBuffers(buffers.size, buffers, 0)
            needsUpload = true // a new context: everything has to be uploaded again
            previewDirty = true
            markerDirty = true
        }

        override fun onSurfaceChanged(gl: GL10?, w: Int, h: Int) {
            width = max(w, 1)
            height = max(h, 1)
            GLES20.glViewport(0, 0, width, height)
        }

        private fun drawPicture() {
            (if (walk == null) BG else SKY).let { GLES20.glClearColor(it[0], it[1], it[2], 1f) }
            GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT or GLES20.GL_DEPTH_BUFFER_BIT)
            drawScene(0)
        }

        override fun onDrawFrame(gl: GL10?) {
            if (program == 0) {
                GLES20.glClearColor(BG[0], BG[1], BG[2], 1f)
                GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT)
                return
            }
            if (needsUpload) upload()
            pendingBands?.let { b ->
                pendingBands = null
                uploadBands(b)
            }
            if (lookDirty) uploadLook()
            if (previewDirty) uploadPreview()
            if (markerDirty) {
                markerDirty = false
                markerTriCount = uploadXyz(markerTris, vaos[4], buffers[5])
                markerLineCount = uploadXyz(markerLines, vaos[5], buffers[6])
            }
            stepBenchmark()
            val goesOn = walk?.let(::stepWalk) == true
            if (lookDirty) uploadLook()
            camera.viewMatrix(view)
            camera.projectionMatrix(width.toFloat() / height, proj)

            pendingPick?.let { p ->
                pendingPick = null
                val id = idAt(p[0], p[1])
                main.post { listener?.onPicked(id) }
            }

            GLES20.glViewport(0, 0, width, height)
            val finely = (walk != null || model?.hasBars == true && look?.bars == true) && smooth.begin(width, height)
            drawPicture()
            if (finely && !smooth.show()) drawPicture()
            reportScale()
            projectOverlay()
            if (goesOn) requestRender()
            if (layer.flows) {
                main.removeCallbacks(nextFrame) // frames drawn for a finger ask for no more than one next
                main.postDelayed(nextFrame, LayerPainter.FRAME_MS)
            }
            // С28: the first frame that shows a model, told once (the time to the first frame of the FPS test)
            if (!firstFrameTold && model?.isEmpty == false) {
                firstFrameTold = true
                main.post { onFirstFrame?.invoke() }
            }
        }

        private var firstFrameTold = false

        private val nextFrame = Runnable { requestRender() }

        /** The overlay as pixels for the camera of this frame, to the view that draws it (it follows every orbit and zoom). */
        private fun projectOverlay() {
            val items = marks + overlay + pins
            if (items.isEmpty() && !overlayShown) return
            val shot = OverlayProjector.project(items, camera, width, height)
            overlayShown = !shot.isEmpty
            main.post { onOverlay?.invoke(shot) }
        }

        private var lastScalePx = -1.0

        /** Pixels per metre at the orbit target, told to the UI when it changes. */
        private fun reportScale() {
            val c = camera
            val px = height / (2.0 * c.distance * tan(Math.toRadians(c.fovDeg) * 0.5))
            if (px.isFinite() && px > 0.0 && abs(px - lastScalePx) > px * 1e-4) {
                lastScalePx = px
                main.post { onScale?.invoke(px) }
            }
        }

        // ---- upload

        private fun upload() {
            needsUpload = false
            val m = model
            uploadedIndexCount = 0
            uploadedLineCount = 0
            uploadedOpaque = 0
            if (m == null || m.isEmpty) return
            GLES30.glBindVertexArray(vaos[0])
            GLES20.glBindBuffer(GLES20.GL_ARRAY_BUFFER, buffers[0])
            m.vertexData.position(0)
            GLES20.glBufferData(GLES20.GL_ARRAY_BUFFER, m.vertexCount * MeshModel.STRIDE, m.vertexData, GLES20.GL_STATIC_DRAW)
            setAttributes()
            GLES20.glBindBuffer(GLES20.GL_ELEMENT_ARRAY_BUFFER, buffers[1])
            m.indexData.position(0)
            GLES20.glBufferData(GLES20.GL_ELEMENT_ARRAY_BUFFER, m.indexCount * 4, m.indexData, GLES20.GL_STATIC_DRAW)

            GLES30.glBindVertexArray(vaos[1])
            GLES20.glBindBuffer(GLES20.GL_ARRAY_BUFFER, buffers[2])
            m.lineData.position(0)
            GLES20.glBufferData(GLES20.GL_ARRAY_BUFFER, m.lineVertexCount * MeshModel.STRIDE, m.lineData, GLES20.GL_STATIC_DRAW)
            setAttributes()
            GLES30.glBindVertexArray(0)

            uploadedIndexCount = m.indexCount
            uploadedLineCount = m.lineVertexCount
            uploadedOpaque = m.opaqueIndexCount
            val err = GLES20.glGetError()
            if (err != GLES20.GL_NO_ERROR) {
                uploadedIndexCount = 0
                uploadedLineCount = 0
                fail("GL error 0x" + Integer.toHexString(err) + " while uploading the model")
            }
        }

        fun setPreview(tri: FloatArray?, lin: FloatArray?) {
            previewTris = tri
            previewLines = lin
            previewDirty = true
        }

        fun setMarkers(tri: FloatArray?, lin: FloatArray?) {
            markerTris = tri
            markerLines = lin
            markerDirty = true
        }

        /** The preview in the vertex layout of the model ([MeshModel.STRIDE]), with the id of the preview. */
        private fun uploadPreview() {
            previewDirty = false
            previewTriCount = uploadXyz(previewTris, vaos[2], buffers[3])
            previewLineCount = uploadXyz(previewLines, vaos[3], buffers[4])
        }

        private fun uploadXyz(xyz: FloatArray?, vao: Int, buffer: Int): Int {
            val n = (xyz?.size ?: 0) / 3
            if (xyz == null || n == 0) return 0
            val b = ByteBuffer.allocateDirect(n * MeshModel.STRIDE).order(ByteOrder.LITTLE_ENDIAN)
            for (i in 0 until n) {
                b.putFloat(xyz[i * 3]).putFloat(xyz[i * 3 + 1]).putFloat(xyz[i * 3 + 2])
                b.putInt(PREVIEW_ID)
                b.put(0x38.toByte()).put(0xBD.toByte()).put(0xF8.toByte()).put(0xFF.toByte())
                b.putInt(0)
            }
            b.position(0)
            GLES30.glBindVertexArray(vao)
            GLES20.glBindBuffer(GLES20.GL_ARRAY_BUFFER, buffer)
            GLES20.glBufferData(GLES20.GL_ARRAY_BUFFER, n * MeshModel.STRIDE, b, GLES20.GL_DYNAMIC_DRAW)
            setAttributes()
            GLES30.glBindVertexArray(0)
            return n
        }

        /** The preview and the markers of free ports. */
        private fun drawPreview() {
            drawLayer(vaos[2], vaos[3], previewTriCount, previewLineCount)
            drawLayer(vaos[4], vaos[5], markerTriCount, markerLineCount)
        }

        /** A layer of what is not in the model: the same two passes as the ghost of an element, nothing turned or shifted. */
        private fun drawLayer(triVao: Int, lineVao: Int, previewTriCount: Int, previewLineCount: Int) {
            if (previewTriCount == 0 && previewLineCount == 0) return
            GLES30.glUniform1ui(uGhost, PREVIEW_ID)
            GLES20.glUniform2f(uRot, 1f, 0f)
            GLES20.glUniform2f(uPivot, 0f, 0f)
            GLES20.glUniform3f(uOffset, 0f, 0f, 0f)
            GLES20.glEnable(GLES20.GL_BLEND)
            GLES20.glBlendFunc(GLES20.GL_SRC_ALPHA, GLES20.GL_ONE_MINUS_SRC_ALPHA)
            GLES20.glDepthMask(false)
            for ((depth, alpha) in GHOST_PASSES) {
                if (depth) GLES20.glEnable(GLES20.GL_DEPTH_TEST) else GLES20.glDisable(GLES20.GL_DEPTH_TEST)
                GLES20.glUniform4f(uGhostColor, GHOST[0], GHOST[1], GHOST[2], alpha)
                if (previewTriCount > 0) {
                    GLES20.glUniform1i(uMode, 3)
                    GLES30.glBindVertexArray(triVao)
                    GLES20.glDrawArrays(GLES20.GL_TRIANGLES, 0, previewTriCount)
                }
                if (previewLineCount > 0) {
                    GLES20.glUniform1i(uMode, 4)
                    GLES30.glBindVertexArray(lineVao)
                    GLES20.glDrawArrays(GLES20.GL_LINES, 0, previewLineCount)
                }
            }
            GLES20.glDepthMask(true)
            GLES20.glEnable(GLES20.GL_DEPTH_TEST)
            GLES20.glDisable(GLES20.GL_BLEND)
            GLES20.glUniform1i(uMode, 0)
        }

        private fun setAttributes() {
            GLES20.glEnableVertexAttribArray(0)
            GLES20.glVertexAttribPointer(0, 3, GLES20.GL_FLOAT, false, MeshModel.STRIDE, 0)
            GLES20.glEnableVertexAttribArray(1)
            GLES30.glVertexAttribIPointer(1, 1, GLES20.GL_UNSIGNED_INT, MeshModel.STRIDE, 12)
            GLES20.glEnableVertexAttribArray(2)
            GLES20.glVertexAttribPointer(2, 4, GLES20.GL_UNSIGNED_BYTE, true, MeshModel.STRIDE, 16)
            GLES20.glEnableVertexAttribArray(3)
            GLES20.glVertexAttribPointer(3, 4, GLES20.GL_UNSIGNED_BYTE, true, MeshModel.STRIDE, 20)
        }

        /** C14.2: the bands as an RGBA32F texture read with texelFetch (no filtering). */
        private fun uploadBands(b: SectionBands.Packed) {
            lastBands = b
            if (b === EMPTY_BANDS || b.walls == 0) {
                bandsOn = false
                return
            }
            if (bandTex == 0) {
                val t = IntArray(1)
                GLES20.glGenTextures(1, t, 0)
                bandTex = t[0]
            }
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, bandTex)
            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_NEAREST)
            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_NEAREST)
            val buf = java.nio.ByteBuffer.allocateDirect(b.data.size * 4).order(java.nio.ByteOrder.nativeOrder()).asFloatBuffer()
            buf.put(b.data).position(0)
            GLES30.glTexImage2D(GLES20.GL_TEXTURE_2D, 0, GLES30.GL_RGBA32F, b.width, b.rows, 0, GLES20.GL_RGBA, GLES20.GL_FLOAT, buf)
            bandsOn = true
        }

        /** The look as an RGBA8 texture that the vertex shader reads by image id. */
        private fun uploadLook() {
            lookDirty = false
            val l = look ?: return
            if (lookTex == 0) {
                val t = IntArray(1)
                GLES20.glGenTextures(1, t, 0)
                lookTex = t[0]
            }
            GLES20.glActiveTexture(GLES20.GL_TEXTURE1)
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, lookTex)
            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_NEAREST)
            GLES20.glTexParameteri(GLES20.GL_TEXTURE_2D, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_NEAREST)
            val buf = ByteBuffer.allocateDirect(l.bytes.size)
            buf.put(l.bytes)
            // an open door is a shadow of itself
            for (id in walk?.open.orEmpty()) if (l.shows(id)) buf.put(id * 4 + 3, LookTable.PALE.toByte())
            buf.position(0)
            GLES20.glTexImage2D(
                GLES20.GL_TEXTURE_2D, 0, GLES30.GL_RGBA8, LookTable.WIDTH, l.rows, 0, GLES20.GL_RGBA, GLES20.GL_UNSIGNED_BYTE, buf,
            )
            GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
        }

        // ---- drawing

        /**
         * mode 0: the picture; mode 2: the id pass (no blending, translucent elements drawn like the rest), of the elements
         * that are only a shadow with [faint], else of all others.
         */
        private fun drawScene(mode: Int, faint: Boolean = false) {
            val m = model ?: return
            GLES20.glUseProgram(program)
            GLES20.glUniformMatrix4fv(uView, 1, false, view, 0)
            GLES20.glUniformMatrix4fv(uProj, 1, false, proj, 0)
            GLES20.glUniform1f(uPixel, camera.pixelSizeAt(1.0, height).toFloat())
            val planes = cuts.take(MAX_CUTS)
            for ((k, p) in planes.withIndex()) {
                for (c in 0..2) cutValues[k * 4 + c] = p.normal[c].toFloat()
                cutValues[k * 4 + 3] = p.at.toFloat()
            }
            GLES20.glUniform1i(uCutCount, planes.size)
            GLES20.glUniform4fv(uCuts, MAX_CUTS, cutValues, 0)
            GLES20.glUniform1i(uPass, if (faint) 1 else 0)
            GLES20.glUniform1i(uLookOn, if (look != null && lookTex != 0) 1 else 0)
            GLES20.glActiveTexture(GLES20.GL_TEXTURE1)
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, lookTex)
            GLES20.glUniform1i(uLook, 1)
            // C14.2: the eye for the bands of the cut, and the texture of the bands on unit 0
            android.opengl.Matrix.invertM(invView, 0, view, 0)
            GLES20.glUniform3f(uEye, invView[12], invView[13], invView[14])
            GLES20.glUniform1i(uBandsOn, if (bandsOn && planes.isNotEmpty()) 1 else 0)
            GLES20.glUniform1i(uBandPer, SectionBands.PER_ROW)
            GLES20.glActiveTexture(GLES20.GL_TEXTURE0)
            GLES20.glBindTexture(GLES20.GL_TEXTURE_2D, bandTex)
            GLES20.glUniform1i(uBands, 0)
            GLES30.glUniform1ui(uSelected, if (mode == 2) 0 else selectedId)
            (if (look?.paint != null) SEL_PAINTED else SEL).let { GLES20.glUniform4f(uSelColor, it[0], it[1], it[2], it[3]) }
            GLES20.glEnable(GLES20.GL_DEPTH_TEST)
            GLES20.glDisable(GLES20.GL_CULL_FACE)
            val w = walk
            GLES20.glUniform4f(
                uSun, view[0] * SUN[0] + view[4] * SUN[1] + view[8] * SUN[2], view[1] * SUN[0] + view[5] * SUN[1] + view[9] * SUN[2],
                view[2] * SUN[0] + view[6] * SUN[1] + view[10] * SUN[2], if (w == null) 0f else 1f,
            )
            GLES20.glUniform3f(uSky, SKY[0], SKY[1], SKY[2])
            GLES20.glUniform1f(uApart, if (w == null) 0f else APART)
            if (w != null && mode == 0) drawGround(w.plan)

            if (uploadedIndexCount > 0) {
                GLES20.glUniform1i(uMode, if (mode == 2) 2 else 0)
                GLES30.glBindVertexArray(vaos[0])
                // faces are pushed back a little so that the edges and lines of drawings stay visible
                GLES20.glEnable(GLES20.GL_POLYGON_OFFSET_FILL)
                GLES20.glPolygonOffset(1f, 1f)
                if (mode == 2) {
                    GLES20.glDrawElements(GLES20.GL_TRIANGLES, uploadedIndexCount, GLES20.GL_UNSIGNED_INT, 0)
                } else if (uploadedOpaque > 0) {
                    GLES20.glDrawElements(GLES20.GL_TRIANGLES, uploadedOpaque, GLES20.GL_UNSIGNED_INT, 0)
                }
                GLES20.glDisable(GLES20.GL_POLYGON_OFFSET_FILL)
            }
            if (uploadedLineCount > 0) {
                GLES20.glUniform1i(uMode, if (mode == 2) 2 else 1)
                GLES30.glBindVertexArray(vaos[1])
                GLES20.glDrawArrays(GLES20.GL_LINES, 0, uploadedLineCount)
            }
            if (mode == 0 && uploadedIndexCount > uploadedOpaque && m.transparent.isNotEmpty()) {
                GLES20.glUniform1i(uMode, 0)
                GLES30.glBindVertexArray(vaos[0])
                GLES20.glEnable(GLES20.GL_BLEND)
                GLES20.glBlendFunc(GLES20.GL_SRC_ALPHA, GLES20.GL_ONE_MINUS_SRC_ALPHA)
                GLES20.glDepthMask(false)
                GLES20.glEnable(GLES20.GL_POLYGON_OFFSET_FILL)
                GLES20.glPolygonOffset(1f, 1f)
                camera.eye(eye)
                for (r in sortedFarToNear(m)) {
                    GLES20.glDrawElements(GLES20.GL_TRIANGLES, r.indexCount, GLES20.GL_UNSIGNED_INT, r.firstIndex * 4)
                }
                GLES20.glDisable(GLES20.GL_POLYGON_OFFSET_FILL)
                GLES20.glDepthMask(true)
                GLES20.glDisable(GLES20.GL_BLEND)
            }
            if (mode == 0 && (look?.shadows == true || w != null && w.open.isNotEmpty())) drawShadows()
            if (!layer.isEmpty && !faint) drawCalculated(mode)
            val g = ghost
            if (mode == 0 && g != null && m.element(g.id) != null) drawGhost(g)
            if (mode == 0 && through && selectedId != 0) drawThrough()
            if (mode == 0) drawPreview()
            GLES30.glBindVertexArray(0)
        }

        /**
         * The elements that are only a shadow, as one thin veil over the rest: first how near they are, without a colour,
         * then the nearest of their surfaces, blended. So a wall behind a wall does not make the veil thicker.
         */
        private fun drawShadows() {
            GLES20.glUniform1i(uPass, 1)
            GLES20.glBlendFunc(GLES20.GL_SRC_ALPHA, GLES20.GL_ONE_MINUS_SRC_ALPHA)
            for (colour in listOf(false, true)) {
                GLES20.glColorMask(colour, colour, colour, colour)
                GLES20.glDepthMask(!colour)
                GLES20.glDepthFunc(if (colour) GLES20.GL_LEQUAL else GLES20.GL_LESS)
                if (colour) GLES20.glEnable(GLES20.GL_BLEND)
                if (uploadedIndexCount > 0) {
                    GLES20.glUniform1i(uMode, 0)
                    GLES30.glBindVertexArray(vaos[0])
                    GLES20.glEnable(GLES20.GL_POLYGON_OFFSET_FILL)
                    GLES20.glPolygonOffset(1f, 1f)
                    GLES20.glDrawElements(GLES20.GL_TRIANGLES, uploadedIndexCount, GLES20.GL_UNSIGNED_INT, 0)
                    GLES20.glDisable(GLES20.GL_POLYGON_OFFSET_FILL)
                }
                if (uploadedLineCount > 0) {
                    GLES20.glUniform1i(uMode, 1)
                    GLES30.glBindVertexArray(vaos[1])
                    GLES20.glDrawArrays(GLES20.GL_LINES, 0, uploadedLineCount)
                }
            }
            GLES20.glDisable(GLES20.GL_BLEND)
            GLES20.glDepthMask(true)
            GLES20.glDepthFunc(GLES20.GL_LESS)
            GLES20.glUniform1i(uPass, 0)
            GLES20.glUniform1i(uMode, 0)
        }

        /** What a calculation puts over the model. */
        private fun drawCalculated(mode: Int) {
            if (!layer.ready) {
                try {
                    layer.created(buildProgram(readRaw(R.raw.layer3d_vert), readRaw(R.raw.layer3d_frag)))
                } catch (e: RuntimeException) {
                    layer.set(null, false)
                    return fail(e.message ?: "shader")
                }
            }
            if (mode == 0 && look?.shadows == true) forgetShadows()
            layer.draw(mode == 2, view, proj)
            GLES20.glUseProgram(program)
        }

        /** A shadow hides nothing of what lies over the model: only the depth of the other elements is kept. */
        private fun forgetShadows() {
            GLES20.glClear(GLES20.GL_DEPTH_BUFFER_BIT)
            if (uploadedOpaque == 0) return
            GLES20.glColorMask(false, false, false, false)
            GLES30.glBindVertexArray(vaos[0])
            GLES20.glEnable(GLES20.GL_POLYGON_OFFSET_FILL)
            GLES20.glPolygonOffset(1f, 1f)
            GLES20.glDrawElements(GLES20.GL_TRIANGLES, uploadedOpaque, GLES20.GL_UNSIGNED_INT, 0)
            GLES20.glDisable(GLES20.GL_POLYGON_OFFSET_FILL)
            GLES20.glColorMask(true, true, true, true)
        }

        /**
         * The ghost: the element drawn again, turned and shifted, translucent in the accent colour. A faint pass with no
         * depth test shows it through walls and slabs, a stronger one with the depth test where it is in front.
         */
        private fun drawGhost(g: Ghost) {
            GLES30.glUniform1ui(uGhost, g.id)
            val rad = Math.toRadians(g.deg)
            GLES20.glUniform2f(uRot, cos(rad).toFloat(), sin(rad).toFloat())
            GLES20.glUniform2f(uPivot, g.pivotX.toFloat(), g.pivotY.toFloat())
            GLES20.glEnable(GLES20.GL_BLEND)
            GLES20.glBlendFunc(GLES20.GL_SRC_ALPHA, GLES20.GL_ONE_MINUS_SRC_ALPHA)
            GLES20.glDepthMask(false)
            for (k in 1..g.count.coerceIn(1, MAX_GHOSTS)) {
                GLES20.glUniform3f(uOffset, (g.dx * k).toFloat(), (g.dy * k).toFloat(), (g.dz * k).toFloat())
                for ((depth, alpha) in GHOST_PASSES) {
                    if (depth) GLES20.glEnable(GLES20.GL_DEPTH_TEST) else GLES20.glDisable(GLES20.GL_DEPTH_TEST)
                    GLES20.glUniform4f(uGhostColor, GHOST[0], GHOST[1], GHOST[2], alpha)
                    if (uploadedIndexCount > 0) {
                        GLES20.glUniform1i(uMode, 3)
                        GLES30.glBindVertexArray(vaos[0])
                        GLES20.glDrawElements(GLES20.GL_TRIANGLES, uploadedIndexCount, GLES20.GL_UNSIGNED_INT, 0)
                    }
                    if (uploadedLineCount > 0) {
                        GLES20.glUniform1i(uMode, 4)
                        GLES30.glBindVertexArray(vaos[1])
                        GLES20.glDrawArrays(GLES20.GL_LINES, 0, uploadedLineCount)
                    }
                }
            }
            GLES20.glDepthMask(true)
            GLES20.glEnable(GLES20.GL_DEPTH_TEST)
            GLES20.glDisable(GLES20.GL_BLEND)
            GLES20.glUniform1i(uMode, 0)
        }

        /** The selected element where other things hide it, as a glow. */
        private fun drawThrough() {
            GLES30.glUniform1ui(uGhost, selectedId)
            GLES20.glUniform2f(uRot, 1f, 0f)
            GLES20.glUniform2f(uPivot, 0f, 0f)
            GLES20.glUniform3f(uOffset, 0f, 0f, 0f)
            (if (look?.paint != null) SEL_PAINTED else SEL).let { GLES20.glUniform4f(uGhostColor, it[0], it[1], it[2], THROUGH) }
            GLES20.glEnable(GLES20.GL_BLEND)
            GLES20.glBlendFunc(GLES20.GL_SRC_ALPHA, GLES20.GL_ONE_MINUS_SRC_ALPHA)
            GLES20.glDepthMask(false)
            GLES20.glDepthFunc(GLES20.GL_GREATER)
            if (uploadedIndexCount > 0) {
                GLES20.glUniform1i(uMode, 3)
                GLES30.glBindVertexArray(vaos[0])
                // the faces of the element itself, drawn a little nearer, do not count as hiding it
                GLES20.glEnable(GLES20.GL_POLYGON_OFFSET_FILL)
                GLES20.glPolygonOffset(-1f, -4f)
                GLES20.glDrawElements(GLES20.GL_TRIANGLES, uploadedIndexCount, GLES20.GL_UNSIGNED_INT, 0)
                GLES20.glDisable(GLES20.GL_POLYGON_OFFSET_FILL)
            }
            GLES20.glDepthFunc(GLES20.GL_LESS)
            GLES20.glDepthMask(true)
            GLES20.glDisable(GLES20.GL_BLEND)
            GLES20.glUniform1i(uMode, 0)
        }

        private fun sortedFarToNear(m: MeshModel): List<TransparentRange> {
            if (m.transparent.size < 2) return m.transparent
            return m.transparent.sortedByDescending { r ->
                val e = r.element
                val dx = 0.5 * (e.lo[0] + e.hi[0]) - eye[0]
                val dy = 0.5 * (e.lo[1] + e.hi[1]) - eye[1]
                val dz = 0.5 * (e.lo[2] + e.hi[2]) - eye[2]
                dx * dx + dy * dy + dz * dz
            }
        }

        // ---- picking

        /**
         * The image id of the element under the pixel, or of the nearest one beside it (see [Touched]), 0 = none. A finger goes
         * through a shadow to what stands behind it, and takes the shadow when there is nothing.
         */
        private fun idAt(x: Float, y: Float): Int {
            if (model == null || uploadedIndexCount + uploadedLineCount == 0) return 0
            val density = resources.displayMetrics.density
            val under = (UNDER_DP * density).toDouble()
            val seen = touched(x, y, (REACH_DP * density).toInt(), false)
            if (seen.off <= under || look?.shadows != true) return seen.id
            return Touched.of(seen, touched(x, y, (REACH_DP * density).toInt(), true), under).id
        }

        private fun touched(x: Float, y: Float, reach: Int, faint: Boolean): Touched {
            val cx = x.toInt().coerceIn(0, width - 1)
            val cy = (height - 1 - y.toInt()).coerceIn(0, height - 1) // GL: origin bottom left
            val x0 = max(cx - reach, 0)
            val y0 = max(cy - reach, 0)
            val w = min(cx + reach, width - 1) - x0 + 1
            val h = min(cy + reach, height - 1) - y0 + 1
            GLES20.glEnable(GLES20.GL_SCISSOR_TEST)
            GLES20.glScissor(x0, y0, w, h)
            GLES20.glDisable(GLES20.GL_DITHER)
            GLES20.glClearColor(0f, 0f, 0f, 0f)
            GLES20.glClear(GLES20.GL_COLOR_BUFFER_BIT or GLES20.GL_DEPTH_BUFFER_BIT)
            drawScene(2, faint)
            val buf = ByteBuffer.allocateDirect(w * h * 4).order(ByteOrder.nativeOrder())
            GLES20.glReadPixels(x0, y0, w, h, GLES20.GL_RGBA, GLES20.GL_UNSIGNED_BYTE, buf)
            GLES20.glDisable(GLES20.GL_SCISSOR_TEST)
            GLES20.glEnable(GLES20.GL_DITHER)
            return Touched.inPicture(buf, w, h, cx - x0, cy - y0, reach)
        }

        // ---- benchmark

        fun startBenchmark(durationMs: Long, done: (BenchResult) -> Unit) {
            if (bench != null) return
            bench = Bench(durationMs, done)
            renderMode = GLSurfaceView.RENDERMODE_CONTINUOUSLY
        }

        private fun stepBenchmark() {
            val b = bench ?: return
            val now = System.nanoTime()
            if (b.lastNs != 0L) {
                val dt = (now - b.lastNs) / 1e6f
                b.frameMs.add(dt)
                camera.setAngles(camera.azimuthDeg + 60.0 * dt / 1000.0, camera.elevationDeg)
            }
            b.lastNs = now
            if ((now - b.startNs) / 1_000_000L >= b.durationMs) {
                bench = null
                renderMode = GLSurfaceView.RENDERMODE_WHEN_DIRTY
                camera.setAngles(b.saveAz, b.saveEl)
                val t = b.frameMs.sorted()
                val total = b.frameMs.sum() / 1000.0
                val result = BenchResult(
                    frames = t.size,
                    seconds = total,
                    averageFps = if (total > 0) t.size / total else 0.0,
                    p95Ms = if (t.isEmpty()) 0.0 else t[min(t.size - 1, (t.size * 0.95).toInt())].toDouble(),
                    worstMs = if (t.isEmpty()) 0.0 else t.last().toDouble(),
                )
                main.post { b.done(result) }
            }
        }

        // ---- helpers

        private fun fail(message: String) {
            main.post { listener?.onGlError(message) }
        }

        private fun readRaw(id: Int): String = resources.openRawResource(id).bufferedReader().use { it.readText() }

        private fun buildProgram(vs: String, fs: String): Int {
            val v = compile(GLES20.GL_VERTEX_SHADER, vs)
            val f = compile(GLES20.GL_FRAGMENT_SHADER, fs)
            val p = GLES20.glCreateProgram()
            GLES20.glAttachShader(p, v)
            GLES20.glAttachShader(p, f)
            GLES20.glLinkProgram(p)
            val ok = IntArray(1)
            GLES20.glGetProgramiv(p, GLES20.GL_LINK_STATUS, ok, 0)
            if (ok[0] == 0) {
                val log = GLES20.glGetProgramInfoLog(p)
                GLES20.glDeleteProgram(p)
                throw RuntimeException("link: $log")
            }
            GLES20.glDeleteShader(v)
            GLES20.glDeleteShader(f)
            return p
        }

        private fun compile(type: Int, src: String): Int {
            val s = GLES20.glCreateShader(type)
            GLES20.glShaderSource(s, src)
            GLES20.glCompileShader(s)
            val ok = IntArray(1)
            GLES20.glGetShaderiv(s, GLES20.GL_COMPILE_STATUS, ok, 0)
            if (ok[0] == 0) {
                val log = GLES20.glGetShaderInfoLog(s)
                GLES20.glDeleteShader(s)
                throw RuntimeException((if (type == GLES20.GL_VERTEX_SHADER) "vertex: " else "fragment: ") + log)
            }
            return s
        }
    }

    companion object {
        /** No bands: [setBands] with null. */
        val EMPTY_BANDS = SectionBands.Packed(FloatArray(0), 0, 0, 0)
        /** #EEF1F5, the background of the Rust renderer. */
        private val BG = floatArrayOf(0xEE / 255f, 0xF1 / 255f, 0xF5 / 255f)

        /** What one sees behind the house who walks. */
        private val SKY = floatArrayOf(0.835f, 0.894f, 0.945f)

        /** Where the light comes from for one who walks, of unit length: high, and from no side of a house alone. */
        private val SUN = floatArrayOf(0.42f, 0.27f, 0.866f)

        /** Degrees from the top of the view to the bottom, on a wide and on an upright screen. */
        private const val FOV_WIDE = 62.0
        private const val FOV_HIGH = 80.0

        /** The head turns a little more than the finger goes. */
        private const val TURN_GAIN = 1.25
        private const val GROUND_REACH = 600f

        /** Of the distance: a tenth of a millimetre at five metres, six millimetres for the farthest two. */
        private const val APART = 2e-5f
        private const val MOST_FLOORS = 8

        /** A touch of the ground near the horizon means a place far away: it is not walked to. */
        private const val FARTHEST = 80.0
        private const val BEHIND_DOOR = 1.0
        private const val WAYS_TO_LOOK = 24

        /** #FF3B30 mixed in with 55 %: the colour of the selected element. */
        private val SEL = floatArrayOf(1f, 0.23f, 0.19f, 0.55f)

        /** Among colours that stand for something the selected element is in one that no legend has. */
        private val SEL_PAINTED = floatArrayOf(1f, 0f, 0.78f, 0.6f)

        /** As many planes as the shader takes. */
        private const val MAX_CUTS = 2

        /** A tap finds what lies so far beside it when nothing lies nearer: a target of 48 dp, as wide as a finger. */
        private const val REACH_DP = 24f

        /** What lies nearer than this is under the finger, be it only a shadow. */
        private const val UNDER_DP = 3f

        /** So far beside the finger a second tap still finds what is thin, the nearer ring first. */
        private val RINGS_DP = listOf(10f, REACH_DP)

        /** The air round what is framed, of the shorter side of the free room. */
        private const val AIR = 0.05f

        /** What takes less of the room than this is brought nearer. */
        private const val WELL = 0.4

        /** At least so much is seen round an element that is looked at, in metres. */
        private const val LEAST_ROUND = 0.6f

        /** A finger is not exact: a point within this many pixels of a corner of the element under it is drawn to the corner. */
        private const val SNAP_PX = 22.0
        private const val AIM_TOKEN = "aim"

        /** #38BDF8, the accent colour of the panels: the ghost of a move, a turn or a copy. */
        private val GHOST = floatArrayOf(0x38 / 255f, 0xBD / 255f, 0xF8 / 255f)

        /** How strongly a hidden element glows through what hides it. */
        private const val THROUGH = 0.3f

        /** The passes of the ghost: (depth test, opacity). */
        private val GHOST_PASSES = listOf(false to 0.16f, true to 0.42f)

        /** The image id of the preview's vertices (no element has it: ids count up from 1). */
        private const val PREVIEW_ID = 0x7FFFFFF0

        /** At most this many ghosts of a copy with a count are drawn. */
        private const val MAX_GHOSTS = 50

        /**
         * What the camera frames when there is nothing to show (a new model has only its storeys): a plot of 16 x 16 m
         * from the ground up to 6 m, so the first taps land on a house-sized area. The core puts the centre of an empty
         * model at 0, 0, 0, so this box is in world metres.
         */
        private val EMPTY_LO = floatArrayOf(-8f, -8f, 0f)
        private val EMPTY_HI = floatArrayOf(8f, 8f, 6f)
    }
}
