// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface
import android.widget.EditText
import android.widget.TextView
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.shadows.ShadowDialog
import kotlin.concurrent.thread

/** What is poured at one go on the screen: a joint is tried and set, the list tells the pours, the joint is turned round and goes. */
class PourScreenTest : ScreenTest() {

    private val dialog get() = (ShadowDialog.getLatestDialog() as? androidx.appcompat.app.AlertDialog)?.takeIf { it.isShowing }
    private fun boxes(): List<EditText> = dialog?.window?.let { views(it.decorView) }.orEmpty().filterIsInstance<EditText>()
    private fun rows(): List<String> = dialog?.listView?.adapter?.let { a -> List(a.count) { a.getItem(it).toString() } }.orEmpty()
    private fun touch(row: Int) = dialog!!.listView.performItemClick(null, row, 0)

    private fun Viewer3dActivity.ask(op: String, build: JSONObject.() -> Unit): JSONObject {
        var found = JSONObject()
        thread { found = model.read(op, build).getOrThrow() }.join()
        return found
    }

    /** The list of the pours: the legend over the model has the same words. */
    private fun pours(screen: Viewer3dActivity) {
        val words = screen.getString(R.string.pour_title)
        fun buttons() = views(screen).filterIsInstance<TextView>().filter { it.isClickable && it.isShown && it.text.toString() == words }
        val before = buttons().size
        // the panel comes, or goes when it was there: then it is asked for once more
        val edit = screen.findViewById<android.view.View>(R.id.actionIfcEdit)
        edit.performClick()
        until("the panel comes or goes; ${screen.banner}") { buttons().size != before }
        if (buttons().size < before) {
            edit.performClick()
            until("the panel is there again; ${screen.banner}") { buttons().size >= before }
        }
        pass(200)
        buttons().last().performClick()
        until("the pours are told; ${screen.banner}") { rows().size > 3 }
    }

    @Test
    fun aJointIsTriedSetTurnedRoundAndTakenOut() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        val slab = screen.ask("find") { put("selector", "IfcSlab").put("limit", 9) }.getJSONArray("items").getJSONObject(0).getString("guid")
        screen.edit { it.edit(slab, "lay_rebar", JSONObject().put("replace", true)) }
        ready(screen)
        pours(screen)
        assertTrue("${rows()}", rows()[0].startsWith("In all 5.88 m³, order 6.3 m³") && rows()[1].startsWith("1. Foundations\n3.30 m³, order 3.5 m³"))
        assertTrue("${rows()}", rows().last().startsWith("No joints yet"))
        dialog!!.dismiss()

        screen.onPicked(screen.privately<Viewer3dLoader.Loaded>("loaded").mesh.idOf(slab)!!)
        worked()
        // the tools of what is chosen come when the model has told about it
        until("the slab has the tool; ${screen.banner}") { views(screen).filterIsInstance<TextView>().any { it.isClickable && it.text.toString() == screen.getString(R.string.joint_add) } }
        press(screen, R.string.joint_add)
        press(screen, R.string.ed_move_numbers)
        until("the place is asked") { boxes().isNotEmpty() }
        assertEquals(listOf("2", "1.5"), boxes().take(2).map { it.text.toString() })
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the outcome is there: ${rows()}; ${screen.banner}") { rows().any { it.startsWith("The joint stands at x 2.00") } }
        assertTrue("${rows()}", rows().any { it.startsWith("The bars are lapped at the joint: ") } && rows().any { it.startsWith("Agree the place") })
        val before = screen.ask("pours") {}
        assertEquals("nothing is done yet", 0, before.getJSONArray("joints").length())
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the joint is there; ${screen.banner}") { screen.ask("pours") {}.getJSONArray("joints").length() == 1 }
        ready(screen)
        val after = screen.ask("pours") {}
        assertEquals(before.getInt("count") + 1, after.getInt("count"))
        assertEquals(before.getDouble("concrete"), after.getDouble("concrete"), 0.0011)

        pours(screen)
        assertTrue("${rows()}", rows().any { it.startsWith("2. Foundations, part 2 of 2\n") && it.endsWith("after pour 1") })
        val joint = rows().indexOfFirst { it.startsWith("Construction joint 1: stop end 0.60 m²\nBars that go through: ") }
        assertTrue("${rows()}", joint > 0)
        touch(joint)
        until("what there is to do with it") { rows().size == 3 }
        touch(1)
        until("the other side is first; ${screen.banner}") { screen.ask("pours") {}.getJSONArray("joints").getJSONObject(0).getString("first") == "high" }
        ready(screen)

        // in colours, with a legend by the numbers of the pours, whatever was lit up before
        screen.privately<kotlin.Lazy<ModelQuestions.Host>>("questionsHost\$delegate").value.lightUp(listOf(slab), "lit")
        until("the slab is lit") { screen.banner == "lit" }
        ready(screen)
        pours(screen)
        answer(DialogInterface.BUTTON_POSITIVE)
        until("the legend is there") { views(screen).filterIsInstance<TextView>().any { it.isShown && it.text.toString() == "Pours 1 + 2" } }
        assertTrue(views(screen).filterIsInstance<TextView>().any { it.isShown && it.text.toString() == screen.getString(R.string.pour_joints) })

        // for other programs, and told when that is out of date
        fun more() {
            pours(screen)
            answer(DialogInterface.BUTTON_NEUTRAL)
            until("more") { rows().size == 2 }
        }
        more()
        assertEquals(screen.getString(R.string.pour_write), rows()[1])
        touch(1)
        until("the groups are there; ${screen.banner}") { screen.ask("pours") {}.optJSONObject("written")?.optBoolean("same") == true }
        ready(screen)
        pours(screen)
        touch(rows().indexOfFirst { it.startsWith("Construction joint 1") })
        until("what there is to do with it") { rows().size == 3 }
        touch(2)
        until("the joint is gone; ${screen.banner}") { screen.ask("pours") {}.getJSONArray("joints").length() == 0 }
        ready(screen)
        pours(screen)
        answer(DialogInterface.BUTTON_NEUTRAL)
        until("it is told that the groups are old") { rows().getOrNull(1) == screen.getString(R.string.pour_stale) }
        assertFalse(rows()[0].isEmpty())
    }

    @Test
    fun thePoursAreToldInRussian() {
        val say = Words("values-ru").say
        val p = Pours(
            JSONObject(
                """{"count":2,"concrete":10.067,"order":10.6,"waste":5,"written":{"count":2,"same":false},"pours":[
                {"no":1,"what":"floor","part":{"n":1,"of":2},"storey":"Этаж 1","level":0,"concrete":5.033,"order":5.3,"classes":[{"class":"B25","concrete":5.033}],
                 "formwork":{"soffit":33.065,"side":11.862,"stop_ends":0.648},"bars":422,"steel":620.8,"after":[],"elements":[{"guid":"a"}]},
                {"no":2,"what":"posts","storey":null,"level":3.1,"concrete":5.034,"order":5.3,"classes":[{"class":null,"concrete":5.034}],"formwork":{},"steel":0,"after":[1],"elements":[]}],
                "joints":[{"guid":"j","name":"Construction joint 2","area":0.648,"bars":66,"stand_out":5.059,"cuts":["a"],"problem":"parts_nothing"},{"guid":"k","name":"Ось 3","area":1,"bars":0,"cuts":[]}],
                "no_material":[{"kind":"stair","count":1,"guids":["s"]}]}""",
            ),
            say,
        )
        assertTrue(p.stale)
        assertEquals(
            listOf(
                "Всего 10.07 м³, заказать 10.6 м³ (запас 5 %)",
                "1. Плиты и балки над: Этаж 1, часть 1 из 2\n5.03 м³, заказать 5.3 м³, B25\nопалубка 45.6 м², арматура 621 кг",
                "2. Колонны и стены, 3.100\n5.03 м³, заказать 5.3 м³\nпосле захватки 1",
                "\u26A0 Лестницы и пандусы: 1. Материал не указан, поэтому в счёт не вошли",
                "Рабочие швы",
                "Рабочий шов 2: отсечка 0.65 м²\nСтержней через шов: 66, самый длинный выпуск 5.06 м\n\u26A0 Пока ничего не разделяет: стены соединены в другом месте, нужен ещё один шов",
                "Ось 3: отсечка 1.00 м²",
            ),
            p.lines().map { it.text.replace('\u00A0', ' ') },
        )
        val o = JointOutcome(
            JSONObject("""{"joint":{"at":[7.8,7.6],"long":7.4,"cuts":5,"moved":1.65,"why":{"reason":"joint_near_joint","details":{"joint":"Construction joint 1"}}},"rebar":{"laid":1043,"created":58,"deleted":8,"kg":{"before":1594.9,"after":1612.77}},"checks":{"rebar_check":{"new":[]}}}"""),
            say,
        )
        assertFalse(o.hurts)
        assertEquals(
            listOf(
                "Шов встанет в точке x 7.80, y 7.60, длина 7.40 м, проходит через элементов: 5",
                "Сдвинут на 1.65 м, потому что там нельзя: слишком близко Рабочий шов 1: стержням не хватит места на нахлёст",
                "Стержни у шва соединены внахлёст: на 50 шт. больше, стали 1,612.8 кг вместо 1,594.9 кг",
                "Место шва согласуйте с проектировщиком",
            ),
            o.lines.map { it.text.replace('\u00A0', ' ') },
        )
    }
}
