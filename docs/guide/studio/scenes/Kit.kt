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

    protected fun storey(n: Int) = when (lang) { "ru" -> "Этаж $n"; "en" -> "Storey $n"; "zh" -> "${n}层"; "th" -> "ชั้น $n"; else -> "Nivel $n" }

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

    /** The house with its bars, as if another program had made it: SIKKATU lays the bars of its houses itself. */
    protected fun concrete(): Viewer3dActivity = viewer(put("rebar/house.ifc", "REBAR/house.ifc"))

    /** What the core calls the elements of a selector: the name and the GlobalId of each. */
    protected fun named(selector: String): Map<String, String> {
        val session = (on as Viewer3dActivity).privately<Long>("session")
        val a = ApiReply.data(CadBridge.api("""{"op":"find","session":$session,"selector":"$selector","limit":100000,"max_reply_bytes":0}""", false)).getJSONArray("items")
        return (0 until a.length()).map { a.getJSONObject(it) }.associate { it.optString("name") to it.getString("guid") }
    }

    protected fun positive() = (org.robolectric.shadows.ShadowDialog.getLatestDialog() as androidx.appcompat.app.AlertDialog).getButton(android.app.AlertDialog.BUTTON_POSITIVE)

    protected fun neutral() = (org.robolectric.shadows.ShadowDialog.getLatestDialog() as androidx.appcompat.app.AlertDialog).getButton(android.app.AlertDialog.BUTTON_NEUTRAL)

    /** The last thing that was asked for has its answer: another dialog than before is open. */
    private var answered: android.app.Dialog? = null
    protected fun dialog() {
        until("a dialog") { org.robolectric.shadows.ShadowDialog.getLatestDialog().let { it != null && it !== answered && it.isShowing && it is androidx.appcompat.app.AlertDialog } }
        answered = org.robolectric.shadows.ShadowDialog.getLatestDialog()
        worked()
        settle(500)
    }

    protected fun drawn() {
        until("the sheets are drawn", 180) { texts().none { it == w(R.string.sh_busy) } && texts().any { it.startsWith(w(R.string.sh_bars_all, 0).substringBefore(":").substringBefore("：")) } }
        settle(1500); Thread.sleep(800); settle(1500)
    }

    /** The row of the first sheet with a slab, a beam or a column, by the name that the sheets have for it. */
    protected fun sheetOf(k: String): android.widget.TextView {
        val word = SHEETS.getValue(k)[at]
        return allViews().filterIsInstance<android.widget.TextView>().first { it.isShown && it.isClickable && Regex("^\\S+\\s+" + word).containsMatchIn(it.text) }
    }

    /** The word for a kind of element, and the name that the house with bars has for one of its elements. */
    protected fun kind(k: String): String = KINDS.getValue(k)[at]
    protected fun called(k: String): String = NAMES.getValue(k)[at]
    private val at get() = listOf("ru", "en", "zh", "es", "th").indexOf(lang)

    /** An element is selected, as the row of a list does it: a second touch at one place would choose what lies behind. */
    protected fun select(guid: String) {
        val v = on as Viewer3dActivity
        val mesh = v.privately<Any>("loaded").privately<MeshModel>("mesh")
        val id = mesh.elements.first { mesh.guidOf(it.id) == guid }.id
        Viewer3dActivity::class.java.getDeclaredMethod("select", Int::class.java).apply { isAccessible = true }.invoke(v, id)
        settle(500)
        worked()
        settle(300)
    }

    /** One walks through the house to a place of it, round what stands in the way, and looks where one goes. [ms]: of a frame. */
    protected fun Film.walk(x: Double, y: Double, z: Double, step: Double = 0.13, ms: Int = 50) {
        val g = scene3d!!
        val w = g.privately<Walker?>("walker")!!
        val c = centre
        val way = g.privately<WalkPlan>("walkPlan").world.Steps().way(doubleArrayOf(w.x, w.y, w.z), doubleArrayOf(x - c[0], y - c[1], z - c[2])) ?: error("no way to $x, $y, $z")
        val p = listOf(doubleArrayOf(w.x, w.y, w.z)) + way
        val far = p.zipWithNext { a, b -> Math.hypot(b[0] - a[0], b[1] - a[1]) }
        val whole = far.sum()
        fun at(s: Double): DoubleArray {
            var left = s.coerceIn(0.0, whole)
            for ((i, d) in far.withIndex()) {
                if (left <= d || i == far.lastIndex) return DoubleArray(3) { k -> p[i][k] + (p[i + 1][k] - p[i][k]) * if (d > 0) (left / d).coerceAtMost(1.0) else 1.0 }
                left -= d
            }
            return p.last()
        }
        var s = 0.0
        var pitch = w.pitch
        while (s < whole) {
            s += step
            val q = at(s)
            val on = at(s + 1.3)
            if (Math.hypot(on[0] - q[0], on[1] - q[1]) > 0.25) {
                val want = Math.toDegrees(Math.atan2(on[0] - q[0], on[1] - q[1]))
                val turn = ((want - w.heading) % 360.0 + 540.0) % 360.0 - 180.0
                w.put(q, w.heading + turn.coerceIn(-7.0, 7.0))
                pitch += ((on[2] - q[2]) * 12.0 - pitch) * 0.15
            } else w.put(q, w.heading)
            w.look(0.0, pitch - w.pitch)
            frame(ms)
        }
    }

    /** One stands and turns to a side of the model: 0 is its Y, 90 its X. */
    protected fun Film.turn(to: Double, frames: Int, up: Double = 0.0, ms: Int = 50) {
        val w = scene3d!!.privately<Walker?>("walker")!!
        val from = w.heading
        val right = ((to - from) % 360.0 + 540.0) % 360.0 - 180.0
        val high = w.pitch
        for (i in 1..frames) {
            val t = i / frames.toDouble()
            val k = t * t * (3 - 2 * t)
            w.look(from + right * k - w.heading, high + (up - high) * k - w.pitch)
            frame(ms)
        }
    }

    /** One walks: metres of the model, and degrees that one looks to, 0 along Y. */
    protected fun stand(x: Double, y: Double, z: Double, heading: Double) {
        val w = scene3d!!.privately<Walker?>("walker")!!
        w.put(doubleArrayOf(x - centre[0], y - centre[1], z - centre[2]), heading)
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
        until("a list for \"$words\"") { allViews().any { it is android.widget.ListView } }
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

    private val KINDS = mapOf("column" to listOf("колонна", "column", "柱", "columna", "เสา"))
    private val NAMES = mapOf(
        "bem" to listOf("Балка", "Beam", "梁", "Trabe", "คาน"),
        "col" to listOf("Колонна", "Column", "柱", "Columna", "เสา"),
        "slb" to listOf("Плита", "Slab", "楼板", "Losa", "พื้น"),
        "ftg" to listOf("Фундамент", "Footing", "基础", "Zapata", "ฐานราก"),
        "str" to listOf("Лестница", "Stair", "楼梯", "Escalera", "บันได"),
    )

    private val SHEETS = mapOf(
        "slb" to listOf("Плита", "Slab", "板\\s*[A-Z]", "Losa", "แผ่นพื้น"),
        "bem" to listOf("Балк", "Beam", "梁\\s*[A-Z]", "Trabe", "คาน"),
        "col" to listOf("Колонн", "Column", "柱\\s*[A-Z]", "Columna", "เสา"),
    )

    private val words = mapOf(
        "doors" to listOf("Двери", "Doors", "门", "Puertas", "ประตู"),
        "note" to listOf("Перенести розетку: 30 см от двери", "Move the socket: 30 cm from the door", "移动插座：离门 30 厘米", "Mover el contacto: a 30 cm de la puerta", "ย้ายปลั๊ก: ห่างประตู 30 ซม."),
        "who" to listOf("Электрик", "Electrician", "电工", "Electricista", "ช่างไฟฟ้า"),
    )

    /** What is written in the notes, and what a layer of the plan is called, in the language of the pictures. */
    protected fun said(key: String) = words.getValue(key)[listOf("ru", "en", "zh", "es", "th").indexOf(lang)]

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

    /** The pages of a set of drawings: large and many, so only the one that is looked at is made. */
    protected class Sheets(private val file: File) : PdfSource {
        private val sizes: List<Pair<Float, Float>>
        private val kept = HashMap<Int, android.graphics.Bitmap>()
        init {
            val said = ProcessBuilder("pdfinfo", "-l", "999", file.path).start().inputStream.reader().readText()
            sizes = Regex("Page\\s+\\d+ size:\\s+([\\d.]+) x ([\\d.]+)").findAll(said).map { it.groupValues[1].toFloat() to it.groupValues[2].toFloat() }.toList()
        }
        override val count get() = sizes.size
        override fun size(page: Int) = sizes[page]
        override fun draw(page: Int, into: android.graphics.Bitmap, at: android.graphics.Matrix) {
            val b = kept.getOrPut(page) {
                if (kept.size > 3) kept.clear()
                val to = File.createTempFile("page", "")
                check(ProcessBuilder("pdftoppm", "-r", "100", "-png", "-singlefile", "-f", "${page + 1}", "-l", "${page + 1}", file.path, to.path).start().waitFor() == 0)
                android.graphics.BitmapFactory.decodeFile(to.path + ".png").also { File(to.path + ".png").delete(); to.delete() }
            }
            val m = android.graphics.Matrix().apply { setScale(72f / 100, 72f / 100); postConcat(at) }
            android.graphics.Canvas(into).drawBitmap(b, m, android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG))
        }
        override fun close() = kept.clear()
    }
}
