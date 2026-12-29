// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.view.View
import java.io.File
import org.junit.Test

/** The scenes of the clips. */
class Clips : Kit() {
    @Test
    fun play() {
        speak()
        scene("loads") {
            val v = viewer(house(File(data, "house")))
            until("button") { v.findViewById<View>(R.id.btnLoads).visibility == View.VISIBLE }
            caption("loads1")
            hold(500)
            tap(v.findViewById<View>(R.id.btnLoads), 500) {
                next(v, LoadsActivity::class.java)
                shows(w(R.string.loads_weighs, "").trim())
                settle(800)
            }
            val all = pose()
            look(700, 1400f, 90f, 776f, 485f)
            hold(2300)
            look(600)
            hold(300)
            caption("loads2")
            tap(R.string.loads_m_loads, 700) { settle(900) }
            tap(button(storey(2)), 200) { settle(900) }
            fly(doubleArrayOf(all[0], all[1] - 2.0, all[2] + 1.2, 205.0, 38.0, all[5] * 0.62), 26, 50)
            hold(700)
            caption("loads3")
            touchAt(13.3, 3.5, 4.3, 300)
            look(700, 1400f, 90f, 776f, 485f)
            hold(2600)
            look(600)
            hold(200)
            caption("loads4")
            tap(R.string.loads_m_way, 100) { settle(900) }
            fly(doubleArrayOf(all[0], all[1], all[2], 225.0, 20.0, all[5] * 0.8), 40, 50)
            running(30, 50)
        }
        scene("section") {
            viewer(put("furnished/house.ifc", "HOUSE/house.ifc"))
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2], 35.0, 24.0, all[5] * 0.85))
            caption("section1")
            hold(350)
            fly(doubleArrayOf(all[0], all[1], all[2] - 0.5, 35.0, 42.0, all[5] * 0.72), 12, 50)
            slide(R.id.sectionSeek, 1f, 0.66f, 16, 60, 500)
            slide(R.id.sectionSeek, 0.66f, 0.455f, 10, 60, 900)
            seek(R.id.sectionSeek, 1f)
            settle(200)
            caption("section2")
            tap(view(R.id.btnLook), 350)
            tap(R.string.look_cut_along, 300) { settle(500); closePanel() }
            slide(R.id.cutSeek, 0.5f, 0.27f, 12, 60, 200)
            fly(doubleArrayOf(all[0], all[1], all[2] - 0.5, 58.0, 16.0, all[5] * 0.7), 12, 50)
            hold(500)
            caption("section3")
            tap(view(R.id.btnLook), 100)
            fly(aside(doubleArrayOf(all[0], all[1], all[2] - 0.5, 50.0, 20.0, all[5] * 0.82), 6.5), 8, 50)
            tap(R.string.look_c_storey, 1000) { settle(700) }
            tap(R.string.look_c_material, 1400) { settle(700) }
        }
        scene("analysis") {
            val v = viewer(house(File(data, "house")))
            until("button") { v.findViewById<View>(R.id.btnResults).visibility == View.VISIBLE }
            v.findViewById<View>(R.id.btnResults).performClick()
            next(v, ResultsActivity::class.java)
            shows(w(R.string.results_said))
            settle(900)
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2], 215.0, 24.0, all[5] * 0.86))
            caption("analysis1")
            hold(900)
            look(600, 1400f, 760f, 776f, 485f)
            hold(2000)
            look(500)
            hold(100)
            caption("analysis2")
            tap(R.string.results_m_shape, 300) { settle(1200) }
            fly(doubleArrayOf(all[0], all[1], all[2] + 1.0, 215.0, 16.0, all[5] * 0.68), 16, 50)
            for (i in 1..2) tap(R.string.results_more, 500) { settle(900) }
            hold(300)
            caption("analysis3")
            tap(R.string.results_m_bars, 300) { settle(1200) }
            tap(storey(2), 200) { settle(900) }
            fly(doubleArrayOf(all[0], all[1], all[2] + 2.0, 215.0, 34.0, all[5] * 0.6), 14, 50)
            hold(1100)
            caption("analysis4")
            tap(R.string.results_m_slabs, 300) { settle(1200) }
            fly(doubleArrayOf(all[0], all[1] - 0.5, all[2] + 1.0, 215.0, 52.0, all[5] * 0.56), 12, 50)
            hold(1400)
        }
        scene("compare") {
            put("versions/house-1.ifc", "HOUSE/house-1.ifc")
            val v = viewer(put("versions/house-2.ifc", "HOUSE/house-2.ifc"))
            v.findViewById<View>(R.id.actionIfcEdit).performClick()
            settle()
            button(R.string.cmp_title).performClick()
            next(v, CompareActivity::class.java)
            settle(400)
            button("house-1.ifc").performClick()
            until("the picture") { on.privately<MeshModel?>("mesh") != null }
            settle(900)
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2], 225.0, 26.0, all[5] * 0.8))
            caption("compare1")
            hold(700)
            fly(doubleArrayOf(all[0] - 2.5, all[1] - 1.0, all[2] + 2.2, 235.0, 40.0, all[5] * 0.5), 18, 50)
            hold(400)
            tap(R.string.cmp_was, 650) { settle(500) }
            tap(R.string.cmp_now, 650) { settle(500) }
            tap(R.string.cmp_both, 400) { settle(500) }
            caption("compare2")
            look(600, 1400f, 560f, 776f, 485f)
            hold(2300)
        }
        scene("compare2") {
            mainWith(put("plan/plan-old.dxf", "PLAN/plan-1.dxf")).pause().stop().destroy()
            forget()
            val m = mainWith(put("plan/plan.dxf", "PLAN/plan-2.dxf")).get()
            on = m
            m.findViewById<View>(R.id.actionMeasure).performClick()
            settle()
            button(R.string.cmp_title).performClick()
            next(m, CompareActivity::class.java)
            settle(400)
            button("plan-1.dxf").performClick()
            until("the picture") { on.privately<DxfCanvasView?>("canvas") != null }
            settle(900)
            caption("compare3")
            hold(1000)
            tap(allViews().filterIsInstance<android.widget.TextView>().first { it.isClickable && "600" in it.text }, 2200) { settle(900) }
        }
        scene("takeoff") {
            viewer(put("furnished/house.ifc", "HOUSE/house.ifc"))
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2] - 0.5, 35.0, 24.0, all[5] * 0.75))
            caption("takeoff1")
            hold(300)
            tap(view(R.id.actionIfcEdit), 400)
            tap(R.string.ifc_takeoff, 500) { until("the list") { allViews().any { it is android.widget.ListView } }; settle(300) }
            look(600, 0f, 60f, 1500f, 937f)
            hold(1500)
            val list = allViews().filterIsInstance<android.widget.ListView>().last()
            for (i in 1..14) { list.scrollListBy(34); settle(30); frame(50) }
            hold(700)
            look(500)
            hold(100)
            caption("takeoff2")
            row("250", 900) { settle(700); if (on.findViewById<View>(R.id.sidePanel).isShown) closePanel() }
            hold(700)
            caption("takeoff3")
            view(R.id.actionIfcEdit).performClick(); settle()
            tap(R.string.ifc_takeoff, 250) { until("the list") { allViews().any { it is android.widget.ListView } }; settle(300) }
            tap(R.string.takeoff_save, 1900) { settle(300) }
        }
        scene("clash") {
            val v = viewer(put("furnished/house.ifc", "PIPES/house.ifc"))
            view(R.id.actionIfcEdit).performClick(); settle()
            button(R.string.clash_title).performClick()
            next(v, ClashActivity::class.java)
            until("the picture") { on.privately<MeshModel?>("mesh") != null }
            settle(1500)
            caption("clash1")
            hold(900)
            tap("350", 1100) { settle(1500) }
            val move = button(w(R.string.clash_do, "").split(':', '：')[0])
            look(600, 1240f, 480f, 936f, 585f)
            caption("clash2")
            hold(1700)
            look(500)
            hold(100)
            tap(move, 1500) { until("it is moved") { texts().none { w(R.string.clash_busy) in it } }; settle(2500) }
        }
        scene("ids") {
            val v = viewer(put("furnished/house.ifc", "PIPES/house.ifc"))
            view(R.id.actionIfcEdit).performClick(); settle()
            button(R.string.ids_title).performClick()
            next(v, RequirementsActivity::class.java)
            settle(800)
            button(R.string.ids_basic).performClick()
            settle(3500)
            caption("ids1")
            hold(1000)
            tap("19", 1200) { settle(1200) }
            tap(w(R.string.ids_fix, "ThermalTransmittance", 19), 500) { settle(400) }
            val b = allViews().filterIsInstance<android.widget.EditText>().firstOrNull()
            if (b != null) type(b, "1.1", 160)
            val ok = (org.robolectric.shadows.ShadowDialog.getLatestDialog() as androidx.appcompat.app.AlertDialog).getButton(android.app.AlertDialog.BUTTON_POSITIVE)
            tap(ok, 1300) { settle(3000) }
        }
        scene("draw") {
            val m = plan()
            m.sheet.showArea(RectBounds(13500.0, 6500.0, 27500.0, 17700.0)); settle(200)
            caption("draw1")
            hold(300)
            tap(view(R.id.actionMeasure), 350)
            tap(R.string.tool_trim, 350)
            over(m.sheet, 24230.0 to 17100.0, 24230.0 to 14000.0, 24230.0 to 11000.0, 24230.0 to 8300.0, steps = 7, wait = 200)
            answered()
            hold(800)
            caption("draw2")
            tap(R.string.ed_close, 150)
            view(R.id.actionMeasure).performClick(); settle(200)
            tap(R.string.tool_dimension, 250)
            over(m.sheet, 24000.0 to 14500.0, 24600.0 to 14500.0, 25500.0 to 14500.0, steps = 8, wait = 200)
            answered()
            hold(300)
            tap(R.string.ed_apply, 700) { answered() }
            tap(R.string.ed_close, 150)
            caption("draw3")
            pan(m.sheet, RectBounds(11150.0, 10700.0, 16950.0, 14400.0), 10)
            val at = Point2(12600.0 + 700 * Math.cos(1.0), 12600.0 + 700 * Math.sin(1.0))
            val p = m.sheet.pixel(at)
            val r = rect(m.sheet)
            ev("to", "x" to r[0] + p.first, "y" to r[1] + p.second, "ms" to 450)
            ev("press", "ms" to 160)
            m.onCanvasTap(at.x, at.y, 60.0)
            answered()
            ev("release")
            settle(400)
            hold(1100)
            tap(R.string.lc_make, 1500) { answered(); settle(400) }
        }
        scene("edit") {
            viewer(put("furnished/house.ifc", "HOUSE/house.ifc"))
            seek(R.id.sectionSeek, 0.455f); settle(500)
            stand(view(20.3, 14.4, 0.3, 215.0, 45.0, 17.0))
            caption("edit1")
            view(R.id.actionIfcEdit).performClick(); settle(300)
            button(R.string.ifc_palette).performClick(); settle(600)
            hold(500)
            tap(palette("furniture"), 400) { settle(300) }
            tap(allViews().first { it.isClickable && it.contentDescription == palette("furniture", "sofa") }, 500) { settle(300) }
            tap(R.string.ifc_place, 300) { settle(500) }
            val g = scene3d!!
            val c = on.privately<Any>("laying").privately<DoubleArray>("cursor")
            val a = spot(c[0], c[1], 0.0); val b = spot(22.3, 17.0, 0.0)
            drag(g, listOf(a[0] to a[1], b[0] to b[1]), 14, 50, 200)
            tap("+90", 300)
            tap(R.string.ifc_place, 700) { ready(on as Viewer3dActivity); settle(500) }
            view(R.id.btnCloseProps).performClick(); settle(300)
            caption("edit2")
            seek(R.id.sectionSeek, 0.512f); settle(400)
            view(R.id.actionIfcEdit).performClick(); settle(300)
            button(R.string.ifc_palette).performClick(); settle(600)
            tap(palette("vent"), 400) { settle(300) }
            tap(allViews().first { it.isClickable && it.contentDescription == palette("vent", "run_duct_rect") }, 400) { settle(300) }
            val boxes = allViews().filterIsInstance<android.widget.EditText>()
            boxes[0].setText("0.4"); boxes[1].setText("0.25"); settle(100)
            hold(200)
            tap(R.string.ifc_place, 250) { settle(500) }
            val z = on.privately<Any>("laying").privately<Double>("z")
            for ((x, y) in listOf(18.4 to 18.9, 18.4 to 13.4, 23.2 to 13.4)) {
                val q = spot(x, y, z)
                val r = rect(g)
                ev("to", "x" to r[0] + q[0], "y" to r[1] + q[1], "ms" to 400)
                ev("press", "ms" to 140)
                touch(g, android.view.MotionEvent.ACTION_DOWN, q[0], q[1])
                pass(40)
                touch(g, android.view.MotionEvent.ACTION_UP, q[0], q[1])
                drained(g)
                settle(700)
                ev("release")
                frame(250)
            }
            tap(R.string.ifc_route_done, 400) { ready(on as Viewer3dActivity); settle(500); view(R.id.btnCloseProps).performClick(); settle(300) }
            val now = pose()
            fly(doubleArrayOf(now[0], now[1], now[2] + 1.0, now[3] + 14, now[4] - 14, now[5] * 0.8), 14, 50)
            hold(900)
        }
        scene("paper") {
            PdfSource.open = { Pages(it) }
            val m = plan()
            caption("paper1")
            hold(300)
            tap(view(R.id.actionMeasure), 350)
            tap(R.string.pl_open, 350)
            row(w(R.string.pl_model), 500) { answered(); settle(400) }
            tap("A4", 450) { settle(200) }
            row("A3", 400) { answered(); settle(300) }
            val box = allViews().filterIsInstance<android.widget.EditText>().first()
            tap(box, 200)
            type(box, "100", 160)
            answered()
            hold(300)
            val tools = MainActivity::class.java.getDeclaredMethod("getTools").apply { isAccessible = true }.invoke(m) as SheetTools
            val sheet = tools.active!!.privately<PlotPlan>("plan").pages.first().area
            val from = Point2((sheet.minX + sheet.maxX) / 2, (sheet.minY + sheet.maxY) / 2)
            over(m.sheet, from.x to from.y, 11000.0 to 7600.0, steps = 14, wait = 200)
            answered()
            hold(300)
            tap(R.string.pl_make, 1300) {
                next(m, PdfActivity::class.java)
                until("its pages") { texts().any { Regex("\\d+/\\d+").matches(it) } }
                settle(1500)
                Thread.sleep(500)
                settle(500)
            }
        }
        scene("notes") {
            val m = plan()
            m.sheet.showArea(RectBounds(33000.0, -1500.0, 45500.0, 8500.0)); settle(200)
            caption("notes1")
            hold(300)
            tap(view(R.id.actionMeasure), 350)
            tap(R.string.nt_title, 350)
            tap(R.string.nt_new, 350)
            tap(R.string.nt_cloud, 250)
            over(m.sheet, 38600.0 to 5700.0, 43000.0 to 3000.0, steps = 12, wait = 200)
            settle(200)
            caption("notes2")
            tap(R.string.nt_write, 400) { next(m, NoteActivity::class.java); settle(700) }
            val note = on as NoteActivity
            type(box(R.string.nt_text), said("note"))
            tap(R.string.nt_camera, 700) {
                photographed(note)
                settle(500)
            }
            type(box(R.string.nt_nobody), said("who"))
            hold(300)
            tap(R.string.nt_save, 1500) {
                until("the note is saved") { note.isFinishing }
                on = m
                settle(900)
            }
        }
        scene("sketch") {
            val m = mainWith(put("sketch/sketch.dxf", "SKETCH/sketch.dxf")).get()
            on = m
            settle(600)
            m.sheet.showArea(RectBounds(1500.0, 2500.0, 19000.0, 15500.0)); settle(300)
            caption("sketch1")
            hold(200)
            tap(view(R.id.actionMeasure), 350)
            tap(R.string.s0198, 350)
            tap(R.string.sk_room, 350)
            over(m.sheet, 14850.0 to 4000.0, 18400.0 to 9000.0, steps = 12, wait = 100)
            settle(200)
            hold(400)
            tap(R.string.ed_add, 400) { settle(300) }
            row(w(R.string.sk_kind_terrace), 1300) { worked(); settle(500); closePanel(); m.sheet.showArea(RectBounds(1500.0, 2500.0, 19000.0, 15500.0)); settle(500) }
        }
        scene("sketch2") {
            val m = mainWith(put("sketch/variants.dxf", "SKETCH/variants.dxf")).get()
            on = m
            settle(900)
            caption("sketch2")
            hold(900)
            tap(R.string.an_answer, 500) { settle(500) }
            val stars = allViews().filter { it.isClickable && (it.contentDescription ?: "").toString().contains("5") }
            tap(stars[4], 500) { settle(300) }
            tap(R.string.an_choose, 700) { settle(300) }
            tap(view(R.id.panelClose), 1500) { settle(500) }
        }
        scene("sketch3") {
            viewer(house(File(data, "house")))
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2], 222.0, 20.0, all[5] * 0.9))
            caption("sketch3")
            hold(300)
            fly(doubleArrayOf(all[0], all[1], all[2], 178.0, 24.0, all[5] * 0.8), 30, 50)
            hold(900)
        }
        scene("walk") {
            viewer(put("furnished/house.ifc", "HOUSE/house.ifc"))
            caption("walk1")
            hold(300)
            tap(view(R.id.btnWalk), 300) { settle(900); repeat(4) { draw3d(scene3d!!); settle(300) } }
            stand(21.4, -7.0, -0.1, 0.0)
            hold(400)
            walk(21.4, 0.8, 0.0)
            caption("walk2")
            walk(20.6, 10.4, 0.0)
            turn(-50.0, 20)
            hold(500)
            caption("walk3")
            walk(7.4, 10.9, 3.2)
            turn(62.0, 24)
            hold(900)
        }
        scene("rebar") {
            concrete()
            val all = pose()
            stand(doubleArrayOf(all[0], all[1], all[2] - 0.5, 215.0, 24.0, all[5] * 0.8))
            caption("rebar1")
            hold(400)
            tap(view(R.id.btnLook), 350)
            tap(R.string.bars_diameter, 300) { settle(900); closePanel() }
            fly(doubleArrayOf(all[0], all[1], all[2] - 0.5, 240.0, 30.0, all[5] * 0.55), 24, 60)
            hold(300)
            caption("rebar2")
            select(named("IfcReinforcingBar").entries.first { it.key.startsWith(called("bem") + " 12") }.value)
            frame(200)
            fly(view(13.3, 2.1, 3.1, 215.0, 22.0, 5.5), 20, 50)
            hold(1700)
            caption("rebar3")
            select(named("IfcSlab").getValue(called("slb") + " 1"))
            view(R.id.actionIfcEdit).performClick(); settle(300)
            hold(300)
            tap(R.string.lay_title, 200) { dialog() }
            row(w(R.string.lay_change), 300) { dialog() }
            val step = allViews().filterIsInstance<android.widget.EditText>().first { it.isShown }
            tap(step, 200)
            type(step, "120", 160)
            tap(positive(), 200) { dialog() }
            hold(1700)
            tap(positive(), 300) { worked(); settle(1500); worked(); settle(900) }
            closePanel()
            hold(1500)
        }
        scene("sheets") {
            PdfSource.open = { Sheets(it) }
            val v = concrete()
            view(R.id.actionIfcEdit).performClick(); settle(300)
            button(R.string.sh_title).performClick()
            next(v, SheetsActivity::class.java)
            settle(900); worked(); settle(900)
            caption("sheets1")
            hold(700)
            tap(R.string.sh_kzh, 900) { settle(900); dialog() }
            tap(positive(), 300) { drawn() }
            caption("sheets2")
            for (n in listOf("slb", "bem", "col")) sheetOf(n).let { r ->
                intoSight(r); settle(200)
                tap(r, 1500) { settle(1200); Thread.sleep(600); settle(900) }
            }
        }
        scene("site") {
            concrete()
            view(R.id.actionIfcEdit).performClick(); settle(300)
            caption("site1")
            tap(R.string.site_title, 700) { dialog() }
            row(called("bem") + " 1", 500) { dialog() }
            row(w(R.string.site_steps, 4).substringBefore("4"), 200) { worked(); settle(1200) }
            fly(view(8.7, 2.1, 2.45, 205.0, 28.0, 6.8), 16, 50)
            hold(700)
            repeat(3) { tap(R.string.site_next, 1300) { worked(); settle(900) } }
            caption("site2")
            tap(R.string.site_to_checks, 700) { dialog() }
            val l = allViews().filterIsInstance<android.widget.ListView>().last()
            tap(l.getChildAt(0), 1200) { l.performItemClick(l.getChildAt(0), 0, 0); dialog() }
            row("\u2713", 1200) { dialog() }
        }
    }
}
