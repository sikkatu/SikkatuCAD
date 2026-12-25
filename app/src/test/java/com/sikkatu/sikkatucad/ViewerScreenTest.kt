// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.DialogInterface.BUTTON_NEUTRAL
import android.content.DialogInterface.BUTTON_POSITIVE
import android.os.Bundle
import android.view.ViewGroup
import android.widget.EditText
import android.widget.ListView
import android.widget.Spinner
import androidx.appcompat.app.AlertDialog
import java.io.File
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.android.controller.ActivityController
import org.robolectric.shadows.ShadowDialog

/** The 3D viewer: the edits of a model stay until they are in a file, or until the person says that they may go. */
class ViewerScreenTest : ScreenTest() {

    private val house get() = copyOf("sikkatu-house-b.ifc", "house.ifc")

    private fun Viewer3dActivity.addStorey(name: String = "Attic") =
        edit { it.edit(null, "add_storey", JSONObject().put("name", name).put("elevation", 12)) }

    private fun storeysOf(model: IfcEditor): Int = model.read("storeys").getOrThrow().getJSONArray("storeys").length()

    private fun storeysIn(file: File): Int = inside(file) { storeysOf(IfcEditor(it)) }

    private fun save(screen: Viewer3dActivity) = press(screen, R.id.btnFiles, R.string.ifc_save)

    /** Reads the texts of the model and writes [words] in the first language, English, for the first of them. */
    private fun translate(screen: Viewer3dActivity, words: String): TextTranslations.Entry {
        press(screen, R.id.btnTexts, R.string.ifc_extract_texts)
        until("the texts are there") { views(screen).any { it is EditText } }
        views(screen).filterIsInstance<EditText>().first().setText(words)
        return screen.privately<TextTranslations>("texts").entries.first()
    }

    private fun textOf(model: IfcEditor, id: String): String = model.extractTexts().getOrThrow().single { it.id == id }.text

    @Test
    fun aModelThatDidNotArriveSaysSoInTheLanguageOfTheApp() {
        AppLanguageContext.save(app, "ru")
        val screen = viewerOf(newDocument("model.ifc")).get()
        until("the message is there") { screen.banner.isNotEmpty() }
        assertEquals("Файл повреждён или скачан не до конца.", screen.banner)
    }

    // ---- the screen is turned, or made anew

    @Test
    fun aTurnOfTheTabletLeavesTheViewerAsItIs() {
        val c = viewerWith(house)
        val screen = c.get()
        screen.addStorey()
        turn(c)
        assertSame("the same screen", screen, c.get())
        assertTrue(screen.hasUnsavedEdits())
    }

    @Test
    fun anotherLanguageKeepsTheEditsAndTheTranslations() {
        val c = viewerWith(house)
        val before = c.get()
        val storeys = storeysOf(before.model)
        before.addStorey()
        val text = translate(before, "WORDS")
        press(before, R.id.btnSettings, "Русский")
        assertNull("there is nothing to ask", question())
        madeAnew(c)
        val screen = c.get()
        ready(screen)
        assertNotSame("the screen is made anew in the other language", before, screen)
        assertEquals("Настройки", screen.getString(R.string.action_settings))
        assertTrue("the edit counts as unsaved", screen.hasUnsavedEdits())
        assertEquals("the edit is there", storeys + 1, storeysOf(screen.model))
        assertEquals("what was typed is there", "WORDS", screen.privately<TextTranslations>("texts").of(text.id)["en"])
    }

    // ---- what the forms ask

    /** The first element of the class [cls] that can be touched, picked as by a finger. */
    private fun pick(screen: Viewer3dActivity, cls: String): String {
        val mesh = screen.privately<Viewer3dLoader.Loaded>("loaded").mesh
        val found = screen.model.read("find") { put("selector", cls) }.getOrThrow().getJSONArray("items")
        val guid = (0 until found.length()).map { found.getJSONObject(it).getString("guid") }.first { mesh.idOf(it) != null }
        screen.onPicked(mesh.idOf(guid)!!)
        until("the element is read") { screen.privately<String?>("selectedClass") != null }
        return guid
    }

    private fun nameOf(screen: Viewer3dActivity, guid: String, what: String): String =
        screen.model.read("get") { put("guid", guid) }.getOrThrow().getJSONObject(what).getString("name")

    /** The rows of the list on the screen, the one with the mark, and a touch on one of them. */
    private fun list(): ListView {
        until("a list is on the screen") { (ShadowDialog.getLatestDialog() as? AlertDialog)?.takeIf { it.isShowing }?.listView != null }
        return (ShadowDialog.getLatestDialog() as AlertDialog).listView
    }

    private fun rows(list: ListView): List<String> = (0 until list.adapter.count).map { list.adapter.getItem(it).toString() }

    /** The type of an element was asked for by its GlobalId, a code of 22 letters. */
    @Test
    fun anotherTypeIsChosenFromAList() {
        val screen = viewerWith(house).get()
        val window = pick(screen, "IfcWindow")
        assertEquals("Окно 1500", nameOf(screen, window, "type"))
        press(screen, R.id.actionIfcEdit, R.string.ifc_retype)
        val list = list()
        assertEquals("the types of a window, no doors", listOf("Окно 1500", "Окно 1200", "Окно 600"), rows(list))
        assertEquals("its own type has the mark", 0, list.checkedItemPosition)
        list.performItemClick(null, 1, 1)
        until("the element has the other type; the viewer says \"${screen.banner}\"") { screen.hasUnsavedEdits() }
        ready(screen)
        assertEquals("Окно 1200", nameOf(screen, window, "type"))
    }

    @Test
    fun anotherStoreyIsChosenFromAList() {
        val screen = viewerWith(house).get()
        val door = pick(screen, "IfcDoor")
        assertEquals("Этаж 1", nameOf(screen, door, "storey"))
        press(screen, R.id.actionIfcEdit, R.string.ifc_assign_storey)
        val list = list()
        assertEquals(listOf("Этаж 1 (0.00 m)", "Этаж 2 (3.10 m)"), rows(list))
        assertEquals(0, list.checkedItemPosition)
        list.performItemClick(null, 1, 1)
        until("the element is on the other storey; the viewer says \"${screen.banner}\"") { screen.hasUnsavedEdits() }
        ready(screen)
        assertEquals("Этаж 2", nameOf(screen, door, "storey"))
    }

    // ---- the bill of quantities

    /** The bars that lie in a slab and in a wall are in the bill with their mass, and the table has a schedule of the steel. */
    @Test
    fun theBarsInTheConcreteAreInTheBill() {
        val screen = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        press(screen, R.id.actionIfcEdit, R.string.ifc_takeoff)
        val bill = rows(list())
        assertTrue("$bill", bill.any { it.startsWith("Reinforcement: 103 pcs, 354.37 m, 190.5 kg\nwith 5 % waste:") })
        assertTrue("$bill", bill.any { it.startsWith("12 A500C, 3.9 m · ⌀12 × 3900 mm: 20 pcs, 78.00 m, 69.2 kg") })
        assertTrue("$bill", bill.any { it.startsWith("14 A500C, 2 m") && "drawn with another size than written: 1" in it })
        assertTrue("$bill", "Slabs: 28.9 kg/m³" in bill && bill.any { it.startsWith("Reinforcing mesh · B500B · ⌀6/⌀5, 100 × 200 mm: 55 pcs") })
        answer(BUTTON_POSITIVE)
        list().performItemClick(null, 0, 0)
        until("the table is written") { screen.privately<PendingExport?>("pendingExport")?.file?.name?.endsWith(".ods") == true }
        val text = java.util.zip.ZipFile(screen.privately<PendingExport>("pendingExport").file).use { zip -> zip.getInputStream(zip.getEntry("content.xml")).reader().readText() }
        assertTrue("Steel schedule" in text && "Steel in concrete" in text && "B500B" in text)
    }

    /** The bill of the whole model, of one storey, the walls of a line lit up, and the table of it. */
    @Test
    fun theModelIsCountedAndSavedAsATable() {
        val screen = viewerWith(house).get()
        press(screen, R.id.actionIfcEdit, R.string.ifc_takeoff)
        val whole = rows(list())
        assertEquals("Change the waste allowance", whole[0])
        assertEquals("Walls: 51 pcs, 149.10 m, 354.27 m², 54.030 m³\nwith 5 % waste: 371.98 m², 56.731 m³", whole[1])
        assertEquals("AAC block G2 · 100 mm · inside: 23 pcs, 71.10 m, 168.24 m², 16.824 m³\nwith 5 % waste: 176.65 m², 17.665 m³", whole[2])
        assertTrue("$whole", "Roof: 4 pcs, 144.59 m², 36.148 m³\nwith 10 % waste: 159.05 m², 39.763 m³" in whole)
        assertTrue("windows are bought as they are counted: $whole", "Окно 1200 · Aluminium · 1200 × 1200 mm · outside: 11 pcs, 15.84 m²" in whole)

        // the waste of the walls is the person's own from now on; an empty box is the common number
        list().performItemClick(null, 0, 0)
        val boxes = generateSequence(listOf(ShadowDialog.getLatestDialog().window!!.decorView)) { all -> all.filterIsInstance<ViewGroup>().flatMap { g -> List(g.childCount) { g.getChildAt(it) } }.ifEmpty { null } }
            .flatten().filterIsInstance<EditText>().toList()
        assertEquals("5", boxes[0].text.toString())
        boxes[0].setText("12,5")
        answer(BUTTON_POSITIVE)
        fun billOf(what: String, right: (List<String>) -> Boolean): List<String> {
            until(what) { (ShadowDialog.getLatestDialog() as? AlertDialog)?.listView?.let { l -> l.count > 3 && right(rows(l)) } == true }
            return rows(list())
        }
        billOf("the bill with the new waste") { "with 12.5 % waste: 398.55 m²" in it[1] }

        // one storey of it
        answer(BUTTON_NEUTRAL)
        val storeys = list()
        assertEquals(listOf("Whole model", "Этаж 1 (0.00 m)", "Этаж 2 (3.10 m)"), rows(storeys))
        storeys.performItemClick(null, 2, 2)
        billOf("the bill of the storey") { it[1].startsWith("Walls") && !it[1].startsWith("Walls: 51") && "12.5 %" in it[1] }

        // the table waits for its place: in the open format, in that of Excel, as plain text
        fun saved(format: Int, name: String): File {
            answer(BUTTON_POSITIVE)
            list().performItemClick(null, format, format.toLong())
            until("$name is written") { screen.privately<PendingExport?>("pendingExport")?.file?.name?.endsWith(name) == true }
            return screen.privately<PendingExport>("pendingExport").file
        }
        fun part(file: File, name: String) = java.util.zip.ZipFile(file).use { zip -> zip.getInputStream(zip.getEntry(name)).reader().readText() }
        val open = part(saved(0, ".ods"), "content.xml")
        assertTrue("AAC block G2" in open && "of:=SUM(" in open && "Этаж 2" in open && "office:value=\"12.5\"" in open)
        press(screen, screen.getString(R.string.ifc_takeoff))
        billOf("the bill again") { it[1].startsWith("Walls: 51") }
        val excel = part(saved(1, ".xlsx"), "xl/worksheets/sheet1.xml")
        assertTrue("AAC block G2" in excel && "SUM(" in excel)
        press(screen, screen.getString(R.string.ifc_takeoff))
        billOf("the bill once more") { it[1].startsWith("Walls: 51") }
        val text = saved(2, ".csv").readText().lines()
        assertTrue(text[0], text[0].startsWith("kind,class,name,type,material"))
        assertTrue(text[1], text[1].startsWith("wall,") && ",12.5," in text[1])

        // a line lights up its elements
        press(screen, screen.getString(R.string.ifc_takeoff))
        billOf("the bill to look at") { it[1].startsWith("Walls: 51") }
        list().performItemClick(null, 1, 1)
        until("the walls are lit up") { screen.banner == whole[1].lines()[0] }
        assertFalse("counting changes nothing", screen.hasUnsavedEdits())
    }

    /** The lists of the forms showed what the core takes: "same", "new", "inner", "axes", "FLOORING", "l", "u". */
    @Test
    fun theListsOfTheFormsAreInWords() {
        val screen = viewerWith(house).get()
        pick(screen, "IfcDoor")
        fun choices(form: String, vararg args: String): List<List<String>> {
            Viewer3dActivity::class.java.declaredMethods.single { it.name == form }.apply { isAccessible = true }.invoke(screen, *args)
            pass(50)
            val lists = views(ShadowDialog.getLatestDialog().window!!.decorView).filterIsInstance<Spinner>()
            return lists.map { list -> (0 until list.adapter.count).map { list.adapter.getItem(it).toString() } }.also { ShadowDialog.getLatestDialog().dismiss() }
        }
        assertEquals(listOf(listOf("The same systems", "New systems")), choices("askDuplicateStorey"))
        assertEquals(
            listOf(listOf("Inner faces of the walls", "Middle lines of the walls", "Outer faces of the walls"), listOf("Under the room", "Above the room")),
            choices("askRoomSlab", "-"),
        )
        assertEquals(listOf(listOf("Floor", "Ceiling")), choices("askRoomCovering", "-"))
        assertEquals(
            listOf(listOf("Thailand", "Russia"), listOf("Straight", "L-shaped, one turn", "U-shaped, turns back"), listOf("To the left", "To the right")),
            choices("askStairFit", "-"),
        )
        assertEquals(listOf(listOf("Этаж 1 (0.00 m)", "Этаж 2 (3.10 m)")), choices("askSpaces"))
        assertEquals("Short text (IfcLabel)", choices("askProp", "-", "Custom").single().first())
        val systems = choices("askNewSystem").single()
        assertEquals(15, systems.size)
        for (system in systems) assertFalse("“$system” is a word, not a code", system.length > 3 && system == system.uppercase())
    }

    /** What the person sees in a list is one thing, what the core gets is another. */
    @Test
    fun aFormGivesTheCoreItsOwnWords() {
        val screen = viewerWith(house).get()
        val storeys = storeysOf(screen.model)
        press(screen, R.id.actionIfcEdit, R.string.ifc_duplicate_storey)
        views(ShadowDialog.getLatestDialog().window!!.decorView).filterIsInstance<Spinner>().single().setSelection(1)
        answer(BUTTON_POSITIVE)
        until("the storey is copied; the viewer says \"${screen.banner}\"") { screen.hasUnsavedEdits() }
        ready(screen)
        assertEquals(storeys + 1, storeysOf(screen.model))
    }

    @Test
    fun theNormsOfAStairAreInWords() {
        val screen = viewerWith(house).get()
        val say = Viewer3dActivity::class.java.getDeclaredMethod("normText", JSONObject::class.java).apply { isAccessible = true }
        fun norm(target: String, value: Double, limit: Double) = say.invoke(screen, JSONObject().put("target", target).put("value", value).put("limit", limit))
        assertEquals("Riser 0.21 m, the norm: no more than 0.18 m", norm("max_riser", 0.21, 0.18))
        assertEquals("Headroom 1.8 m, the norm: at least 2 m", norm("min_headroom", 1.8, 2.0))
        assertEquals("Slope 1:1, the norm: no steeper than 1:1.25", norm("max_slope", 1.0, 0.8))
        assertEquals("The steps are of different height: by 0.03 m, the norm: no more than 0.01 m", norm("max_riser_spread", 0.03, 0.01))
    }

    // ---- saving

    /** Sikkatu writes no numbers of SikkatuCAD into its stairs: the steps are found in the body. */
    @Test
    fun aStairOfSikkatuIsMeasuredAndCheckedByTheNormsOfACountry() {
        AppLanguageContext.save(app, "en")
        val screen = viewerWith(copyOf("sikkatu-house-b.ifc", "model.ifc")).get()
        val guid = pick(screen, "IfcStair")
        Viewer3dActivity::class.java.declaredMethods.single { it.name == "showStairMeasure" }.apply { isAccessible = true }.invoke(screen, guid, null)
        until("the stair is measured") { question() != null }
        val plain = question()!!.lines()
        assertEquals("Risers 18, treads 16, riser 0.172 m, going 0.26 m, width 1 m", plain.first())
        assertTrue("$plain", screen.getString(R.string.ifc_stair_from_body) in plain && screen.getString(R.string.ifc_stair_no_norms) in plain)
        answer(BUTTON_NEUTRAL)
        until("it is checked by the norms of Thailand") { question().orEmpty().contains("Norms: Thailand") }
        assertFalse(question()!!, screen.getString(R.string.ifc_stair_no_norms) in question()!!)
    }

    @Test
    fun aFileThatWaitsForItsPlaceOutlivesTheViewer() {
        val c = viewerWith(house)
        val storeys = storeysOf(c.get().model)
        c.get().addStorey()
        save(c.get())
        val request = askedWhere(c.get())
        c.recreate() // "Save as" is on top; under it Android takes the screen away and makes it anew
        madeAnew(c)
        val screen = c.get()
        val target = newDocument("mine.ifc")
        choose(screen, request, target)
        until("the model is saved") { !screen.hasUnsavedEdits() }
        assertEquals("storeys in the file", storeys + 1, storeysIn(target))
        assertEquals(screen.getString(R.string.s0039), screen.banner)
    }

    /** The screen of a new process, after Android took the old one away under "Save as"; the answer comes before it is shown. */
    private fun afterTheProcessWasGone(c: ActivityController<Viewer3dActivity>, target: File?, copies: Boolean = true): Viewer3dActivity {
        save(c.get())
        val request = askedWhere(c.get())
        val state = Bundle()
        c.pause().stop().saveInstanceState(state).destroy()
        ViewerMemory.closedByUser() // what is kept in memory goes with the process, the file on the disk stays
        if (!copies) noCopies()
        val next = Robolectric.buildActivity(Viewer3dActivity::class.java, c.get().intent).create(state).start().restoreInstanceState(state)
        choose(next.get(), request, target)
        next.postCreate(state).resume().visible()
        return next.get()
    }

    @Test
    fun aFileThatWaitsForItsPlaceOutlivesTheWholeApp() {
        val c = viewerWith(house)
        val storeys = storeysOf(c.get().model)
        c.get().addStorey()
        val target = newDocument("mine.ifc")
        val screen = afterTheProcessWasGone(c, target)
        until("the file is written") { screen.banner == screen.getString(R.string.s0039) }
        assertEquals("storeys in the file", storeys + 1, storeysIn(target))
        ready(screen)
        assertEquals("the model is as the person left it", storeys + 1, storeysOf(screen.model))
        assertFalse("and its edits are in that file", screen.hasUnsavedEdits())
    }

    @Test
    fun editsThatWentWithTheAppAreNotPassedOverInSilence() {
        val c = viewerWith(house)
        c.get().addStorey()
        val screen = afterTheProcessWasGone(c, null, copies = false)
        until("the person is told; the viewer says \"${screen.banner}\"") { screen.banner == screen.getString(R.string.viewer_edits_lost) }
    }

    @Test
    fun aCancelledSaveIsNoSave() {
        val screen = viewerWith(house).get()
        screen.addStorey()
        save(screen)
        choose(screen, askedWhere(screen), null)
        assertEquals(screen.getString(R.string.save_cancelled), screen.banner)
        // the texts for a translator, saved after that, are not the model either
        translate(screen, "WORDS")
        press(screen, R.string.ui_export_json)
        val texts = newDocument("translations.json")
        choose(screen, askedWhere(screen), texts)
        until("the texts are saved") { texts.length() > 0 && screen.banner == screen.getString(R.string.s0039) }
        assertTrue("the edit is still in no file", screen.hasUnsavedEdits())
    }

    // ---- translation

    @Test
    fun aTranslatedCopyLeavesTheModelAsItIs() {
        val screen = viewerWith(house).get()
        val text = translate(screen, "TRANSLATED")
        val rev = screen.model.status().getOrThrow().rev
        press(screen, screen.getString(R.string.ifc_save_lang, "EN"))
        val copy = newDocument("house_en.ifc")
        choose(screen, askedWhere(screen), copy)
        until("the copy is saved") { screen.banner == screen.getString(R.string.s0039) }
        assertEquals("TRANSLATED", inside(copy) { textOf(IfcEditor(it), text.id) })

        assertEquals("nothing is added to the history", rev, screen.model.status().getOrThrow().rev)
        assertTrue("there is nothing to redo", screen.model.redo().isFailure)
        assertEquals("the model keeps its words", text.text, textOf(screen.model, text.id))
        assertFalse(screen.hasUnsavedEdits())
    }

    // ---- "Save" next to a file of an exchange folder

    @Test
    fun editsOfAnotherDayAreNotWrittenOver() {
        val source = published("sikkatu-house-b.ifc", "house/model.ifc")
        val storeys = storeysIn(source)
        val edited = File(source.parentFile, "model.edited.ifc")

        val c = viewerWith(source)
        c.get().addStorey()
        press(c.get(), R.id.btnFiles, R.string.save_next)
        ready(c.get())
        assertEquals(c.get().getString(R.string.save_next_done, "house/model.edited.ifc"), c.get().banner)
        assertFalse(c.get().hasUnsavedEdits())
        // going on with the same model goes on in the same file, by the next screen too
        c.recreate()
        madeAnew(c)
        val first = c.get()
        ready(first)
        first.addStorey("Roof")
        press(first, R.id.btnFiles, R.string.save_next)
        ready(first)
        assertEquals(storeys + 2, storeysIn(edited))
        assertEquals(listOf("model.edited.ifc", "model.edited.json", "model.ifc"), source.parentFile!!.list()!!.sorted())

        // another day: the source is opened again and edited in another way
        c.get().finish()
        c.pause().stop().destroy()
        ViewerMemory.closedByUser()
        val second = viewerWith(source).get()
        second.addStorey("Cellar")
        press(second, R.id.btnFiles, R.string.save_next)
        ready(second)
        assertEquals("the edits of the first day", storeys + 2, storeysIn(edited))
        assertEquals("the edits of today", storeys + 1, storeysIn(File(source.parentFile, "model.edited-2.ifc")))
        assertEquals(second.getString(R.string.save_next_beside, "house/model.edited-2.ifc", "model.edited.ifc"), second.banner)
    }
}
