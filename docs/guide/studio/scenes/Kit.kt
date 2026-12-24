// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.view.View
import android.widget.SeekBar
import java.io.File

/** What a finger does on the screens of the app, for the clips and for the pictures of the guide. */
abstract class Kit : Studio() {
    protected fun put(from: String, to: String): File = File(data, from).copyTo(File(ApiRuntime.apiDir(app), to).apply { parentFile!!.mkdirs() }, true)

    protected fun viewer(file: File): Viewer3dActivity = viewerWith(file).get().also { on = it; settle(600) }

    /** Where a point of the model is on the screen. */
    protected fun spot(x: Double, y: Double, z: Double): FloatArray {
        val g = scene3d!!
        val c = centre
        val p = camera(g).project(x - c[0], y - c[1], z - c[2], g.width, g.height)!!
        return floatArrayOf(p[0].toFloat(), p[1].toFloat())
    }

    /** A touch of the model at a point of it. */
    protected fun Film.touchAt(x: Double, y: Double, z: Double, ms: Int, then: () -> Unit = {}) {
        val g = scene3d!!
        val p = spot(x, y, z)
        val r = rect(g)
        ev("to", "x" to r[0] + p[0], "y" to r[1] + p[1], "ms" to 500)
        ev("press", "ms" to 160)
        g.pick(p[0], p[1])
        drained(g)
        draw3d(g)
        settle(500)
        then()
        ev("release")
        frame(ms)
    }

    protected fun Film.running(n: Int, ms: Int = 60, each: (Int) -> Unit = {}) = repeat(n) { i ->
        each(i)
        frame(ms)
    }

    protected fun storey(n: Int) = when (lang) { "ru" -> "Этаж $n"; "en" -> "Storey $n"; "zh" -> "${n}层"; else -> "Nivel $n" }

    protected fun seek(id: Int, k: Float) {
        val s = view(id) as SeekBar
        s.progress = (s.max * k).toInt()
        val l = SeekBar::class.java.getDeclaredField("mOnSeekBarChangeListener").apply { isAccessible = true }.get(s) as SeekBar.OnSeekBarChangeListener
        l.onProgressChanged(s, s.progress, true)
    }

    /** The finger pulls the knob of a slider from one place to another. */
    protected fun Film.slide(id: Int, from: Float, to: Float, steps: Int, ms: Int = 60, wait: Int = 300) {
        val s = view(id) as SeekBar
        fun knob(k: Float) = rect(s).let { r -> floatArrayOf(r[0] + s.paddingLeft + (r[2] - s.paddingLeft - s.paddingRight) * k, r[1] + r[3] / 2) }
        knob(from).let { ev("to", "x" to it[0], "y" to it[1], "ms" to 450) }
        ev("press", "ms" to 140)
        for (i in 1..steps) {
            val t = i / steps.toFloat()
            val k = from + (to - from) * t
            seek(id, k)
            settle(60)
            knob(k).let { ev("to", "x" to it[0], "y" to it[1], "ms" to 0) }
            frame(ms)
        }
        ev("release")
        val l = SeekBar::class.java.getDeclaredField("mOnSeekBarChangeListener").apply { isAccessible = true }.get(s) as SeekBar.OnSeekBarChangeListener
        l.onStopTrackingTouch(s)
        settle(300)
        frame(wait)
    }

    protected fun closePanel() {
        view(R.id.panelClose).performClick()
        settle()
    }

    /** A button of the panel "Edit" of the 3D screen. */
    protected fun Film.tool(label: Int, ms: Int = 500, then: () -> Unit = {}) {
        tap(view(R.id.actionIfcEdit), 450)
        tap(label, ms, then)
    }

    /** The point of the model that the camera counts from. */
    protected val centre: DoubleArray get() {
        if (on is Viewer3dActivity) return on.privately<Any>("loaded").privately<MeshModel>("mesh").centre
        val field = generateSequence<Class<*>>(on.javaClass) { it.superclass }.flatMap { it.declaredFields.asSequence() }
            .first { it.type == MeshModel::class.java }.apply { isAccessible = true }
        return (field.get(on) as MeshModel).centre
    }

    /** A view of a place of the model: metres of the model, degrees, metres away. */
    protected fun view(x: Double, y: Double, z: Double, az: Double, el: Double, far: Double): DoubleArray =
        centre.let { doubleArrayOf(x - it[0], y - it[1], z - it[2], az, el, far) }

    /** The same view with the house [by] metres to the left, beside a panel. */
    protected fun aside(p: DoubleArray, by: Double): DoubleArray = p.copyOf().also {
        val a = Math.toRadians(p[3])
        it[0] -= Math.sin(a) * by
        it[1] += Math.cos(a) * by
    }

    /** The words of the palette of ready elements: of a section, or of an element of it. */
    protected fun palette(section: String, item: String? = null): String {
        val a = ApiReply.data(CadBridge.api("""{"op":"palette","lang":"$lang"}""", false)).getJSONArray("categories")
        val c = (0 until a.length()).map { a.getJSONObject(it) }.first { it.getString("id") == section }
        if (item == null) return c.getString("label")
        val l = c.getJSONArray("items")
        return (0 until l.length()).map { l.getJSONObject(it) }.first { it.getString("id") == item }.getString("label")
    }

    /** The camera stands there at once. */
    protected fun stand(p: DoubleArray) {
        val g = scene3d!!
        val c = camera(g)
        g.queueEvent {
            c.targetX = p[0]; c.targetY = p[1]; c.targetZ = p[2]
            c.setAngles(p[3], p[4])
            c.zoomBy((c.distance / p[5]).toFloat())
        }
        drained(g)
    }

    /** A row of a list that a dialog shows. */
    protected fun Film.row(words: String, ms: Int, then: () -> Unit = {}) {
        val list = allViews().filterIsInstance<android.widget.ListView>().last()
        fun find() = (0 until list.childCount).map { list.getChildAt(it) }
            .firstOrNull { v -> views(v).filterIsInstance<android.widget.TextView>().any { words in it.text } }
        if (find() == null) {
            until("the row \"$words\"") { (0 until list.adapter.count).any { words in list.adapter.getItem(it).toString() } }
            list.setSelectionFromTop((0 until list.adapter.count).first { words in list.adapter.getItem(it).toString() }, list.height / 2)
            settle(200)
            frame(250)
        }
        until("a row \"$words\"") { find() != null }
        val v = find()!!
        val p = at(v, 0.25f)
        ev("to", "x" to p[0], "y" to p[1], "ms" to 450)
        ev("press", "ms" to 160)
        val n = list.getPositionForView(v)
        list.performItemClick(v, n, list.adapter.getItemId(n))
        settle()
        then()
        ev("release")
        frame(ms)
    }

    /** Words are typed letter by letter. */
    protected fun Film.type(box: android.widget.EditText, words: String, ms: Int = 55) {
        box.requestFocus()
        val step = if (words.length > 24) 2 else 1
        for (n in step..words.length + step - 1 step step) {
            box.setText(words.take(n))
            box.setSelection(minOf(n, words.length))
            pass(20)
            frame(ms * step)
        }
    }

    /** The camera app has made a photograph: a picture of the demo files takes its place in the note. */
    protected fun photographed(note: NoteActivity) {
        val asked = org.robolectric.Shadows.shadowOf(note).nextStartedActivityForResult
        @Suppress("DEPRECATION") val uri = asked.intent.getParcelableExtra<android.net.Uri>(android.provider.MediaStore.EXTRA_OUTPUT)!!
        app.contentResolver.openOutputStream(uri)!!.use { o -> File(common, "photo.jpg").inputStream().use { it.copyTo(o) } }
        note.activityResultRegistry.dispatchResult(asked.requestCode, android.app.Activity.RESULT_OK, android.content.Intent())
        until("the photo in the note") {
            allViews().any { it is android.widget.ImageView && it.contentDescription == w(R.string.nt_photo) && it.drawable != null }
        }
        settle()
    }

    private val words = mapOf(
        "doors" to listOf("Двери", "Doors", "门", "Puertas"),
        "note" to listOf("Перенести розетку: 30 см от двери", "Move the socket: 30 cm from the door", "移动插座：离门 30 厘米", "Mover el contacto: a 30 cm de la puerta"),
        "who" to listOf("Электрик", "Electrician", "电工", "Electricista"),
    )

    /** What is written in the notes, and what a layer of the plan is called, in the language of the pictures. */
    protected fun said(key: String) = words.getValue(key)[listOf("ru", "en", "zh", "es").indexOf(lang)]

    protected fun box(hint: Int) = allViews().filterIsInstance<android.widget.EditText>().first { it.hint == w(hint) }

    protected val MainActivity.sheet: DxfCanvasView get() = findViewById(R.id.dxfCanvasView)

    /** The finger over the drawing, from place to place of the drawing. */
    protected fun Film.over(c: DxfCanvasView, vararg way: Pair<Double, Double>, steps: Int = 12, ms: Int = 50, wait: Int = 0, up: Boolean = true) =
        drag(c, way.map { c.pixel(Point2(it.first, it.second)) }, steps, ms, wait, up)

    /** The view of the drawing goes to another place. */
    protected fun Film.pan(c: DxfCanvasView, to: RectBounds, frames: Int, ms: Int = 50) {
        val a = c.visibleArea()
        for (i in 1..frames) {
            val t = i / frames.toDouble()
            val k = t * t * (3 - 2 * t)
            fun m(p: Double, q: Double) = p + (q - p) * k
            c.showArea(RectBounds(m(a.minX, to.minX), m(a.minY, to.minY), m(a.maxX, to.maxX), m(a.maxY, to.maxY)))
            pass(30)
            frame(ms)
        }
    }

    protected fun plan(name: String = "plan.dxf"): MainActivity = mainWith(put("plan/plan.dxf", "PLAN/$name")).get().also { on = it; settle(600) }

    /** What the finger has asked the core is answered and shown. */
    protected fun answered() = repeat(3) {
        var done = false
        LiveAnswers().ask(LiveAnswers.Stroke(), passing = false, {}) { done = true }
        until("the finger has its answers") { done }
        worked()
        settle(60)
    }

    /** The pages of a PDF as the program of the system shows them. */
    protected class Pages(file: File) : PdfSource {
        private val pages: List<android.graphics.Bitmap>
        init {
            val at = File(file.path + "_pages").apply { deleteRecursively(); mkdirs() }
            check(ProcessBuilder("pdftoppm", "-r", "150", "-png", file.path, "$at/p").start().waitFor() == 0)
            pages = at.listFiles()!!.sortedBy { it.name }.map { android.graphics.BitmapFactory.decodeFile(it.path) }
        }
        override val count get() = pages.size
        override fun size(page: Int) = pages[page].width * 72f / 150 to pages[page].height * 72f / 150
        override fun draw(page: Int, into: android.graphics.Bitmap, at: android.graphics.Matrix) {
            val m = android.graphics.Matrix().apply { setScale(72f / 150, 72f / 150); postConcat(at) }
            android.graphics.Canvas(into).drawBitmap(pages[page], m, android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG))
        }
        override fun close() = Unit
    }
}
