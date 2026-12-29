// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface
import android.view.View
import android.widget.TextView
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowDialog
import java.io.File
import kotlin.concurrent.thread

/** The bars of a slab on the site: put in step by step, looked at before the concrete comes, and told on paper. */
class SiteScreenTest : ScreenTest() {

    private val dialog get() = (ShadowDialog.getLatestDialog() as? androidx.appcompat.app.AlertDialog)?.takeIf { it.isShowing }
    private fun rows(): List<String> = dialog?.listView?.adapter?.let { a -> List(a.count) { a.getItem(it).toString().replace('\u00A0', ' ') } }.orEmpty()
    private fun touch(begins: String) = rows().indexOfFirst { it.startsWith(begins) }.let { i ->
        assertTrue("$begins in ${rows()}", i >= 0)
        dialog!!.listView.performItemClick(null, i, 0)
    }

    private fun Viewer3dActivity.ask(op: String, build: JSONObject.() -> Unit): JSONObject {
        var found = JSONObject()
        thread { found = model.read(op, build).getOrThrow() }.join()
        return found
    }

    /** The signs of the elements as the view draws them now. */
    private fun Viewer3dActivity.signs(): Map<String, Int> {
        val mesh = privately<Viewer3dLoader.Loaded>("loaded").mesh
        val t = privately<ViewerLook>("viewerLook").privately<LookTable?>("table") ?: return emptyMap()
        return mesh.elements.mapNotNull { e -> mesh.guidOf(e.id)?.let { it to t.signOf(e.id) } }.toMap()
    }

    private fun card(screen: Viewer3dActivity): List<String> = views(screen).filterIsInstance<TextView>().filter { it.isShown }.map { it.text.toString().replace('\u00A0', ' ') }

    @Test
    fun aSlabIsTiedStepByStepAndLookedAt() {
        val file = copyOf("rebar.ifc", "rebar.ifc")
        val screen = viewerWith(file).get()
        val slab = screen.ask("find") { put("selector", "IfcSlab").put("limit", 9) }.getJSONArray("items").getJSONObject(0).getString("guid")
        screen.edit { it.edit(slab, "lay_rebar", JSONObject().put("replace", true)) }
        ready(screen)
        // something is lit up on the screen: it is not in the way of the steps
        screen.privately<kotlin.Lazy<ModelQuestions.Host>>("questionsHost\$delegate").value.lightUp(listOf(slab), "lit")
        until("the slab is lit") { screen.banner == "lit" }
        ready(screen)
        screen.findViewById<View>(R.id.actionIfcEdit).performClick()
        press(screen, R.string.site_title)
        until("the elements are told; ${screen.banner}") { rows().size > 1 }
        assertTrue("${rows()}", rows()[0].startsWith("Elements ") && rows()[0].contains("Right 0, wrong 0"))
        touch("Foundation slab ")
        until("what there is to do; ${screen.banner}") { rows().any { it.startsWith("Assemble by steps") } }
        val made = screen.ask("site") { put("guid", slab).put("lang", "en").put("max_reply_bytes", 0) }
        val steps = VersionChanges.objects(made.getJSONArray("steps"))
        assertEquals("Assemble by steps: ${steps.size}", rows()[0])

        // step 1 has only the concrete, step 2 its own bars and nothing else
        touch("Assemble by steps")
        until("the card is there") { card(screen).any { it.endsWith("Step 1 of ${steps.size}. Formwork and spacers") } }
        press(screen, R.string.site_next)
        until("the second step") { card(screen).any { it.contains("Step 2 of ${steps.size}. Lower net") } }
        val now = VersionChanges.strings(steps[1].getJSONArray("guids"))
        val later = VersionChanges.strings(steps[2].getJSONArray("guids"))
        until("the bars of the step are lit; ${screen.signs().values.groupingBy { it }.eachCount()}") { screen.signs().let { s -> now.all { s[it] == LookTable.PAINTED } && later.all { s[it] == LookTable.HIDDEN } } }
        assertEquals(LookTable.PALE, screen.signs()[slab])
        press(screen, R.string.site_next)
        until("those of the step before stay") { screen.signs().let { s -> (now + later).all { s[it] == LookTable.PAINTED } } }

        // the checks: one is right, the next one comes by itself and is wrong: the note opens
        press(screen, R.string.site_to_checks)
        until("the checks are there") { rows().any { it.startsWith("\u25CB Diameter and class") } }
        assertTrue("the model is as usual again", screen.signs().let { s -> s.isEmpty() || s.values.none { it == LookTable.HIDDEN } })
        val all = rows().size
        touch("\u25CB Diameter and class")
        touch("\u2713 Right")
        until("the next check; ${screen.banner}") { dialog?.window?.let { views(it.decorView) }.orEmpty().filterIsInstance<TextView>().any { it.text.toString().endsWith("How many bars") } }
        touch("\u2717 Wrong")
        until("the list with both answers; ${rows()}") { rows().any { it.startsWith("\u2713 Diameter and class") } && rows().any { it.startsWith("\u2717 How many bars") } }
        assertEquals(all, rows().size)
        val note = shadowOf(screen).nextStartedActivity
        assertEquals(NoteActivity::class.java.name, note.component!!.className)
        val kept = VersionChanges.objects(screen.ask("notes") {}.getJSONArray("notes"))
        assertEquals(listOf("open", "resolved"), kept.map { it.getString("status") }.sorted())
        assertTrue(kept.first { it.getString("status") == "open" }.getString("title").endsWith("How many bars: wrong"))

        // the mark is taken back
        touch("\u2713 Diameter and class")
        touch("Take the answer back")
        until("nobody has looked at it") { rows().any { it.startsWith("\u25CB Diameter and class") } }

        // the report is on its way to a file
        answer(DialogInterface.BUTTON_POSITIVE)
        var name: String? = null
        until("a place is asked for; ${screen.banner}") { shadowOf(screen).nextStartedActivityForResult?.intent?.getStringExtra(android.content.Intent.EXTRA_TITLE)?.let { name = it }; name != null }
        assertTrue("$name", name!!.endsWith("_checks.pdf"))
        val pdf = File(screen.cacheDir, "site_report.pdf").readBytes()
        assertEquals("%PDF", String(pdf, 0, 4))
    }

    @Test
    fun whatAMistakeCostsComesFirstAndOldAnswersAreTold() {
        val say = Words("values-ru").say
        val list = SiteList(JSONObject("""{"elements":[
            {"title":"Колонна Км1","names":["col-1"],"storey":"Этаж 1","guids":["a"],"bars":58,"mass":51.1,"tally":{"all":7,"ok":0,"wrong":0,"old":0,"left":7}},
            {"title":"Лестница Лм1","names":["str-1","str-2","str-3","str-4"],"storey":null,"guids":["b","c"],"bars":1220,"mass":90.0,"tally":{"all":6,"ok":4,"wrong":1,"old":1,"left":0},
             "danger":[{"mistake":"bottom","carries":1.39,"text":"Самое чувствительное место дома."}]},
            {"title":"Плита Пм1","names":[],"guids":["d"],"bars":3,"mass":1.0,"tally":{"all":6,"ok":6,"wrong":0,"old":0,"left":0}}],
            "tally":{"all":19,"ok":10,"wrong":1,"old":1,"left":7},"strength":"changed"}"""), say)
        assertEquals(
            listOf(
                "Элементов 3. Верно 10, неверно 1, осталось проверить 8",
                "\u26A0 Лестница Лм1. Самое чувствительное место дома.",
                "\u26A0 Модель изменена после расчёта: цена ошибки посчитана для прежней",
                "Колонна Км1 \u00B7 col-1 \u00B7 Этаж 1\nстержней 58, 51.1 кг",
                "Лестница Лм1 \u00B7 str-1, str-2, str-3\u2026\nстержней 1,220, 90.0 кг; верно 4, неверно 1, осталось 0; с тех пор изменено в модели: 1",
                "Плита Пм1\nстержней 3, 1.0 кг; всё верно",
            ),
            list.lines().map { it.text.replace('\u00A0', ' ').replace('\u202F', ' ') },
        )
        assertEquals(listOf(null, "b", null, "a", "b", "d"), list.lines().map { it.guid })
        assertEquals("b", SiteList.first(list.of("c")!!))
        assertNull(list.of("nobody"))

        val e = SiteElement(JSONObject("""{"title":"Плита Пм1","guids":["d"],"tally":{"all":2,"ok":1,"wrong":0,"old":1,"left":0},"steps":[
            {"title":"Опалубка","text":"Поставьте.","lines":[],"guids":[]},
            {"title":"Нижняя сетка","text":"Разложите.","lines":["1","2","3","4","5","6"],"guids":["x","y"]}],
            "checks":[{"what":"bars","title":"Диаметр","want":["\u230012"],"answer":{"state":"ok","note":"n1"}},
             {"what":"count","title":"Сколько","want":["3 шт."],"twice":true,"answer":{"state":"old","note":"n2"}}]}"""), say)
        assertEquals("Плита Пм1. Шаг 2 из 2. Нижняя сетка", e.stepTitle(1))
        assertEquals("Разложите.\n1\n2\n3\n4\n5\n\u2026", e.hint(1))
        assertEquals("\u2713 Диаметр\n\u230012", e.line(e.checks[0]))
        assertEquals("\u26A0 Сколько. Здесь проверьте дважды. Модель с тех пор изменена\n3 шт.", e.line(e.checks[1]))
        assertEquals("an answer for the model of before is no answer", "count", e.next()!!.getString("what"))
        assertFalse(e.colours(1).toString().contains("\"camera\""))
    }

    @Test
    fun whatTheFileHasNotAndWhereAMistakeLeavesLittleIsTold() {
        val say = Words("values-ru").say
        val list = SiteList(JSONObject("""{"elements":[
            {"title":"Колонна C1a","names":["col-9"],"guids":["a"],"bars":8,"mass":5.0,"least":1.07,"tally":{"all":2,"ok":0,"wrong":0,"old":0,"left":2}},
            {"title":"Балка B2","names":["bem-1"],"guids":["b"],"bars":8,"mass":5.0,"least":2.5,"tally":{"all":2,"ok":0,"wrong":0,"old":0,"left":2}}],
            "tally":{"all":4,"ok":0,"wrong":0,"old":0,"left":4},"without":{"what":"stirrups"}}"""), say)
        assertEquals(
            listOf(
                "Элементов 2. Верно 0, неверно 0, осталось проверить 4",
                "\u26A0 В файле нет хомутов: он выпущен только с основными стержнями. Попросите выпуск со всей арматурой",
                "Колонна C1a \u00B7 col-9\nстержней 8, 5.0 кг; после худшей ошибки держит 1.07 нагрузок",
                "Балка B2 \u00B7 bem-1\nстержней 8, 5.0 кг",
            ),
            list.lines().map { it.text.replace('\u00A0', ' ') },
        )
        assertEquals("Файл выпущен без арматуры дома. Арматура ещё не подобрана.", MissingBars.said(JSONObject("""{"without":{"what":"all","message":"Арматура ещё не подобрана."}}"""), say))
        assertNull(MissingBars.said(JSONObject(), say))
        val e = SiteElement(JSONObject("""{"title":"Колонна C1a","guids":["a"],"same_mark":{"mark":"C1","text":"В файле марка C1."},"mistakes":[{"mistake":"bar","carries":1.07,"text":"Если забыть стержень."}]}"""), say)
        assertEquals(listOf("В файле марка C1."), e.dangers)
        assertEquals(listOf("Если забыть стержень."), e.mistakes)
    }
}
