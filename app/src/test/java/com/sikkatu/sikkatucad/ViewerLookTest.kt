// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Intent
import android.graphics.Canvas
import android.graphics.Paint
import android.net.Uri
import android.os.Bundle
import android.view.View
import android.widget.EditText
import android.widget.ListView
import android.widget.SeekBar
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import java.io.File
import java.util.zip.ZipFile
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowDialog

/** The panel "View" of the 3D viewer: storeys and kinds that are hidden, colours by numbers with a legend, the free cut. */
class ViewerLookTest : ScreenTest() {

    private val house get() = copyOf("sikkatu-house-b.ifc", "house.ifc")

    /** The house with numbers of a calculation on its beams: 0.1, 0.2 ... 1.2 and again. */
    private fun calculated(): Pair<File, Map<String, Double>> {
        val file = File(folder.root, "calculated.ifc")
        val numbers = inside(house) { s ->
            val found = CadBridge.call(s, JSONObject().put("op", "find").put("selector", "IfcBeam")).getOrThrow().getJSONArray("items")
            val all = (0 until found.length()).associate { found.getJSONObject(it).getString("guid") to (it % 12 + 1) / 10.0 }
            val edits = all.map { (guid, x) ->
                JSONObject().put("target", guid).put("action", "set_prop")
                    .put("params", JSONObject().put("pset", "SKT_Analysis").put("name", "Utilization").put("value", x).put("type", "IfcRatioMeasure"))
            }
            CadBridge.call(s, JSONObject().put("op", "edit_batch").put("edits", JSONArray(edits))).getOrThrow()
            CadBridge.call(s, JSONObject().put("op", "save").put("path", file.path)).getOrThrow()
            all
        }
        return file to numbers
    }

    private val Viewer3dActivity.looks: ViewerLook get() = privately("viewerLook")
    private val Viewer3dActivity.table: LookTable get() = looks.privately("table")
    private val Viewer3dActivity.mesh: MeshModel get() = privately<Viewer3dLoader.Loaded>("loaded").mesh
    private val Viewer3dActivity.stats: String get() = findViewById<TextView>(R.id.statsText).text.toString()
    private val Viewer3dActivity.showAll: View get() = findViewById(R.id.btnShowAll)
    private val Viewer3dActivity.legend: View get() = findViewById(R.id.lookLegend)

    private fun Viewer3dActivity.guids(selector: String): List<String> =
        model.read("find") { put("selector", selector) }.getOrThrow().getJSONArray("items").let { a -> (0 until a.length()).map { a.getJSONObject(it).getString("guid") } }
            .filter { mesh.idOf(it)?.let(mesh::element) != null }

    private fun Viewer3dActivity.signs(guids: List<String>): Set<Int> = guids.map { table.signOf(mesh.idOf(it)!!) }.toSet()

    private fun open(screen: Viewer3dActivity) {
        screen.findViewById<View>(R.id.btnLook).performClick()
        pass(200)
        worked()
    }

    /** What can be touched and is told to a screen reader by [words]. */
    private fun touch(screen: Viewer3dActivity, words: String) {
        val view = views(screen).firstOrNull { it.isClickable && it.contentDescription?.toString() == words }
        assertNotNull("\"$words\" among ${views(screen).mapNotNull { it.contentDescription }}", view)
        view!!.performClick()
        pass(50)
    }

    private fun words(root: View): List<String> = views(root).filterIsInstance<TextView>().map { it.text.toString() }

    private fun choose(rows: (String) -> Boolean) {
        until("a list is on the screen") { (ShadowDialog.getLatestDialog() as? AlertDialog)?.isShowing == true }
        val dialog = ShadowDialog.getLatestDialog() as AlertDialog
        val list = dialog.listView ?: views(dialog.window!!.decorView).filterIsInstance<ListView>().first()
        val i = (0 until list.adapter.count).first { rows(list.adapter.getItem(it).toString()) }
        list.performItemClick(list.adapter.getView(i, null, list), i, i.toLong())
        pass(50)
    }

    private fun pick(screen: Viewer3dActivity, guid: String) {
        screen.onPicked(screen.mesh.idOf(guid)!!)
        until("the element is read") { screen.privately<String?>("selectedClass") != null }
    }

    // ---- the axes of the building

    /** A column between two walls or behind one: a second touch at the same place goes on to what stands behind. */
    @Test
    fun aSecondTouchSelectsWhatStandsBehind() {
        val screen = viewerWith(house).get()
        val view = screen.findViewById<GlSceneView>(R.id.glView)
        val tapped = GlSceneView::class.java.getDeclaredField("tapped").apply { isAccessible = true }
        fun tap(x: Float, y: Float) = tapped.set(view, floatArrayOf(x, y))
        fun under(): List<Int> {
            var got: GlSceneView.Under? = null
            view.under { got = it }
            until("the rays are cast") { got != null }
            return got!!.ids
        }
        val selected = { screen.privately<Int>("selectedId") }
        val (x, y) = view.width / 2f to view.height / 2f
        tap(x, y)
        val all = under()
        assertTrue("$all", all.size > 2)

        val first = all[0]
        val other = screen.findViewById<TextView>(R.id.btnOther)
        view.listener!!.onPicked(first)
        assertEquals(first, selected())
        until("the card has a button for the others") { other.isShown }
        assertEquals(screen.getString(R.string.pick_other, 1, all.size), other.text.toString())
        for (n in listOf(1, 2)) {
            tap(x + n, y)
            view.listener!!.onPicked(first)
            until("number ${n + 1} is selected") { selected() == all[n] }
            assertEquals(screen.getString(R.string.pick_next, n + 1, all.size), screen.banner)
        }
        // the button goes on without a finger on the model, wherever that has been turned to
        other.performClick()
        assertEquals(all[3], selected())
        assertEquals(screen.getString(R.string.pick_other, 4, all.size), other.text.toString())
        // at another place the finger means what it touches
        tap(x + 200, y)
        view.listener!!.onPicked(first)
        until("the first one is selected again") { selected() == first }
        screen.findViewById<View>(R.id.btnCloseProps).performClick()
        assertFalse(other.isShown)
    }

    /** A touch of nothing says how else to come to an element, but only when there was nothing to let go. */
    @Test
    fun aTouchOfNothingTellsHowToFindAnElement() {
        val screen = viewerWith(house).get()
        val view = screen.findViewById<GlSceneView>(R.id.glView)
        view.listener!!.onPicked(0)
        assertEquals(screen.getString(R.string.pick_nothing_find), screen.banner)
        assertTrue(screen.findViewById<View>(R.id.bannerText).isShown)
        pick(screen, screen.guids("IfcBeam").first())
        assertFalse("it is over when an element is chosen", screen.findViewById<View>(R.id.bannerText).isShown)
        view.listener!!.onPicked(0)
        assertEquals(0, screen.privately<Int>("selectedId"))
        assertFalse(screen.findViewById<View>(R.id.bannerText).isShown)
    }

    // ---- find element

    private fun Viewer3dActivity.found(): List<TextView> =
        views(findViewById<View>(R.id.sideContent)).filterIsInstance<TextView>().filter { it.isClickable && it !is Pill && it !is android.widget.EditText }

    @Test
    fun anElementIsFoundByWordsStoreyAndKind() {
        val screen = viewerWith(house).get()
        open(screen)
        touch(screen, screen.getString(R.string.look_shown_of, screen.getString(R.string.takeoff_k_beam)))
        press(screen, R.string.find_title)
        fun said() = words(screen.findViewById<View>(R.id.sideContent))
        fun type(words: String) = views(screen).filterIsInstance<android.widget.EditText>().single { it.isShown }.setText(words)
        assertEquals(screen.getString(R.string.find_title), screen.findViewById<TextView>(R.id.sideTitle).text.toString())
        // a kind in the language of the screen, in the singular too
        type("beam")
        val beams = screen.guids("IfcBeam").size
        until("the beams are listed") { screen.getString(R.string.find_count, "$beams") in said() }
        assertEquals(beams, screen.found().size)

        // a row selects the element, although it is hidden
        val guid = screen.guids("IfcBeam").last()
        press(screen, screen.getString(R.string.find_kind, screen.getString(R.string.find_all)))
        choose { it.startsWith(screen.getString(R.string.takeoff_k_beam)) }
        type(guid)
        until("one is left") { screen.found().size == 1 }
        val row = screen.found().single()
        assertEquals(setOf(LookTable.HIDDEN), screen.signs(listOf(guid)))
        row.performClick()
        assertEquals("what is asked for is shown", setOf(LookTable.OWN), screen.signs(listOf(guid)))
        assertEquals(guid, screen.mesh.guidOf(screen.privately("selectedId")))
        until("the element is read") { screen.privately<String?>("selectedClass") == "IfcBeam" }
        assertTrue(screen.findViewById<View>(R.id.propertyPanel).isShown)

        type("no such thing")
        until("nothing is found") { screen.getString(R.string.find_none) in said() }
    }

    @Test
    fun theAxesAreShownWhenTheyAreAskedForAndKeptWithTheLook() {
        val screen = viewerWith(copyOf("rebar.ifc", "axes.ifc")).get()
        fun shown() = screen.findViewById<GlSceneView>(R.id.glView).axes.map { it.tag }
        assertEquals(emptyList<String>(), shown())
        open(screen)
        press(screen, R.string.look_axes)
        assertEquals(listOf("A", "B", "1", "2", "R"), shown())
        press(screen, R.string.look_axes)
        assertEquals(emptyList<String>(), shown())
        assertEquals(true, Look.decode(Look(axes = true).encode()).axes)
        assertEquals(null, Look.decode(Look().encode()).axes)
    }

    @Test
    fun aModelWithoutAxesHasNoButtonForThem() {
        val screen = viewerWith(house).get()
        open(screen)
        assertFalse(screen.getString(R.string.look_axes) in words(screen.window.decorView))
    }

    // ---- hidden and shown

    @Test
    fun aStoreyAndAKindAreSwitchedOffAndOn() {
        val screen = viewerWith(house).get()
        val walls = screen.guids("IfcWall")
        val before = screen.stats
        val loaded = screen.privately<Any>("loaded")
        open(screen)
        touch(screen, screen.getString(R.string.look_shown_of, screen.getString(R.string.takeoff_k_wall)))
        assertEquals("the walls are hidden", setOf(LookTable.HIDDEN), screen.signs(walls))
        assertEquals("$before · hidden: ${walls.size}", screen.stats)
        assertTrue(screen.showAll.isShown)
        assertTrue("the model was not loaded again for it", loaded === screen.privately<Any>("loaded"))
        touch(screen, screen.getString(R.string.look_only_of, screen.getString(R.string.takeoff_k_beam)))
        assertEquals("only the beams are left", screen.mesh.elements.size - screen.guids("IfcBeam").size, screen.table.hidden)

        press(screen, R.string.look_invert)
        assertEquals("and now only they are gone", setOf(LookTable.HIDDEN), screen.signs(screen.guids("IfcBeam")))
        assertEquals(setOf(LookTable.OWN), screen.signs(walls))
        screen.showAll.performClick()
        assertEquals(before, screen.stats)
        assertFalse(screen.showAll.isShown)
    }

    @Test
    fun theSelectedElementIsHiddenAndTheModelStaysAsItIs() {
        val screen = viewerWith(house).get()
        val beam = screen.guids("IfcBeam").first()
        open(screen)
        assertFalse("nothing is selected", words(screen.window.decorView).contains(screen.getString(R.string.look_hide_one)))
        pick(screen, beam)
        press(screen, R.string.look_hide_one)
        assertEquals(setOf(LookTable.HIDDEN), screen.signs(listOf(beam)))
        assertEquals("nothing is selected any more", 0, screen.privately<Int>("selectedId"))
        assertFalse("there is nothing to save", screen.hasUnsavedEdits())
        pick(screen, screen.guids("IfcBeam")[1])
        press(screen, R.string.look_only_one)
        assertEquals(screen.mesh.elements.size - 1, screen.table.hidden)
        assertEquals("the hidden ones come back in one press", emptySet<String>(), screen.also { press(it, R.string.look_all) }.looks.look.elements)
    }

    /** What a check finds, a note names or a person makes is not lost among what is hidden. */
    @Test
    fun whatIsAskedForIsSeen() {
        val screen = viewerWith(house).get()
        val walls = screen.guids("IfcWall")
        open(screen)
        touch(screen, screen.getString(R.string.look_shown_of, screen.getString(R.string.takeoff_k_wall)))
        Viewer3dActivity::class.java.declaredMethods.single { it.name == "lightUp" }.apply { isAccessible = true }.invoke(screen, walls.take(1), "look here")
        ready(screen)
        assertEquals(setOf(LookTable.OWN), screen.signs(walls))
        screen.showAll.performClick()
        ready(screen)
        assertFalse(screen.showAll.isShown)

        touch(screen, screen.getString(R.string.look_shown_of, screen.getString(R.string.takeoff_k_column)))
        val storey = screen.model.read("storeys").getOrThrow().getJSONArray("storeys").getJSONObject(0).getString("guid")
        val made = JSONObject().put("storey", storey).put("at", JSONArray("[50,50]")).put("width", 0.4).put("depth", 0.4).put("height", 3)
        screen.edit { it.edit(null, "add_column", made) }
        pass(10)
        assertEquals(screen.getString(R.string.look_new_hidden), screen.banner)
    }

    // ---- colours

    @Test
    fun theNumbersOfACalculationColourTheModel() {
        val (file, numbers) = calculated()
        val screen = viewerWith(file).get()
        open(screen)
        until("the panel offers the numbers of the calculation") { words(screen.window.decorView).contains(screen.getString(R.string.look_c_load)) }
        press(screen, R.string.look_c_load)
        until("the legend is there") { screen.legend.isShown }
        fun n(from: Double, to: Double) = numbers.values.count { it > from && it <= to }.toString()
        val shown = words(screen.legend)
        assertEquals(screen.getString(R.string.look_c_load), shown[0])
        val none = "${screen.getString(R.string.look_none)}: ${screen.getString(R.string.look_rest_pale)}"
        assertEquals(
            listOf("> 1", n(1.0, 9.0), "0.9 – 1", n(0.9, 1.0), "0.7 – 0.9", n(0.7, 0.9), "0.5 – 0.7", n(0.5, 0.7), "≤ 0.5", n(0.0, 0.5), none, "${screen.mesh.elements.size - numbers.size}"),
            shown.subList(1, 13),
        )
        val beams = numbers.keys.toList()
        assertEquals(setOf(LookTable.PAINTED), screen.signs(beams))
        assertEquals("the walls are a shadow", setOf(LookTable.PALE), screen.signs(screen.guids("IfcWall")))

        // a touch on a step: only its beams keep their colour; another touch and all have it
        touch(screen, "> 1")
        val over = numbers.filter { it.value > 1 }.keys.toList()
        assertEquals(setOf(LookTable.PAINTED), screen.signs(over))
        assertEquals(setOf(LookTable.PALE), screen.signs(beams - over.toSet()))
        touch(screen, "> 1")
        assertEquals(setOf(LookTable.PAINTED), screen.signs(beams))
        touch(screen, none)
        assertEquals("what has no number is gone", setOf(LookTable.HIDDEN), screen.signs(screen.guids("IfcWall")))

        // on a phone the legend lies over the model: a touch on its head leaves only the head
        val head = "${screen.getString(R.string.look_c_load)}. ${screen.getString(R.string.look_fold)}"
        touch(screen, head)
        assertEquals(listOf(screen.getString(R.string.look_c_load)), words(screen.legend))
        touch(screen, head.replace(screen.getString(R.string.look_fold), screen.getString(R.string.look_unfold)))
        assertTrue(words(screen.legend).contains("> 1"))

        // the numbers on the beams, and the one that carries the most
        touch(screen, screen.getString(R.string.look_numbers))
        val labels = screen.looks.privately<List<OverlayItem>>("numbers").map { (it as OverlayItem.Label).text }
        assertEquals(numbers.size, labels.size)
        assertEquals("1.2", labels.first())
        // both cuts take it away: they go, or the screen would show nothing where the number should be
        val most = screen.mesh.element(screen.mesh.idOf(numbers.maxBy { it.value }.key)!!)!!
        screen.findViewById<SeekBar>(R.id.sectionSeek).progress = 1
        val aside = CutPlane(doubleArrayOf(1.0, 0.0, 0.0), most.lo[0] + screen.mesh.centre[0] - 0.01)
        ViewerLook::class.java.declaredMethods.single { it.name == "cut" }.apply { isAccessible = true }.invoke(screen.looks, aside)
        // what has no number is grey: it would stand before the beam
        touch(screen, none.replace(screen.getString(R.string.look_rest_pale), screen.getString(R.string.look_rest_hidden)))
        assertEquals(setOf(LookTable.PAINTED), screen.signs(screen.guids("IfcWall")))
        press(screen, screen.getString(R.string.look_largest, "1.2"))
        assertEquals(1.2, numbers[screen.mesh.guidOf(screen.privately<Int>("selectedId"))]!!, 1e-9)
        assertNull("the cut beside it is gone", screen.looks.look.cut)
        assertEquals("and the level one", screen.getString(R.string.section_off), screen.findViewById<TextView>(R.id.sectionLabel).text.toString())
        assertEquals("nothing hides it", setOf(LookTable.PALE), screen.signs(beams - over.toSet()))
        assertEquals(setOf(LookTable.PALE), screen.signs(screen.guids("IfcWall")))
        touch(screen, "> 1")

        // the colours stay over an edit, and go with one touch
        screen.edit { it.edit(null, "add_storey", JSONObject().put("name", "Attic").put("elevation", 12)) }
        assertTrue(screen.legend.isShown)
        assertEquals(setOf(LookTable.PAINTED), screen.signs(beams))
        touch(screen, screen.getString(R.string.look_close))
        assertFalse(screen.legend.isShown)
        assertEquals(setOf(LookTable.OWN), screen.signs(beams))
    }

    /** The largest number comes first, and what would lie over it is left out until the model is seen from nearer. */
    @Test
    fun theNumbersNeverLieOverEachOther() {
        val seen = ArrayList<String>()
        val canvas = object : Canvas() {
            override fun drawText(text: String, x: Float, y: Float, paint: Paint) {
                if (text !in seen) seen += text
            }
        }
        fun number(text: String, x: Float, y: Float) = ScreenTag(text, x, y, plain = true, style = OverlayStyle.NUMBER)
        GlOverlayView(app).apply {
            layout(0, 0, 400, 400)
            show(ScreenOverlay(emptyList(), listOf(number("1.12", 100f, 100f), number("0.95", 104f, 103f), number("0.8", 100f, 200f), number("0.7", 900f, 200f))))
            draw(canvas)
        }
        assertEquals(listOf("1.12", "0.8"), seen)
    }

    @Test
    fun theBordersAndTheLimitAreOnesOwn() {
        val (file, numbers) = calculated()
        val screen = viewerWith(file).get()
        open(screen)
        until("the panel offers the numbers") { words(screen.window.decorView).contains(screen.getString(R.string.look_c_load)) }
        press(screen, R.string.look_c_load)
        until("the legend is there") { screen.legend.isShown }
        fun ask(breaks: String, limit: String) {
            touch(screen, screen.getString(R.string.look_scale))
            val boxes = views((ShadowDialog.getLatestDialog() as AlertDialog).window!!.decorView).filterIsInstance<EditText>()
            boxes[0].setText(breaks)
            boxes[1].setText(limit)
            answer(android.content.DialogInterface.BUTTON_POSITIVE)
        }
        ask("0,3 0,6", "")
        until("three steps") { words(screen.legend).contains("> 0.6") }
        assertEquals(numbers.values.count { it > 0.6 }.toString(), words(screen.legend).let { it[it.indexOf("> 0.6") + 1] })
        assertEquals("the head stays", screen.getString(R.string.look_c_load), words(screen.legend)[0])
        ask("0.6 0.3", "1")
        assertEquals(screen.getString(R.string.look_bad_breaks), screen.banner)
        ask("", "0.8")
        until("the steps of the limit") { words(screen.legend).contains("> 0.8") }
    }

    /** By a size that the core measures, and by a property that is looked for in a list. */
    @Test
    fun anySizeAndAnyPropertyColoursTheModel() {
        val screen = viewerWith(house).get()
        open(screen)
        press(screen, R.string.look_c_size)
        choose { it == screen.getString(R.string.q_thickness) }
        until("the legend is there") { screen.legend.isShown }
        assertEquals("${screen.getString(R.string.q_thickness)}, m", words(screen.legend)[0])
        assertTrue(screen.signs(screen.guids("IfcWall")) == setOf(LookTable.PAINTED))
        press(screen, R.string.look_c_property)
        choose { it.startsWith("IsExternal\n") }
        until("another legend") { words(screen.legend).firstOrNull() == "IsExternal" }
        assertTrue(words(screen.legend).containsAll(listOf(screen.getString(R.string.look_yes), screen.getString(R.string.look_no))))
        press(screen, R.string.look_c_material)
        until("the materials") { words(screen.legend).firstOrNull() == screen.getString(R.string.ifc_layer_material) }
        press(screen, R.string.look_c_file)
        until("the colours of the file need no legend") { !screen.legend.isShown }
        assertEquals(setOf(LookTable.PAINTED), screen.signs(screen.guids("IfcWall")))
        press(screen, R.string.look_c_usual)
        assertEquals(setOf(LookTable.OWN), screen.signs(screen.guids("IfcWall")))
    }

    @Test
    fun theColouredElementsGoIntoATable() {
        val (file, numbers) = calculated()
        val screen = viewerWith(file).get()
        open(screen)
        until("the panel offers the numbers") { words(screen.window.decorView).contains(screen.getString(R.string.look_c_load)) }
        press(screen, R.string.look_c_load)
        until("the legend is there") { screen.legend.isShown }
        press(screen, R.string.takeoff_save)
        choose { it.startsWith("OpenDocument") }
        val target = newDocument("out.ods")
        choose(screen, askedWhere(screen), target)
        until("the table is written") { target.length() > 0 }
        val text = ZipFile(target).use { z -> z.getInputStream(z.getEntry("content.xml")).readBytes().toString(Charsets.UTF_8) }
        assertTrue(numbers.keys.all { it in text })
        val largest = numbers.entries.first { it.value == 1.2 }.key
        val smallest = numbers.entries.first { it.value == 0.1 }.key
        assertTrue("the largest number is on top", text.indexOf(largest) < text.indexOf(smallest))
        assertTrue(text.contains(screen.getString(R.string.takeoff_k_beam)))
    }

    /** A program (SIKKATU after a calculation) opens the model in its colours. */
    @Test
    fun aProgramShowsTheModelInColours() {
        val file = published("sikkatu-house-b.ifc", "house-1/model.ifc")
        val beams = inside(file) { s -> CadBridge.call(s, JSONObject().put("op", "find").put("selector", "IfcBeam").put("limit", 3)).getOrThrow().getJSONArray("items").let { a -> (0 until 3).map { a.getJSONObject(it).getString("guid") } } }
        val values = JSONObject().put(beams[0], 0.4).put(beams[1], 0.95).put(beams[2], 1.4)
        val request = JSONObject().put("op", "show").put("file", "house-1/model.ifc").put("color_by", "values").put("values", values)
            .put("scale", JSONObject().put("title", "N/Nu").put("limit", 1))
        CadBridge.apiSetDir(ApiRuntime.apiDir(app).absolutePath).getOrThrow()
        CadBridge.api("""{"op":"ui_state","foreground":false}""", true)
        ApiReply.data(CadBridge.api(request.toString(), false))
        val taken = ShowRequest.list(ApiReply.data(CadBridge.api("""{"op":"show_take","pending":true}""", true)), "requests").single()

        val start = main(ForegroundTracker.intentFor(app, taken)).get()
        until("the viewer is started") { shadowOf(start).peekNextStartedActivity() != null }
        val intent = shadowOf(start).nextStartedActivity
        assertEquals(Viewer3dActivity::class.java.name, intent.component!!.className)
        val screen = Robolectric.buildActivity(Viewer3dActivity::class.java, intent).setup().get()
        ready(screen)
        assertTrue(screen.legend.isShown)
        assertEquals("N/Nu", words(screen.legend)[0])
        assertEquals(setOf(LookTable.PAINTED), screen.signs(beams))
        assertEquals(screen.mesh.elements.size - 3, screen.mesh.elements.count { screen.table.signOf(it.id) == LookTable.PALE })
    }

    // ---- the cut

    @Test
    fun aCutGoesParallelToATouchedWallAndTogetherWithTheLevelOne() {
        val screen = viewerWith(house).get()
        val m = screen.mesh
        val bar = screen.findViewById<View>(R.id.cutBar)
        assertFalse(bar.isShown)
        // the wall that looks to -y was touched on its face
        screen.looks.cutAlong(doubleArrayOf(0.0, m.lo[1].toDouble(), 0.0), doubleArrayOf(0.0, -1.0, 0.0))
        assertTrue(bar.isShown)
        assertEquals("Cut: 1.00 m", screen.findViewById<TextView>(R.id.cutLabel).text.toString())
        val cut = screen.looks.look.cut!!
        assertEquals("a metre behind the face", -(m.centre[1] + m.lo[1] + 1.0), cut.at, 1e-4)

        screen.findViewById<SeekBar>(R.id.sectionSeek).progress = 500
        val section = screen.looks.forView().getJSONArray("section")
        assertEquals("both cut the picture of the core too", 2, section.length())
        @Suppress("UNCHECKED_CAST")
        val drawn = ViewerLook::class.java.getDeclaredMethod("planes").apply { isAccessible = true }.invoke(screen.looks) as List<CutPlane>
        assertEquals("and the model on the screen", listOf(1.0, -1.0), listOf(drawn[0].normal[2], drawn[1].normal[1]))
        assertEquals("in the frame of the mesh", cut.at + m.centre[1], drawn[1].at, 1e-9)
        assertEquals(1.0, section.getJSONObject(0).getJSONArray("normal").getDouble(2), 0.0)
        assertEquals(cut.at, section.getJSONObject(1).getDouble("at"), 1e-9)

        screen.findViewById<View>(R.id.btnCutFlip).performClick()
        assertEquals(1.0, screen.looks.look.cut!!.normal[1], 0.0)
        assertEquals(-cut.at, screen.looks.look.cut!!.at, 1e-9)
        // the middle of the bar is the middle of the house
        val seek = screen.findViewById<SeekBar>(R.id.cutSeek)
        SeekBar::class.java.declaredFields.single { it.name == "mOnSeekBarChangeListener" }.apply { isAccessible = true }
            .let { (it.get(seek) as SeekBar.OnSeekBarChangeListener).onProgressChanged(seek, 500, true) }
        assertEquals(m.centre[1] + 0.5 * (m.lo[1] + m.hi[1]), screen.looks.look.cut!!.at, 1e-3)
        screen.findViewById<View>(R.id.btnCutOff).performClick()
        assertFalse(bar.isShown)
        assertEquals(1, screen.looks.forView().getJSONArray("section").length())
    }

    @Test
    fun aTouchedFloorIsCutAtTheHeightOfTheWindows() {
        val screen = viewerWith(house).get()
        val m = screen.mesh
        screen.looks.cutAlong(doubleArrayOf(0.0, 0.0, m.lo[2] + 1.0), doubleArrayOf(0.0, 0.0, 1.0))
        val cut = screen.looks.look.cut!!
        assertEquals(1.0, cut.normal[2], 0.0)
        assertEquals(m.centre[2] + m.lo[2] + 2.2, cut.at, 1e-4)
    }

    /** The level section goes to a storey, or to a height that is typed. */
    @Test
    fun theLevelSectionIsAskedForByAStorey() {
        val screen = viewerWith(house).get()
        val storey = screen.privately<Viewer3dLoader.Loaded>("loaded").groups!!.storeys.first { it.elevation == 0.0 || it.elevation!! > 0 }
        screen.findViewById<View>(R.id.sectionLabel).performClick()
        choose { it.startsWith("${storey.name}:") }
        val z = screen.looks.forView().getJSONArray("section").getJSONObject(0).getDouble("at")
        assertEquals(storey.elevation!! + 1.2, z, 0.02)
    }

    // ---- the picture for the agent

    /** The agent sees what the person sees: the same elements hidden, the same colours, the same cuts. */
    @Test
    fun thePictureOfTheCoreHasTheSameLook() {
        val (file, numbers) = calculated()
        val screen = viewerWith(file).get()
        open(screen)
        until("the panel offers the numbers") { words(screen.window.decorView).contains(screen.getString(R.string.look_c_load)) }
        press(screen, R.string.look_c_load)
        until("the legend is there") { screen.legend.isShown }
        touch(screen, "> 1")
        touch(screen, screen.getString(R.string.look_shown_of, screen.getString(R.string.takeoff_k_slab)))
        val r = CadBridge.call(screen.privately("session"), screen.looks.forView().put("op", "paint")).getOrThrow()
        val sign = r.getJSONArray("shown")
        val ids = r.getJSONArray("ids")
        for (i in 0 until sign.length()) {
            val id = i + 1
            if (screen.mesh.element(id) == null) continue
            val want = when (screen.table.signOf(id)) {
                LookTable.HIDDEN -> 0
                LookTable.PALE -> 1
                else -> 2
            }
            assertEquals(ids.getString(id), want, sign.getInt(i))
        }
        assertTrue(numbers.any { it.value > 1 })
        assertEquals("1", r.getJSONObject("scale").getInt("limit").toString())
    }

    // ---- it is there again

    @Test
    fun theLookComesBackWithTheScreen() {
        val c = viewerWith(house)
        var screen = c.get()
        open(screen)
        touch(screen, screen.getString(R.string.look_shown_of, screen.getString(R.string.takeoff_k_wall)))
        press(screen, R.string.look_c_storey)
        until("the legend is there") { screen.legend.isShown }
        screen.looks.cutAlong(doubleArrayOf(0.0, screen.mesh.lo[1].toDouble(), 0.0), doubleArrayOf(0.0, -1.0, 0.0))
        val look = screen.looks.look.encode()
        largerLetters(c)
        screen = c.get()
        ready(screen)
        assertEquals("the settings of Android were changed", look, screen.looks.look.encode())
        assertTrue(screen.legend.isShown && screen.findViewById<View>(R.id.cutBar).isShown)
        assertEquals(setOf(LookTable.HIDDEN), screen.signs(screen.guids("IfcWall")))

        // Android took the app out of memory: only what the screen handed over is left
        val kept = Bundle()
        c.pause().stop().saveInstanceState(kept)
        val uri = c.get().intent.data!!
        c.destroy()
        ViewerMemory.closedByUser()
        val intent = Intent(app, Viewer3dActivity::class.java).setData(uri).putExtra(Viewer3dActivity.EXTRA_TITLE, "house.ifc")
        screen = Robolectric.buildActivity(Viewer3dActivity::class.java, intent).create(kept).start().restoreInstanceState(kept).resume().visible().get()
        ready(screen)
        assertEquals("the process was killed", look, screen.looks.look.encode())
        assertEquals(setOf(LookTable.HIDDEN), screen.signs(screen.guids("IfcWall")))
        assertTrue(screen.legend.isShown)
    }

    /** The file came anew without the numbers: the usual colours, and it is said. */
    @Test
    fun coloursWithoutTheirNumbersGo() {
        val screen = viewerWith(house).get()
        screen.looks.begin(Look(paint = """{"color_by":"property:SKT_Analysis.Utilization","scale":{"limit":1}}"""))
        screen.edit { it.edit(null, "add_storey", JSONObject().put("name", "Attic").put("elevation", 12)) }
        assertNotNull("a scale without any number is no error", screen.looks.look.paint)
        screen.looks.begin(Look(paint = """{"color_by":"property:SKT_Element.id","scale":true}"""))
        screen.model.edit(null, "add_storey", JSONObject().put("name", "Top").put("elevation", 15))
        until("the change is seen") { screen.looks.look.paint == null }
        pass(10)
        assertEquals(screen.getString(R.string.look_gone), screen.banner)
        assertNull(screen.looks.request)
        assertFalse(screen.legend.isShown)
    }
}
