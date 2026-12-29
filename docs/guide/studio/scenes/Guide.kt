// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.view.MotionEvent
import android.view.View
import android.widget.EditText
import android.widget.ListView
import android.widget.TextView
import java.io.File
import org.junit.Test

/**
 * The pictures of the guide: one screen each, with the places that its steps speak of. A picture that `texts.toml` does not
 * name is left out. The places are numbered from 0 in the order in which [still] gets them.
 */
class Guide : Kit() {
    private fun page(name: String, make: () -> Unit) {
        if (!wanted(name)) return
        forget()
        noCopies()
        try {
            make()
        } catch (e: Throwable) {
            println("BROKEN $lang/$name: ${e.message?.take(600)}")
            e.stackTrace.filter { "Guide" in it.className || "Kit" in it.className }.take(4).forEach { println("   at $it") }
            runCatching { still("broken_$name") }
        }
    }

    /** A finger over the drawing, from place to place of it; [up]: it is lifted at the end. */
    private fun draw(c: DxfCanvasView, vararg way: Pair<Double, Double>, up: Boolean = true) {
        val at = way.map { c.pixel(Point2(it.first, it.second)) }
        touch(c, MotionEvent.ACTION_DOWN, at[0].first, at[0].second)
        settle(60)
        for ((a, z) in at.zipWithNext()) for (s in 1..8) {
            pass(16)
            touch(c, MotionEvent.ACTION_MOVE, a.first + (z.first - a.first) * s / 8, a.second + (z.second - a.second) * s / 8)
            settle(40)
        }
        if (up) touch(c, MotionEvent.ACTION_UP, at.last().first, at.last().second)
        settle(120)
    }

    private fun open(panel: Int, vararg buttons: Int) {
        view(panel).performClick()
        settle(300)
        for (b in buttons) {
            button(b).also { intoSight(it) }.performClick()
            settle(400)
        }
    }

    /** A button by its name, scrolled into sight. */
    private fun b(id: Int): View = button(id).also { intoSight(it); settle(60) }
    private fun b(words: String): View = button(words, exact = true).also { intoSight(it); settle(60) }

    /** The box on the drawing with these corners, in pixels of the screen. */
    private fun box(c: DxfCanvasView, x0: Double, y0: Double, x1: Double, y1: Double): FloatArray {
        val r = rect(c)
        val a = c.pixel(Point2(x0, y1))
        val z = c.pixel(Point2(x1, y0))
        return floatArrayOf(r[0] + a.first, r[1] + a.second, z.first - a.first, z.second - a.second)
    }

    /** A place of the model, as wide as [w] pixels. */
    private fun place(x: Double, y: Double, z: Double, w: Float = 90f): FloatArray {
        val r = rect(scene3d!!)
        val p = spot(x, y, z)
        return floatArrayOf(r[0] + p[0] - w / 2, r[1] + p[1] - w / 2, w, w)
    }

    /** The knob of a slider that stands at [k]. */
    private fun knob(id: Int, k: Float): FloatArray = rect(view(id)).let { floatArrayOf(it[0] + it[2] * k - 40, it[1] + it[3] / 2 - 40, 80f, 80f) }

    private fun list(): ListView {
        until("a list") { allViews().any { it is ListView } }
        settle(300)
        return allViews().filterIsInstance<ListView>().last()
    }

    private fun rowOf(words: String): View {
        val l = list()
        if ((0 until l.childCount).none { v -> views(l.getChildAt(v)).filterIsInstance<TextView>().any { words in it.text } }) {
            l.setSelectionFromTop((0 until l.adapter.count).first { words in l.adapter.getItem(it).toString() }, l.height / 2)
            settle(200)
        }
        return (0 until l.childCount).map { l.getChildAt(it) }.first { v -> views(v).filterIsInstance<TextView>().any { words in it.text } }
    }

    private fun pickRow(words: String) {
        val v = rowOf(words)
        val l = list()
        val n = l.getPositionForView(v)
        l.performItemClick(v, n, l.adapter.getItemId(n))
        settle(400)
    }

    private fun furnished(): Viewer3dActivity = viewer(put("furnished/house.ifc", "HOUSE/house.ifc"))

    private fun MainActivity.tap(x: Double, y: Double, tol: Double = 60.0) {
        onCanvasTap(x, y, tol)
        worked()
        settle(500)
    }

    /** Touches the model where this point of it is. */
    private fun touchModel(x: Double, y: Double, z: Double) {
        val g = scene3d!!
        val p = spot(x, y, z)
        g.pick(p[0], p[1])
        drained(g)
        draw3d(g)
        settle(600)
    }

    @Test
    fun play() {
        speak()
        page("start") {
            on = main().get()
            settle(300)
            still("start", view(R.id.languageButton), view(R.id.openButton), view(R.id.actionFile))
        }
        page("screen") {
            plan()
            still(
                "screen", view(R.id.openButton), view(R.id.actionFile), view(R.id.actionLayers), view(R.id.actionMeasure), view(R.id.actionTexts),
                view(R.id.actionSettings), view(R.id.btnUndo), view(R.id.btnScaleCorner), view(R.id.scaleCorner),
            )
        }
        page("files") {
            plan()
            open(R.id.actionFile)
            still("files", b(R.string.ed_new_title), b(R.string.ifc_new_model), b(R.string.s0355), b(R.string.s0357))
            still("save", b(R.string.ed_save_dxf), b(R.string.ed_save_dwg))
        }
        page("select") {
            val m = plan()
            m.sheet.showArea(RectBounds(9000.0, 6300.0, 21000.0, 15800.0)); settle(200)
            m.tap(11200.0, 10750.0)
            val c = m.sheet
            still("select", box(c, 10250.0, 9000.0, 12150.0, 11600.0), view(R.id.sidePanel))
            still("actions", b(R.string.ed_move), b(R.string.ed_copy), b(R.string.ed_rotate), b(R.string.ed_delete), view(R.id.btnUndo))
        }
        page("move") {
            val m = plan()
            m.sheet.showArea(RectBounds(6500.0, 6300.0, 19500.0, 16700.0)); settle(200)
            m.tap(11200.0, 10750.0)
            b(R.string.ed_move).performClick()
            settle(400)
            draw(m.sheet, 11200.0 to 10300.0, 14200.0 to 11600.0)
            still("move", button(R.string.ed_apply), button(R.string.s0134))
        }
        page("layers") {
            plan()
            open(R.id.actionLayers)
            // the layers stand in the order of their names, another one in each language: the doors, or else the first that can be seen
            val seen = allViews().filterIsInstance<android.widget.CheckBox>().filter { rect(it)[1] < 1000 }
            still("layers", seen.firstOrNull { it.text.startsWith(said("doors")) } ?: seen[4], b(R.string.s0172), b(R.string.c30_sheets), b(R.string.ui_fit_drawing))
        }
        page("measure") {
            val m = plan()
            m.sheet.showArea(RectBounds(-500.0, -500.0, 13000.0, 10300.0)); settle(200)
            open(R.id.actionMeasure, R.string.s0184)
            draw(m.sheet, 1900.0 to 3350.0, 1860.0 to 3265.0)
            draw(m.sheet, 12600.0 to 3350.0, 12740.0 to 3265.0)
            settle(400)
            still("measure", box(m.sheet, 1700.0, 3100.0, 2000.0, 3400.0), box(m.sheet, 12600.0, 3100.0, 12900.0, 3400.0), view(R.id.metaChip))
        }
        page("draw") {
            val m = plan()
            m.sheet.showArea(RectBounds(17000.0, 3000.0, 33000.0, 15800.0)); settle(200)
            open(R.id.actionMeasure, R.string.s0198)
            still("drawpanel", b(R.string.ed_type_LINE), button(R.string.ed_type_RECT), button(R.string.ed_type_SMARTPEN))
            b(R.string.ed_type_RECT).performClick()
            settle(300)
            draw(m.sheet, 25200.0 to 8200.0, 29200.0 to 12200.0)
            still("draw", box(m.sheet, 25200.0, 8200.0, 29200.0, 12200.0), button(R.string.ed_add), button(R.string.s0134))
        }
        page("trim") {
            val m = plan()
            m.sheet.showArea(RectBounds(13500.0, 6500.0, 27500.0, 17700.0)); settle(200)
            open(R.id.actionMeasure, R.string.tool_trim)
            draw(m.sheet, 24230.0 to 17100.0, 24230.0 to 14000.0, 24230.0 to 10900.0, up = false)
            answered()
            still("trim", box(m.sheet, 23900.0, 10900.0, 25200.0, 17100.0), button(R.string.tool_extend), button(R.string.ed_close))
        }
        page("dimension") {
            val m = plan()
            m.sheet.showArea(RectBounds(13500.0, 6500.0, 27500.0, 17700.0)); settle(200)
            open(R.id.actionMeasure, R.string.tool_dimension)
            draw(m.sheet, 24000.0 to 14500.0, 24600.0 to 14500.0, 25900.0 to 14500.0)
            answered()
            still(
                "dimension", box(m.sheet, 23800.0, 13900.0, 24200.0, 15100.0), box(m.sheet, 25600.0, 13900.0, 26200.0, 15100.0),
                button(R.string.ed_apply),
            )
        }
        page("circle") {
            val m = plan()
            m.sheet.showArea(RectBounds(11150.0, 10700.0, 16950.0, 14400.0)); settle(200)
            m.tap(12600.0 + 700 * Math.cos(1.0), 12600.0 + 700 * Math.sin(1.0))
            val r = b(R.string.lc_make)
            still("circle", box(m.sheet, 11900.0, 11900.0, 13300.0, 13300.0), r)
        }
        page("many") {
            val m = plan()
            m.sheet.showArea(RectBounds(9500.0, 9000.0, 19500.0, 17000.0)); settle(200)
            open(R.id.actionMeasure, R.string.tool_group)
            draw(m.sheet, 11300.0 to 14000.0, 12000.0 to 12500.0, 14000.0 to 11200.0)
            answered()
            settle(400)
            still("many", box(m.sheet, 11300.0, 11200.0, 14000.0, 14000.0), button(R.string.tool_group_actions))
        }
        page("cmpplan") {
            mainWith(put("plan/plan-old.dxf", "PLAN/plan-1.dxf")).pause().stop().destroy()
            forget()
            val m = mainWith(put("plan/plan.dxf", "PLAN/plan-2.dxf")).get()
            on = m
            open(R.id.actionMeasure)
            button(R.string.cmp_title).performClick()
            next(m, CompareActivity::class.java)
            settle(400)
            still("cmpchoose", button(R.string.cmp_pick), button("plan-1.dxf"))
            button("plan-1.dxf").performClick()
            until("the picture") { on.privately<DxfCanvasView?>("canvas") != null }
            settle(900)
            val row = allViews().filterIsInstance<TextView>().first { it.isClickable && "600" in it.text }
            row.performClick()
            settle(1200)
            val again = allViews().filterIsInstance<TextView>().first { it.isClickable && "600" in it.text }
            still("cmpplan", button(R.string.cmp_both), again, button(R.string.takeoff_save))
        }
        page("notes") {
            val m = plan()
            m.sheet.showArea(RectBounds(33000.0, -1500.0, 45500.0, 8500.0)); settle(200)
            open(R.id.actionMeasure, R.string.nt_title, R.string.nt_new, R.string.nt_cloud)
            draw(m.sheet, 38600.0 to 5700.0, 41000.0 to 4000.0, 43000.0 to 3000.0)
            still("noteplace", button(R.string.nt_cloud), box(m.sheet, 38600.0, 3000.0, 43000.0, 5700.0), button(R.string.nt_write))
            button(R.string.nt_write).performClick()
            next(m, NoteActivity::class.java)
            settle(700)
            val note = on as NoteActivity
            box(R.string.nt_text).setText(said("note"))
            button(R.string.nt_camera).performClick()
            settle(200)
            photographed(note)
            box(R.string.nt_nobody).setText(said("who"))
            still(
                "note", box(R.string.nt_text), button(R.string.nt_camera), button(R.string.nt_record), box(R.string.nt_nobody),
                button(R.string.nt_save),
            )
            button(R.string.nt_save).performClick()
            until("the note is saved") { note.isFinishing }
            on = m
            settle(900)
            open(R.id.actionMeasure, R.string.nt_title)
            val row = allViews().filterIsInstance<TextView>().last { said("note") in it.text }.parent.parent as View
            still("notelist", row, button(R.string.nt_report), button(R.string.nt_share))
            forget()
            File(ApiRuntime.apiDir(app), "PLAN/plan.bcf").delete()
        }
        page("paper") {
            PdfSource.open = { Pages(it) }
            val m = plan()
            open(R.id.actionMeasure, R.string.pl_open)
            pickRow(w(R.string.pl_model))
            answered()
            settle(400)
            button("A4").performClick()
            settle(200)
            pickRow("A3")
            answered()
            val e = allViews().filterIsInstance<EditText>().first()
            e.requestFocus()
            e.setText("100")
            answered()
            settle(300)
            val tools = MainActivity::class.java.getDeclaredMethod("getTools").apply { isAccessible = true }.invoke(m) as SheetTools
            fun sheet() = tools.active!!.privately<PlotPlan>("plan").pages.first().area
            val a = sheet()
            draw(m.sheet, (a.minX + a.maxX) / 2 to (a.minY + a.maxY) / 2, 11000.0 to 7600.0)
            answered()
            settle(300)
            val f = sheet()
            still("paper", e, button("A3"), box(m.sheet, f.minX, f.minY, f.maxX, f.maxY), button(R.string.pl_make))
            button(R.string.pl_make).performClick()
            next(m, PdfActivity::class.java)
            until("its pages") { texts().any { Regex("\\d+/\\d+").matches(it) } }
            settle(1500)
            Thread.sleep(500)
            settle(500)
            still("pdf", button(R.string.pl_save), button(R.string.pl_print), button(R.string.pl_share))
        }
        page("texts") {
            plan()
            open(R.id.actionTexts)
            button(R.string.ui_extract).performClick()
            worked()
            settle(1500)
            val v = arrayOf(b(R.string.ui_extract), b(R.string.ui_export_json), b(R.string.ui_load_json), button(w(R.string.ui_save_dxf_lang, "EN")))
            still("texts", *v)
        }
        page("three") {
            val v = viewer(house(File(data, "house")))
            until("button") { v.findViewById<View>(R.id.btnResults).visibility == View.VISIBLE }
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2], 222.0, 20.0, all[5] * 0.86))
            settle(300)
            still(
                "three", view(R.id.btnFiles), view(R.id.btnFit), view(R.id.btnLook), view(R.id.btnLoads), view(R.id.btnResults),
                view(R.id.actionIfcEdit), view(R.id.btnTexts), view(R.id.btnSettings), view(R.id.sectionSeek), view(R.id.btnWalk),
            )
        }
        page("section") {
            furnished()
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2] - 0.5, 35.0, 42.0, all[5] * 0.72))
            seek(R.id.sectionSeek, 0.455f)
            settle(700)
            still("section", knob(R.id.sectionSeek, 0.455f), view(R.id.btnCut))
            seek(R.id.sectionSeek, 1f)
            settle(200)
            view(R.id.btnLook).performClick(); settle(300)
            b(R.string.look_cut_along).performClick(); settle(600)
            seek(R.id.cutSeek, 0.27f); settle(500)
            stand(aside(doubleArrayOf(all[0], all[1], all[2] - 0.5, 50.0, 20.0, all[5] * 0.82), 6.5))
            settle(300)
            b(R.string.look_cut_flip); settle(100)
            still("cut", button(R.string.look_cut_wall), button(R.string.look_cut_along), button(R.string.look_cut_off), knob(R.id.cutSeek, 0.27f))
            b(R.string.look_c_storey).performClick(); settle(900)
            val only = allViews().filterIsInstance<TextView>().filter { it.isClickable && it.text.toString() == w(R.string.look_only) }
            b(R.string.look_c_storey)
            still("look", button(R.string.look_c_storey), button(R.string.look_c_material), only.first(), view(R.id.lookLegend))
        }
        page("props") {
            furnished()
            seek(R.id.sectionSeek, 0.455f); settle(500)
            stand(view(20.3, 14.4, 0.3, 215.0, 45.0, 17.0)); settle(200)
            touchModel(22.9, 13.6, 0.5)
            still("props", place(22.9, 13.6, 0.5, 200f), view(R.id.propTitle), view(R.id.btnCloseProps))
        }
        page("measure3") {
            furnished()
            seek(R.id.sectionSeek, 0.455f); settle(500)
            stand(view(20.3, 14.4, 0.3, 215.0, 45.0, 17.0)); settle(200)
            open(R.id.actionIfcEdit, R.string.s0184)
            val g = scene3d!!
            for ((x, y) in listOf(17.6 to 15.2, 23.0 to 15.2)) {
                val q = spot(x, y, 0.02)
                touch(g, MotionEvent.ACTION_DOWN, q[0], q[1])
                settle(400)
                touch(g, MotionEvent.ACTION_MOVE, q[0] + 2, q[1] + 1)
                settle(400)
                touch(g, MotionEvent.ACTION_UP, q[0] + 2, q[1] + 1)
                drained(g)
                settle(700)
            }
            still("measure3", place(17.6, 15.2, 0.02), place(23.0, 15.2, 0.02), view(R.id.bannerText))
        }
        page("new3") {
            on = main().get()
            settle(300)
            open(R.id.actionFile)
            button(R.string.ifc_new_model).performClick()
            settle(400)
            val e = allViews().filterIsInstance<EditText>()
            still("new3", e[0], e[1], positive())
        }
        page("newplan") {
            on = main().get()
            settle(300)
            open(R.id.actionFile)
            button(R.string.ed_new_title).performClick()
            settle(400)
            val flags = allViews().filterIsInstance<android.widget.CheckBox>()
            still("newplan", allViews().filterIsInstance<EditText>().first(), flags.last(), positive())
        }
        page("editpanel") {
            furnished()
            val all = pose()
            stand(aside(doubleArrayOf(all[0], all[1], all[2], 222.0, 20.0, all[5] * 0.9), 6.5))
            open(R.id.actionIfcEdit)
            still("editpanel", b(R.string.ifc_add_wall), b(R.string.ifc_add_storey), b(R.string.ifc_spaces), button(R.string.ifc_palette))
            still(
                "editpanel2", b(R.string.ifc_takeoff), button(R.string.cmp_title), button(R.string.clash_title), button(R.string.ids_title),
                button(R.string.ed_undo), b(R.string.ifc_save),
            )
            b(R.string.ifc_add_wall).performClick()
            settle(400)
            val e = allViews().filterIsInstance<EditText>()
            fun two(a: View, z: View) = rect(a).let { p -> rect(z).let { q -> floatArrayOf(p[0], p[1], q[0] + q[2] - p[0], p[3]) } }
            still("wall", two(e[0], e[1]), two(e[2], e[3]), e[4], positive())
        }
        page("palette") {
            furnished()
            seek(R.id.sectionSeek, 0.455f); settle(500)
            stand(view(20.3, 14.4, 0.3, 215.0, 45.0, 17.0)); settle(200)
            open(R.id.actionIfcEdit, R.string.ifc_palette)
            settle(500)
            button(palette("furniture")).performClick()
            settle(300)
            val sofa = allViews().first { it.isClickable && it.contentDescription == palette("furniture", "sofa") }
            still("palette", button(palette("furniture")), sofa, b(R.string.ifc_all_classes))
            sofa.performClick(); settle(300)
            positive().performClick(); settle(500)
            val g = scene3d!!
            val c = on.privately<Any>("laying").privately<DoubleArray>("cursor")
            val from = spot(c[0], c[1], 0.0); val to = spot(22.3, 17.0, 0.0)
            touch(g, MotionEvent.ACTION_DOWN, from[0], from[1]); settle(60)
            for (i in 1..8) {
                touch(g, MotionEvent.ACTION_MOVE, from[0] + (to[0] - from[0]) * i / 8, from[1] + (to[1] - from[1]) * i / 8)
                settle(60)
            }
            touch(g, MotionEvent.ACTION_UP, to[0], to[1]); settle(300)
            still("placing", place(22.3, 17.0, 0.4, 170f), button("+90"), button(R.string.ifc_place))
        }
        page("route") {
            furnished()
            seek(R.id.sectionSeek, 0.512f); settle(500)
            stand(view(20.3, 14.4, 0.3, 215.0, 45.0, 17.0)); settle(200)
            open(R.id.actionIfcEdit, R.string.ifc_palette)
            settle(500)
            button(palette("vent")).performClick(); settle(300)
            allViews().first { it.isClickable && it.contentDescription == palette("vent", "run_duct_rect") }.performClick(); settle(300)
            val e = allViews().filterIsInstance<EditText>()
            e[0].setText("0.4"); e[1].setText("0.25")
            positive().performClick(); settle(500)
            val g = scene3d!!
            val z = on.privately<Any>("laying").privately<Double>("z")
            val way = listOf(18.4 to 18.9, 18.4 to 13.4, 23.2 to 13.4)
            for ((x, y) in way) {
                val q = spot(x, y, z)
                touch(g, MotionEvent.ACTION_DOWN, q[0], q[1]); pass(40)
                touch(g, MotionEvent.ACTION_UP, q[0], q[1])
                drained(g); settle(700)
            }
            still("route", place(18.4, 18.9, z), place(18.4, 13.4, z), place(23.2, 13.4, z), button(R.string.ifc_route_done))
        }
        page("takeoff") {
            furnished()
            open(R.id.actionIfcEdit, R.string.ifc_takeoff)
            list()
            still("takeoff", rowOf(w(R.string.takeoff_waste_change)), rowOf("200"), button(R.string.takeoff_save), button(R.string.ifc_f_storey))
        }
        page("cmpmodel") {
            put("versions/house-1.ifc", "HOUSE/house-1.ifc")
            val v = viewer(put("versions/house-2.ifc", "HOUSE/house-2.ifc"))
            open(R.id.actionIfcEdit)
            button(R.string.cmp_title).performClick()
            next(v, CompareActivity::class.java)
            settle(400)
            button("house-1.ifc").performClick()
            until("the picture") { on.privately<MeshModel?>("mesh") != null }
            settle(900)
            val all = pose()
            stand(doubleArrayOf(all[0] - 2.5, all[1] - 1.0, all[2] + 2.2, 235.0, 40.0, all[5] * 0.5))
            settle(200)
            still("cmpmodel", button(R.string.cmp_was), button("600"), button(R.string.takeoff_save))
        }
        page("clash") {
            val v = viewer(put("furnished/house.ifc", "PIPES/house.ifc"))
            open(R.id.actionIfcEdit)
            button(R.string.clash_title).performClick()
            next(v, ClashActivity::class.java)
            until("the picture") { on.privately<MeshModel?>("mesh") != null }
            settle(1500)
            button("350").performClick()
            settle(1500)
            still("clash", button("350"), button(w(R.string.clash_do, "").split(':', '：')[0]), button(R.string.clash_accept), button(R.string.takeoff_save))
        }
        page("ids") {
            val v = viewer(put("furnished/house.ifc", "PIPES/house.ifc"))
            open(R.id.actionIfcEdit)
            button(R.string.ids_title).performClick()
            next(v, RequirementsActivity::class.java)
            settle(800)
            still("idschoose", button(R.string.ids_basic))
            button(R.string.ids_basic).performClick()
            settle(3500)
            button("19").performClick()
            settle(1200)
            still("ids", button("19"), button(w(R.string.ids_fix, "ThermalTransmittance", 19)))
        }
        page("sketch") {
            val m = mainWith(put("sketch/sketch.dxf", "SKETCH/sketch.dxf")).get()
            on = m
            settle(600)
            m.sheet.showArea(RectBounds(1500.0, 2500.0, 19000.0, 15500.0)); settle(300)
            open(R.id.actionMeasure, R.string.s0198)
            still(
                "sketchtools", b(R.string.sk_plot), button(R.string.sk_room), button(R.string.sk_door), button(w(R.string.sk_storey_n, 2)),
                button(R.string.sk_check), button(R.string.sk_send),
            )
            button(R.string.sk_room).performClick(); settle(300)
            draw(m.sheet, 14850.0 to 4000.0, 18400.0 to 9000.0)
            settle(300)
            still("sketchroom", box(m.sheet, 14800.0, 4000.0, 18400.0, 9000.0), button(R.string.ed_add))
        }
        page("variants") {
            val m = mainWith(put("sketch/variants.dxf", "SKETCH/variants.dxf")).get()
            on = m
            settle(900)
            button(R.string.an_answer).performClick()
            settle(500)
            val stars = allViews().filter { it.isClickable && (it.contentDescription ?: "").toString().contains("5") }
            stars[4].performClick(); settle(300)
            button(R.string.an_choose).performClick(); settle(300)
            val s = allViews().filter { it.isClickable && (it.contentDescription ?: "").toString().contains("5") }
            val r = rect(s[0]); val z = rect(s[4])
            still("variants", floatArrayOf(r[0], r[1], z[0] + z[2] - r[0], r[3]), button(R.string.an_chosen), button(R.string.an_remark), button(R.string.an_send))
        }
        page("loads") {
            val v = viewer(house(File(data, "house")))
            until("button") { v.findViewById<View>(R.id.btnLoads).visibility == View.VISIBLE }
            v.findViewById<View>(R.id.btnLoads).performClick()
            next(v, LoadsActivity::class.java)
            shows(w(R.string.loads_weighs, "").trim())
            settle(1000)
            val all = pose()
            still("loads", button(R.string.loads_m_bear), button(R.string.loads_m_loads), button(R.string.loads_m_way))
            b(R.string.loads_m_loads).performClick(); settle(1000)
            b(storey(2)).performClick(); settle(900)
            stand(doubleArrayOf(all[0], all[1] - 2.0, all[2] + 1.2, 205.0, 38.0, all[5] * 0.62)); settle(300)
            touchModel(13.3, 3.5, 4.3)
            settle(500)
            still("loads2", place(13.3, 3.5, 4.3, 130f), b(storey(2)))
        }
        page("results") {
            val v = viewer(house(File(data, "house")))
            until("button") { v.findViewById<View>(R.id.btnResults).visibility == View.VISIBLE }
            v.findViewById<View>(R.id.btnResults).performClick()
            next(v, ResultsActivity::class.java)
            shows(w(R.string.results_said))
            settle(1000)
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2], 215.0, 24.0, all[5] * 0.86)); settle(300)
            still("results", button(R.string.results_m_used), button(R.string.results_m_shape), button(R.string.results_m_bars), button(R.string.results_m_slabs))
            b(R.string.results_m_shape).performClick(); settle(1200)
            repeat(2) { b(R.string.results_more).performClick(); settle(900) }
            stand(doubleArrayOf(all[0], all[1], all[2] + 1.0, 215.0, 16.0, all[5] * 0.68)); settle(400)
            still("results2", b(R.string.results_more), button(R.string.results_less))
            b(R.string.results_m_bars).performClick(); settle(1200)
            b(storey(2)).performClick(); settle(900)
            stand(doubleArrayOf(all[0], all[1], all[2] + 2.0, 215.0, 34.0, all[5] * 0.6)); settle(400)
            val moment = button(R.string.results_f_moment).also { intoSight(it, top = true); settle(100) }
            still("results3", moment, button(R.string.results_f_shear), button(storey(2), exact = true))
            b(R.string.results_m_slabs).performClick(); settle(1200)
            stand(doubleArrayOf(all[0], all[1] - 0.5, all[2] + 1.0, 215.0, 52.0, all[5] * 0.56)); settle(400)
            still("results4")
        }
        page("settings") {
            put("sketch/variants.dxf", "SKETCH/variants.dxf")
            house(File(data, "house"))
            put("plan/plan.dxf", "PLAN/plan.dxf")
            on = main().get()
            settle(300)
            open(R.id.actionSettings)
            still("settings", b(R.string.inbox_title), button(R.string.api_menu_row), button(R.string.ui_link_tg_chat))
        }
        newer()
    }

    // ---------------------------------------------------------------- since 1.6.0

    /** The field of a form under these words. */
    private fun field(words: String): View {
        val label = allViews().filterIsInstance<TextView>().first { it !is EditText && it.isShown && it.text.toString().startsWith(words) }
        val p = label.parent as android.view.ViewGroup
        return (p.indexOfChild(label) + 1 until p.childCount).map { p.getChildAt(it) }.first { v -> v is EditText || v is android.widget.Spinner || views(v).any { it is EditText } }
    }

    private fun type(words: String, value: String) {
        val v = field(words)
        (v as? EditText ?: views(v).filterIsInstance<EditText>().first()).setText(value)
        settle(150)
    }

    /** The row of the panel "Find element" that begins with [words]. */
    private fun found(words: String): View = allViews().filterIsInstance<TextView>().first { it.isShown && it.isClickable && "\n" in it.text && it.text.startsWith(words) }

    private fun search(words: String) {
        open(R.id.btnLook, R.string.find_title)
        allViews().filterIsInstance<EditText>().first { it.isShown }.setText(words)
        settle(500)
        worked()
        settle(400)
    }

    private fun outdoors(x: Double, y: Double, z: Double, heading: Double) {
        stand(x, y, z, heading)
        settle(300)
        draw3d(scene3d!!)
        settle(300)
    }

    private fun newer() {
        page("walk") {
            furnished()
            view(R.id.btnWalk).performClick()
            settle(900)
            repeat(4) { draw3d(scene3d!!); settle(300) }
            still("walk", view(R.id.walkPad))
            outdoors(22.6, 10.2, 0.0, 300.0)
            still("walk2", view(R.id.walkPlace), view(R.id.btnWalkStorey), view(R.id.btnWalkRooms), view(R.id.btnWalkThrough), view(R.id.btnWalkOut))
        }
        page("find") {
            concrete()
            search(kind("column"))
            val e = allViews().filterIsInstance<EditText>().first { it.isShown }
            fun row() = allViews().filterIsInstance<TextView>().first { it.isShown && it.isClickable && "\n" in it.text }
            row().performClick()
            settle(900)
            worked()
            settle(500)
            still("find", e, button(w(R.string.find_storey, w(R.string.find_all))), row())
        }
        page("bars") {
            concrete()
            open(R.id.btnLook)
            b(R.string.bars_diameter).performClick()
            settle(900)
            val all = pose()
            stand(aside(doubleArrayOf(all[0], all[1], all[2] - 1.0, 215.0, 28.0, all[5] * 0.6), 4.0))
            settle(300)
            still("bars", b(R.string.bars_diameter), button(R.string.bars_position), button(R.string.bars_face), view(R.id.lookLegend))
            val bar = named("IfcReinforcingBar").entries.first { it.key.startsWith(called("bem")) }
            closePanel()
            select(bar.value)
            still("barcard", view(R.id.propTitle), view(R.id.btnOther))
        }
        page("lay") {
            concrete()
            select(named("IfcSlab").getValue(called("slb") + " 1"))
            open(R.id.actionIfcEdit, R.string.lay_title)
            dialog()
            pickRow(w(R.string.lay_change))
            dialog()
            val fields = allViews().filterIsInstance<EditText>().filter { it.isShown }
            fields[0].setText("120")
            settle(200)
            still("lay", allViews().filterIsInstance<android.widget.Spinner>().first { it.isShown }, fields[0], positive())
            positive().performClick()
            dialog()
            still("laid", list(), positive())
        }
        page("size") {
            concrete()
            select(named("IfcSlab").getValue(called("slb") + " 1"))
            open(R.id.actionIfcEdit, R.string.cc_sizes)
            dialog()
            val e = allViews().filterIsInstance<EditText>().first { it.isShown }
            e.setText("160")
            settle(200)
            still("size", e, positive())
            positive().performClick()
            dialog()
            still("sized", list(), positive())
        }
        page("barcheck") {
            concrete()
            open(R.id.actionIfcEdit, R.string.barc_tool)
            dialog()
            still("barcheck", list().getChildAt(0), neutral())
            list().let { l -> l.performItemClick(l.getChildAt(0), 0, 0) }
            dialog()
            list().let { l -> l.performItemClick(l.getChildAt(0), 0, 0) }
            worked(); settle(1500)
            repeat(3) { draw3d(scene3d!!); worked(); settle(700) }
            still("barcheck2", view(R.id.bannerText))
        }
        page("barlist") {
            concrete()
            open(R.id.actionIfcEdit, R.string.st_title)
            dialog()
            still("barlist", rowOf("6 · "), positive(), neutral())
            pickRow("6 · ")
            worked(); settle(900)
            still("barlist2")
        }
        page("pours") {
            concrete()
            open(R.id.actionIfcEdit, R.string.pour_title)
            dialog()
            still("pours", list(), positive(), neutral())
            positive().performClick()
            until("the pours in colours") { view(R.id.lookLegend).isShown }
            worked(); settle(900)
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2] - 0.5, 215.0, 26.0, all[5] * 0.75))
            settle(300)
            still("pours2", view(R.id.lookLegend))
        }
        page("sheets") {
            PdfSource.open = { Sheets(it) }
            val v = concrete()
            open(R.id.actionIfcEdit, R.string.sh_title)
            next(v, SheetsActivity::class.java)
            settle(900); worked(); settle(900)
            button(R.string.sh_kzh).performClick()
            settle(900); worked()
            dialog()
            still("sheets", field(w(R.string.sh_code)), field(w(R.string.sh_drawn)))
            positive().performClick()
            drawn()
            val row = sheetOf("slb")
            intoSight(row)
            row.performClick()
            settle(1500); Thread.sleep(800); settle(800)
            intoSight(button(R.string.sh_pdf), top = true); settle(400)
            still("sheets2", button(R.string.sh_pdf), button(R.string.sh_zip), button(R.string.sh_stamp))
        }
        page("site") {
            concrete()
            open(R.id.actionIfcEdit, R.string.site_title)
            dialog()
            pickRow(called("bem") + " 1")
            dialog()
            still("site", rowOf(w(R.string.site_steps, 4).substringBefore("4")), rowOf(w(R.string.site_checks, "", "").substringBefore(":").substringBefore("：")), rowOf(w(R.string.site_report)))
            pickRow(w(R.string.site_steps, 4).substringBefore("4"))
            worked(); settle(1200)
            repeat(2) { button(R.string.site_next).performClick(); worked(); settle(900) }
            stand(view(8.7, 2.1, 2.45, 205.0, 28.0, 6.8)); settle(300)
            still("site2", button(R.string.site_next), button(R.string.site_to_checks))
            button(R.string.site_to_checks).performClick()
            dialog()
            list().let { l -> l.performItemClick(l.getChildAt(0), 0, 0) }
            dialog()
            still("site3", rowOf("\u2713"), rowOf("\u2717"))
        }
        page("walls") {
            plan()
            open(R.id.actionMeasure, R.string.tool_walls)
            worked(); settle(1500)
            still("walls", button(R.string.tool_walls_none), button(R.string.tool_walls_make))
        }
        page("sun") {
            concrete()
            open(R.id.actionIfcEdit, R.string.sun_title)
            dialog()
            val e = allViews().filterIsInstance<EditText>().filter { it.isShown }
            e[0].setText("2026-06-22"); e[1].setText("55.75"); e[2].setText("37.6")
            positive().performClick()
            dialog()
            still("sun", rowOf("1"))
        }
        page("pdfin") {
            on = main(viewOf(put("plan/plan.pdf", "PLAN/plan.pdf"))).get()
            dialog()
            still("pdfask", positive(), neutral())
            positive().performClick()
            dialog()
            still("pdfscale", allViews().filterIsInstance<EditText>().first { it.isShown }, positive())
            positive().performClick()
            opened("plan.dxf")
            settle(900); worked(); settle(900)
            view(R.id.panelClose).performClick(); settle(600)
            still("pdfmade")
        }
    }

}
