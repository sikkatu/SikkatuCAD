// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.PixelFormat
import android.graphics.drawable.Drawable
import android.os.SystemClock
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.TextView
import java.io.File
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The real screens of the app, drawn as on a tablet of 2176 x 1360 pixels, and a camera before them.
 *
 * A [scene] is a film: what [Film] is told to do is done on the screen, and each [hold] or [Film.frame] keeps the screen as it
 * is then for some milliseconds. The frames go into a file without loss, beside them a log of what happened when (the finger,
 * the captions, where the camera looks): `film.py` makes the clip of it. A [still] is one picture with the places that are
 * spoken of.
 */
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w1088dp-h680dp-land-xhdpi", shadows = [RealGles20::class, RealGles30::class])
abstract class Studio : ScreenTest() {

    /** What `studio.py` says: the language of the pictures, the scenes that are wanted (none: all), and the folders. */
    protected val lang: String = System.getProperty("studio.lang")!!
    private val only: List<String> = System.getProperty("studio.scenes").orEmpty().split(' ').filter { it.isNotBlank() }
    private val dir = File(System.getProperty("studio.out")!!, lang).apply { mkdirs() }
    protected val common = File(System.getProperty("studio.demo")!!)
    protected val data = File(common, lang)

    /** The screen in front. */
    protected lateinit var on: Activity

    /** Which screens ask the core themselves and wait for it is the business of the tests, not of a film. */
    @After
    fun nobodyIsBlamed() {
        (ScreenTest::class.java.getDeclaredField("waited").apply { isAccessible = true }.get(this) as MutableList<*>).clear()
    }

    private val tongue get() = java.util.Locale.forLanguageTag(if (lang == "es") "es-MX" else if (lang == "zh") "zh-CN" else lang)

    /** A word of the app in the language of the pictures. */
    protected fun w(id: Int, vararg a: Any): String =
        app.createConfigurationContext(android.content.res.Configuration(app.resources.configuration).apply { setLocale(tongue) }).getString(id, *a)

    protected fun wanted(name: String) = only.isEmpty() || name in only

    protected fun speak() = AppLanguageContext.save(app, lang)

    protected fun <T : Activity> next(from: Activity, screen: Class<T>): ActivityController<T> {
        var n: Intent? = null
        until("${screen.simpleName} is started") {
            var i = shadowOf(from).nextStartedActivity
            while (i != null && i.component?.className != screen.name) i = shadowOf(from).nextStartedActivity
            n = i
            n != null
        }
        return Robolectric.buildActivity(screen, n).setup().also { on = it.get() }
    }

    // ---------------------------------------------------------------- the picture

    private inner class GlPicture(val id: Int, val view: GlSceneView) : Drawable() {
        var bitmap: Bitmap? = null
        var buffer: ByteBuffer? = null
        override fun draw(canvas: Canvas) { bitmap?.let { canvas.drawBitmap(it, bounds.left.toFloat(), bounds.top.toFloat(), null) } }
        override fun setAlpha(alpha: Int) {}
        override fun setColorFilter(f: ColorFilter?) {}
        @Deprecated("Deprecated in Java")
        override fun getOpacity() = PixelFormat.OPAQUE
    }

    private val gls = HashMap<GlSceneView, GlPicture>()

    protected val scene3d: GlSceneView? get() = views(on).filterIsInstance<GlSceneView>().firstOrNull { it.width > 0 }

    /** Everything that was asked of the thread of the 3D view is done. */
    protected fun drained(g: GlSceneView) {
        val latch = CountDownLatch(1)
        g.queueEvent { latch.countDown() }
        latch.await(5, TimeUnit.SECONDS)
    }

    private fun renderer(g: GlSceneView) = g.privately<Any>("renderer") as android.opengl.GLSurfaceView.Renderer

    protected fun camera(g: GlSceneView = scene3d!!): OrbitCamera = renderer(g).privately("camera")

    protected fun draw3d(g: GlSceneView) {
        val p = gls.getOrPut(g) { GlPicture(gls.size, g).also { g.background = it } }
        drained(g)
        val (w, h) = g.width to g.height
        val r = renderer(g)
        val state = RealGles20.use(p.id, w, h)
        check(state >= 0) { "GL $state" }
        if (state == 1) r.onSurfaceCreated(null, null)
        if (state != 0) r.onSurfaceChanged(null, w, h)
        r.onDrawFrame(null)
        if (p.bitmap?.width != w || p.bitmap?.height != h) {
            p.bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            p.buffer = ByteBuffer.allocateDirect(w * h * 4)
        }
        p.buffer!!.rewind()
        RealGles20.flip(w, h, p.buffer!!)
        p.bitmap!!.copyPixelsFromBuffer(p.buffer!!)
        pass(20)
    }

    private fun windows(): List<Pair<View, WindowManager.LayoutParams>> {
        val c = Class.forName("android.view.WindowManagerGlobal")
        val g = c.getMethod("getInstance").invoke(null)
        @Suppress("UNCHECKED_CAST")
        val v = c.getDeclaredField("mViews").apply { isAccessible = true }.get(g) as List<View>
        @Suppress("UNCHECKED_CAST")
        val p = c.getDeclaredField("mParams").apply { isAccessible = true }.get(g) as List<WindowManager.LayoutParams>
        val at = v.indexOf(on.window.decorView)
        return v.indices.filter { it >= at && (it == at || p[it].type != WindowManager.LayoutParams.TYPE_BASE_APPLICATION) && v[it].isShown }.map { v[it] to p[it] }
    }

    /** Where the window of [root] stands on the screen. */
    private fun place(root: View, p: WindowManager.LayoutParams, w: Int, h: Int): IntArray {
        if (root === on.window.decorView) return intArrayOf(0, 0)
        val out = android.graphics.Rect()
        val g = if (p.gravity == 0) Gravity.TOP or Gravity.START else p.gravity
        Gravity.apply(g, root.width, root.height, android.graphics.Rect(0, 0, w, h), p.x, p.y, out)
        // a popup is moved into the screen
        out.offsetTo(out.left.coerceIn(0, maxOf(0, w - root.width)), out.top.coerceIn(0, maxOf(0, h - root.height)))
        return intArrayOf(out.left, out.top)
    }

    protected fun size(): Pair<Int, Int> = on.window.decorView.let { it.width to it.height }

    private var canvasBitmap: Bitmap? = null

    /** The whole screen as it is now. */
    protected fun picture(): Bitmap {
        pass(30)
        val (w, h) = size()
        scene3d?.let {
            draw3d(it)
            draw3d(it) // what the first frame has put over the model is drawn with the second
        }
        val b = canvasBitmap?.takeIf { it.width == w && it.height == h } ?: Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).also { canvasBitmap = it }
        val c = Canvas(b)
        c.drawColor(Color.BLACK)
        for ((v, p) in windows()) {
            if (p.flags and WindowManager.LayoutParams.FLAG_DIM_BEHIND != 0) c.drawColor(Color.argb((p.dimAmount * 255).toInt(), 0, 0, 0))
            val at = place(v, p, w, h)
            c.save()
            c.translate(at[0].toFloat(), at[1].toFloat())
            v.draw(c)
            c.restore()
        }
        return b
    }

    /** The middle of [v] on the screen, in pixels; [fx], [fy]: another place of it. */
    protected fun at(v: View, fx: Float = 0.5f, fy: Float = 0.5f): FloatArray {
        val r = rect(v)
        return floatArrayOf(r[0] + r[2] * fx, r[1] + r[3] * fy)
    }

    /** `[x, y, w, h]` of [v] on the screen. */
    protected fun rect(v: View): FloatArray {
        val (w, h) = size()
        val root = v.rootView
        val win = windows().firstOrNull { it.first === root }
        val o = if (win == null) intArrayOf(0, 0) else place(win.first, win.second, w, h)
        // the place in the window, without what Robolectric thinks of the place of the window
        var x = 0f
        var y = 0f
        var u: View = v
        while (u !== root) {
            val parent = u.parent as View
            x += u.left + u.translationX - parent.scrollX
            y += u.top + u.translationY - parent.scrollY
            u = parent
        }
        return floatArrayOf(x + o[0], y + o[1], v.width.toFloat(), v.height.toFloat())
    }

    // ---------------------------------------------------------------- what is on the screen

    protected fun allViews(): List<View> = windows().flatMap { views(it.first) }

    protected fun texts(): List<String> = allViews().filterIsInstance<TextView>().map { it.text.toString() }

    protected fun shows(words: String) = until("\"$words\" among ${texts()}") { texts().any { words in it } }

    /** The button or row with [words]; [exact]: with nothing else in it. */
    protected fun button(words: String, exact: Boolean = false): TextView {
        fun find(): TextView? {
            val all = allViews().filterIsInstance<TextView>().filter { it.isClickable && it.width > 0 }
            return all.firstOrNull { it.text.toString() == words } ?: if (exact) null else all.firstOrNull { words in it.text }
        }
        until("a button \"$words\" among ${texts()}") { find() != null }
        return find()!!
    }

    protected fun button(id: Int, vararg a: Any): TextView = button(w(id, *a))

    protected fun view(id: Int): View = on.findViewById(id)

    // ---------------------------------------------------------------- the film

    protected var film: Film? = null

    /** The frames of one scene in a file without loss, and beside it what happened and when. */
    protected inner class Film(val name: String) {
        private val log = JSONArray()
        private var enc: Process? = null
        private var count = 0
        private var bytes: ByteBuffer? = null
        private var last = 0
        private var w = 0
        private var h = 0

        fun frame(ms: Int) {
            val b = picture()
            if (enc == null) {
                w = b.width
                h = b.height
                bytes = ByteBuffer.allocateDirect(w * h * 4)
                enc = ProcessBuilder("ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", "${w}x$h", "-r", "25", "-i", "-",
                    "-c:v", "libx264rgb", "-qp", "0", "-preset", "ultrafast", "-g", "50", "$dir/$name.mkv").redirectError(ProcessBuilder.Redirect.INHERIT).start()
            }
            val buf = bytes!!
            buf.rewind()
            b.copyPixelsToBuffer(buf)
            buf.rewind()
            val sum = java.util.zip.CRC32().also { it.update(buf.duplicate()) }.value.toInt()
            if (count == 0 || sum != last) {
                val arr = ByteArray(1 shl 20)
                val out = enc!!.outputStream
                while (buf.hasRemaining()) {
                    val n = minOf(arr.size, buf.remaining())
                    buf.get(arr, 0, n)
                    out.write(arr, 0, n)
                }
                count++
                last = sum
            }
            ev("frame", "i" to count - 1, "ms" to ms)
        }

        fun ev(t: String, vararg a: Pair<String, Any?>) {
            log.put(JSONObject().put("t", t).apply { for ((k, v) in a) put(k, if (v is FloatArray) JSONArray(v.map { it.toDouble() }) else v) })
        }

        fun close() {
            enc?.outputStream?.close()
            enc?.waitFor()
            File(dir, "$name.json").writeText(JSONObject().put("name", name).put("lang", lang).put("w", w).put("h", h).put("frames", count).put("log", log).toString())
            println("FILM $lang/$name: $count frames")
        }
    }

    protected fun scene(name: String, play: Film.() -> Unit) {
        if (!wanted(name)) return
        val t = System.currentTimeMillis()
        forget()
        noCopies()
        val f = Film(name)
        film = f
        try {
            f.play()
        } catch (e: Throwable) {
            println("BROKEN $lang/$name: ${e.message?.take(700)}")
            e.stackTrace.filter { "Clips" in it.className || "Guide" in it.className }.take(4).forEach { println("   at $it") }
            runCatching { still("broken_$name") }
        } finally {
            f.close()
            film = null
            println("   ${(System.currentTimeMillis() - t) / 1000} s")
        }
    }

    /** Lets the screen settle: the work behind it is done and shown. */
    protected fun settle(ms: Long = 250) {
        repeat(6) {
            pass(ms / 6)
            Thread.sleep(25)
        }
    }

    protected fun Film.hold(ms: Int) = frame(ms)
    protected fun Film.caption(key: String) = ev("cap", "k" to key)

    /** The eye of the film goes to a part of the screen; nothing: to the whole of it. */
    protected fun Film.look(ms: Int = 700, vararg r: Float) = ev("cam", "r" to if (r.isEmpty()) null else r, "ms" to ms)
    protected fun Film.lookAt(v: View, ms: Int = 700, pad: Float = 40f) = rect(v).let { look(ms, it[0] - pad, it[1] - pad, it[2] + 2 * pad, it[3] + 2 * pad) }

    /** The finger goes to [v] and presses it; what comes stays for [ms]. */
    protected fun Film.tap(v: View, ms: Int = 900, travel: Int = 450, fx: Float = 0.5f, fy: Float = 0.5f, then: () -> Unit = {}) {
        val p = at(v, fx, fy)
        ev("to", "x" to p[0], "y" to p[1], "ms" to travel)
        ev("press", "ms" to 160)
        v.performClick()
        settle()
        then()
        ev("release")
        frame(ms)
    }

    protected fun Film.tap(words: String, ms: Int = 900, then: () -> Unit = {}) = tap(button(words).also { intoSight(it) }, ms, then = then)
    protected fun Film.tap(id: Int, ms: Int = 900, then: () -> Unit = {}) = tap(w(id), ms, then)

    /** Scrolls the list that [v] is in, so that it can be seen; [top]: to the top of the list, to have more below it in sight. */
    protected fun intoSight(v: View, top: Boolean = false) {
        var u: View? = v
        while (u != null && u !is android.widget.ScrollView) u = u.parent as? View
        val s = u as? android.widget.ScrollView ?: return
        val r = android.graphics.Rect(0, 0, v.width, v.height)
        s.offsetDescendantRectToMyCoords(v, r)
        if (!top && r.top - s.scrollY >= 0 && r.bottom - s.scrollY <= s.height) return
        s.scrollTo(0, (r.top - s.height * (if (top) 0.04f else 0.33f)).toInt().coerceAtLeast(0))
        film?.frame(250)
    }

    // ---- touches of the sheet and of the model

    private var downAt = 0L

    protected fun touch(v: View, action: Int, x: Float, y: Float) {
        val now = SystemClock.uptimeMillis()
        if (action == MotionEvent.ACTION_DOWN) downAt = now
        val e = MotionEvent.obtain(downAt, now, action, x, y, 0)
        v.dispatchTouchEvent(e)
        e.recycle()
    }

    /** A finger over [v] through [points] (in its pixels), [steps] frames between two of them, [ms] milliseconds each. */
    protected fun Film.drag(v: View, points: List<Pair<Float, Float>>, steps: Int = 10, ms: Int = 60, wait: Int = 0, up: Boolean = true) {
        val r = rect(v)
        fun log(x: Float, y: Float, t: Int) = ev("to", "x" to r[0] + x, "y" to r[1] + y, "ms" to t)
        log(points[0].first, points[0].second, 450)
        ev("press", "ms" to 120)
        touch(v, MotionEvent.ACTION_DOWN, points[0].first, points[0].second)
        settle(60)
        frame(80)
        for (i in 1 until points.size) for (s in 1..steps) {
            val k = s / steps.toFloat()
            val x = points[i - 1].first + (points[i].first - points[i - 1].first) * k
            val y = points[i - 1].second + (points[i].second - points[i - 1].second) * k
            pass(16)
            touch(v, MotionEvent.ACTION_MOVE, x, y)
            settle(40)
            log(x, y, 0)
            frame(ms)
        }
        if (wait > 0) frame(wait)
        if (up) {
            touch(v, MotionEvent.ACTION_UP, points.last().first, points.last().second)
            settle(120)
            ev("release")
        }
    }

    /** The view turns by itself, as after a finger. */
    protected fun Film.orbit(az: Double, el: Double, zoom: Double, frames: Int, ms: Int = 60, ease: Boolean = true) {
        val g = scene3d!!
        val c = camera(g)
        val (a0, e0) = c.azimuthDeg to c.elevationDeg
        var done = 1.0
        for (i in 1..frames) {
            val t = i / frames.toDouble()
            val k = if (ease) t * t * (3 - 2 * t) else t
            g.queueEvent {
                c.setAngles(a0 + az * k, e0 + el * k)
                val z = Math.pow(zoom, k)
                c.zoomBy((z / done).toFloat())
                done = z
            }
            drained(g)
            frame(ms)
        }
    }

    protected fun Film.fly(to: DoubleArray, frames: Int, ms: Int = 60) {
        val g = scene3d!!
        val c = camera(g)
        val from = doubleArrayOf(c.targetX, c.targetY, c.targetZ, c.azimuthDeg, c.elevationDeg, c.distance)
        for (i in 1..frames) {
            val t = i / frames.toDouble()
            val k = t * t * (3 - 2 * t)
            val v = DoubleArray(6) { from[it] + (to[it] - from[it]) * k }
            g.queueEvent {
                c.targetX = v[0]; c.targetY = v[1]; c.targetZ = v[2]
                c.setAngles(v[3], v[4])
                c.zoomBy((c.distance / v[5]).toFloat())
            }
            drained(g)
            frame(ms)
        }
    }

    protected fun pose(): DoubleArray = camera().let { doubleArrayOf(it.targetX, it.targetY, it.targetZ, it.azimuthDeg, it.elevationDeg, it.distance) }

    // ---------------------------------------------------------------- a picture that stands still

    /** One picture in a file, with the places that are spoken of. */
    protected fun still(name: String, vararg marks: Any) {
        val b = picture()
        val (w, h) = size()
        for ((n, v) in marks.withIndex()) {
            val r = (v as? View)?.let { rect(it) } ?: continue
            check(v.isAttachedToWindow && r[0] >= 0 && r[1] >= 0 && r[0] + r[2] <= w && r[1] + r[3] <= h) { "$name: place $n is not on the screen: ${r.toList()}" }
        }
        File(dir, "stills").mkdirs()
        File(dir, "stills/$name.png").outputStream().use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
        val m = JSONArray()
        for (v in marks) m.put(JSONArray(when (v) {
            is View -> rect(v).map { it.toDouble() }
            is FloatArray -> v.map { it.toDouble() }
            else -> error("no mark $v")
        }))
        File(dir, "stills/$name.json").writeText(JSONObject().put("w", b.width).put("h", b.height).put("marks", m).toString())
        println("STILL $lang/$name")
    }

    protected fun house(from: File, folder: String = "HOUSE"): File {
        val to = File(ApiRuntime.apiDir(app), folder).apply { mkdirs() }
        from.listFiles()!!.filter { it.isFile }.forEach { it.copyTo(File(to, it.name), overwrite = true) }
        return File(to, "model.ifc")
    }
}
