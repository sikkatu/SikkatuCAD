// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.DialogInterface.BUTTON_POSITIVE
import android.content.Intent
import android.net.Uri
import android.widget.EditText
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import java.io.File
import java.util.zip.ZipFile
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.shadows.ShadowDialog
import org.robolectric.shadows.ShadowToast

/** The sheets of a model with frames: made from the title block that a person fills in, outgrown by the model, brought up to date. */
class SheetsScreenTest : ScreenTest() {

    private val dialog: AlertDialog? get() = (ShadowDialog.getLatestDialog() as? AlertDialog)?.takeIf { it.isShowing }
    private fun boxes(): List<EditText> = views(dialog!!.window!!.decorView).filterIsInstance<EditText>()
    private fun words(screen: Activity): List<String> = views(screen).filterIsInstance<TextView>().map { it.text.toString() }

    private fun sheetsOf(viewer: Viewer3dActivity): ActivityController<SheetsActivity> {
        val button = viewer.getString(R.string.sh_title)
        if (views(viewer).none { it is TextView && it.text.toString() == button }) press(viewer, R.id.actionIfcEdit, button) else press(viewer, button)
        var started: Intent? = shadowOf(viewer).nextStartedActivity
        while (started != null && started.component?.className != SheetsActivity::class.java.name) started = shadowOf(viewer).nextStartedActivity
        assertNotNull("the sheets are started", started)
        // the request itself is answered here by hand
        while (shadowOf(viewer).nextStartedActivityForResult != null) Unit
        return Robolectric.buildActivity(SheetsActivity::class.java, started).setup()
    }

    private fun drawings(screen: SheetsActivity) = File(screen.privately<File>("home"), "Drawings").listFiles().orEmpty().sortedBy { it.name }

    private fun idle(screen: SheetsActivity) = until("the sheets are there") { !screen.privately<Boolean>("working") && screen.privately<SheetList?>("list") != null }

    /** The first field of a title block is the code of the project, the last but two the names. */
    private fun fill(screen: SheetsActivity, vararg what: Pair<Int, String>) {
        until("the title block is asked") { dialog != null && boxes().size > 5 }
        for ((i, t) in what) boxes()[i].setText(t)
        answer(BUTTON_POSITIVE)
        idle(screen)
    }

    /** "Your own title block": what is needed is said, and the person chooses [file]. */
    private fun take(screen: SheetsActivity, file: File) {
        while (shadowOf(screen).nextStartedActivityForResult != null) Unit
        press(screen, R.string.sh_own)
        assertTrue("1:1" in question()!!)
        answer(BUTTON_POSITIVE)
        val asked = shadowOf(screen).nextStartedActivityForResult
        assertEquals(Intent.ACTION_OPEN_DOCUMENT, asked.intent.action)
        choose(screen, asked, file)
    }

    @Test
    fun aSetIsMadeOutgrownAndBroughtUpToDateWithWhatWasWrittenIntoIt() {
        val c = viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc"))
        val viewer = c.get()
        val screen = sheetsOf(viewer).get()
        // code, mark, object, building, stage, organisation, drawn, ...
        fill(screen, 0 to "2345-12", 5 to "Studio", 6 to "Ivanov")
        val made = drawings(screen)
        assertTrue("$made", made.size >= 2 && made.all { it.name.startsWith("2345-12-") && it.length() > 10_000 })
        assertTrue("${words(screen)}", words(screen).any { "The sheets are as the model is." in it })
        assertTrue(File(screen.privately<File>("home"), "house.pdf").readBytes().decodeToString(0, 5) == "%PDF-")
        assertTrue("the words of the title block are on the sheet", textsIn(made[0]).containsAll(listOf("2345-12-АР", "Studio", "Ivanov")))

        // somebody writes a line into the plan, as the main screen saves it
        val plan = made[1]
        inside(plan) { s ->
            DrawingEditor(s).add("TEXT", "0", JSONObject("""{"at":[3000,3000],"height":250,"text":"look here"}""")).getOrThrow()
            DrawingEditor(s).saveAs("dxf", plan.path, true).getOrThrow()
        }
        // and a window of the house gets another size
        val window = viewer.model.read("find") { put("selector", "IfcWindow") }.getOrThrow().getJSONArray("items").getJSONObject(0).getString("guid")
        viewer.edit { it.edit(window, "resize_opening", JSONObject("""{"width":0.75}""")) }

        val again = sheetsOf(viewer).get()
        idle(again)
        assertTrue("${words(again)}", words(again).any { "some sheets are out of date" in it })
        assertTrue("what has changed is told", words(again).any { "Out of date. Was:" in it && "750" in it })
        assertTrue("the work of the person is known", words(again).any { "By hand: added 1. It stays" in it })
        press(again, R.string.sh_update)
        until("they are drawn again") { words(again).any { "The sheets are as the model is." in it } }
        val texts = textsIn(drawings(again)[1])
        assertTrue("look here" in texts && texts.any { it.startsWith("750 × ") })
        assertTrue("the sheets of the time before are kept", File(again.privately<File>("home"), "Before/${plan.name}").isFile)

        // the set goes out as one archive
        press(again, R.string.sh_zip)
        val target = newDocument("set.zip")
        choose(again, askedWhere(again), target)
        until("the archive is written") { runCatching { ZipFile(target).use { it.size() } }.getOrDefault(0) == drawings(again).size + 1 }

        // a sheet is opened as a drawing, in place of the model
        press(again, again.getString(R.string.sh_open, 1))
        assertEquals(drawings(again)[0].path, shadowOf(again).resultIntent.data!!.path)
        assertTrue(again.isFinishing)
    }

    /** The pages beside the list are those of the sheets as they are now, without leaving the screen and coming back. */
    @Test
    fun thePagesAreReadAgainWhenTheSheetsAreDrawn() {
        val reader = PdfSource.open
        // how many pages were read, and of which file
        val seen = java.util.Collections.synchronizedList(ArrayList<Pair<Int, Int>>())
        PdfSource.open = { f ->
            val bytes = f.readBytes()
            val pages = Regex("/Type ?/Page[^s]").findAll(bytes.toString(Charsets.ISO_8859_1)).count()
            seen += pages to bytes.contentHashCode()
            object : PdfSource {
                override val count = pages
                override fun size(page: Int) = 842f to 595f
                override fun draw(page: Int, into: android.graphics.Bitmap, at: android.graphics.Matrix) = Unit
                override fun close() = Unit
            }
        }
        try {
            val screen = sheetsOf(viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()).get()
            fill(screen, 0 to "2345-12", 6 to "Ivanov")
            val pages = screen.privately<PdfPages>("pages")
            until("the pages are there: $seen") { pages.count == drawings(screen).size }
            assertEquals("the file is read once", 1, seen.size)
            views(screen).filterIsInstance<TextView>().first { it.text.toString().startsWith("2  ") }.performClick()
            assertEquals(1, pages.page)

            // another name in the title block: other sheets, and the page that was looked at
            press(screen, R.string.sh_stamp)
            fill(screen, 6 to "Petrov")
            until("they are read again: $seen") { seen.size == 2 }
            pass(100)
            assertTrue("$seen", seen[0] != seen[1])
            assertEquals(1, pages.page)
        } finally {
            PdfSource.open = reader
        }
    }

    /** One button draws the reinforcement of a model: schemes, elements with their bars, schedules, and says whether a bar is missing. */
    @Test
    fun theReinforcementIsDrawnByOneButton() {
        val screen = sheetsOf(viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()).get()
        until("the button is there") { words(screen).any { it == "Working drawings of the reinforcement" } }
        press(screen, R.string.sh_kzh)
        fill(screen, 0 to "2345-12", 5 to "Studio", 6 to "Ivanov")
        val made = drawings(screen)
        assertTrue("$made", made.size > 6 && made.all { it.name.startsWith("2345-12-КЖ-") })
        val list = words(screen)
        for (word in listOf("Layout of the foundation slab", "Column C1", "Beam B1")) assertTrue("$word: $list", list.any { word in it })
        assertTrue("$list", list.any { "On the drawings are 35 of 39 bars of the model." in it })
        assertTrue("no plan of a storey", list.none { "Plan at" in it })
        // the content of the set can be changed afterwards
        press(screen, R.string.sh_content)
        until("the content is asked") { dialog != null }
        assertTrue(views(dialog!!.window!!.decorView).filterIsInstance<TextView>().any { it.text.toString() == "Layout schemes with marks" })
    }

    /** What is cast in has a list of its own in the set, and every product a drawing after the last sheet. */
    @Test
    fun theDrawingsOfProductsComeAfterTheSheets() {
        val viewer = viewerWith(copyOf("rebar.ifc", "rebar.ifc")).get()
        val footing = viewer.privately<Viewer3dLoader.Loaded>("loaded").mesh.ids.first { it == "2UC6aS8uP2wX9g7aZC4TDN" }
        viewer.edit { it.edit(null, "add_preset", JSONObject("""{"preset":"embed_plate_150","host":"$footing","at":[6.75,3.75,0.4]}""")) }
        val screen = sheetsOf(viewer).get()
        until("the button is there") { words(screen).any { it == "Working drawings of the reinforcement" } }
        press(screen, R.string.sh_kzh)
        fill(screen, 0 to "2345-12", 5 to "Studio", 6 to "Ivanov")
        val made = drawings(screen).map { it.name }
        assertEquals("$made", 1, made.count { it == "2345-12-КЖ.И-EP1.dxf" })
        val rows = words(screen).filter { Regex("^\\S+  ").containsMatchIn(it) }
        assertTrue("$rows", rows.last().startsWith("EP1  Embedded part EP1") && rows.any { "Embedded parts" in it })
        val files = listOf("2-КЖ.И-МН10.dxf", "2-КЖ-10.dxf", "2-КЖ.И-МН2.dxf", "2-КЖ-2.dxf", "2-КЖ-1.dxf")
        assertEquals(listOf(4, 3, 1, 2, 0), files.indices.sortedBy { placeInSet(files[it]) })
    }

    /** A house of SIKKATU: its own sheets are added one after the other, numbered in a set of their section, and stay there. */
    @Test
    fun readySheetsAreNumberedAndStayInTheSet() {
        val first = sheetsOf(viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()).get().also { fill(it, 0 to "2345-12") }
        val sheet = drawings(first)[1].readText().replace("SIKKATU_SHEET", "ANOTHER_THING")
        val (ten, two) = listOf("S-10.dxf", "S-2.dxf").map { n -> File(app.cacheDir, n).apply { writeText(sheet) } }
        fun add(file: File) {
            while (shadowOf(first).nextStartedActivityForResult != null) Unit
            press(first, R.string.sh_ready)
            choose(first, shadowOf(first).nextStartedActivityForResult, file)
        }
        assertTrue("whose drawings they are is said", words(first).any { "SIKKATU has designed this house" in it })
        val before = drawings(first).size
        add(two)
        until("the first one is there") { drawings(first).size == before + 2 && !first.privately<Boolean>("working") }
        idle(first)
        add(ten)
        until("both are there") { drawings(first).size == before + 3 && !first.privately<Boolean>("working") }
        idle(first)
        assertEquals(1, words(first).count { "Ready, from the file S-2.dxf" in it })
        assertEquals(1, words(first).count { "Ready, from the file S-10.dxf" in it })
        assertTrue("${words(first)}", words(first).any { "The sheets are as the model is." in it })
        // the section has its own mark, its own general data and its own numbers; the pages stand as the list does
        val rows = words(first).filter { Regex("^(Set |\\d+  )").containsMatchIn(it) }.map { it.substringBefore(" · ").substringBefore('\n') }
        val at = rows.indexOf("Set 2345-12-КЖ")
        assertEquals("$rows", listOf("Set 2345-12-АР", "1  General data"), rows.take(2))
        assertEquals("$rows", listOf("1  General data", "2  ", "3  "), rows.drop(at + 1).mapIndexed { i, t -> if (i == 0) t else t.take(3) })
        press(first, R.string.sh_stamp)
        until("the marks are asked") { dialog != null }
        val asked = views(dialog!!.window!!.decorView).filterIsInstance<TextView>().map { it.text.toString() }
        assertTrue("$asked", listOf("A", "S").all { l -> asked.any { "Mark of the sheets $l-…" in it } } && asked.none { it.startsWith("Mark of the set") })
        boxes()[2].setText("КЖ1")
        answer(BUTTON_POSITIVE)
        until("the mark is another one") { !first.privately<Boolean>("working") && words(first).any { it == "Set 2345-12-КЖ1" } }
        press(first, R.string.sh_ready_off)
        until("they are out again") { drawings(first).size == before && !first.privately<Boolean>("working") }
    }

    /** What the program does not know of the title block of an office it asks for, and remembers the answer. */
    @Test
    fun theTitleBlockOfAnOfficeIsReadFromItsDrawing() {
        val screen = sheetsOf(viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()).get()
        fill(screen, 0 to "2345-12", 5 to "Studio", 6 to "Ivanov")
        val own = copyOf("title-block.dxf")
        take(screen, copyOf("sikkatu-house-b.ifc", "no.ifc"))
        assertEquals("A title block is a DXF or DWG drawing.", ShadowToast.getTextOfLatestToast())
        take(screen, own)
        until("it asks what it does not know") { dialog != null && boxes().size == 1 }
        assertTrue(question()!!, "Known by themselves: 8." in question()!!)
        boxes()[0].setText("for the client")
        answer(BUTTON_POSITIVE)
        idle(screen)
        // the words of its attributes stay attributes
        val sheet = drawings(screen)[0].readText().lines()
        for (word in listOf("BUREAU", "Ivanov", "for the client", "2345-12-АР")) assertTrue(word, word in sheet)
        press(screen, R.string.sh_own_off)
        idle(screen)
        assertTrue("BUREAU" !in drawings(screen)[0].readText().lines())
    }

    /** A drawing that is no title block is refused in the words of the app, and the sheets stay as they were. */
    @Test
    fun aDrawingWithoutAttributesIsNoTitleBlock() {
        AppLanguageContext.save(app, "ru")
        val screen = sheetsOf(viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()).get()
        fill(screen)
        val before = drawings(screen).map { it.readText() }
        val wrong = copyOf("sikkatu-p01.dxf")
        take(screen, wrong)
        until("it is refused") { words(screen).any { "В этом чертеже нет атрибутов" in it } }
        assertEquals(before, drawings(screen).map { it.readText() })
        assertTrue("the list is still there", words(screen).any { "Общие данные" in it })
    }

    @Test
    fun whoSavesASheetOfSikkatuIsToldThatItIsDrawnAnew() {
        // a sheet of theirs: the same frame, and no record of ours in it
        val made = sheetsOf(viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()).get().also { fill(it) }.let { drawings(it)[1].readText() }
        val sheet = File(ApiRuntime.apiDir(app), "HOUSE/plan.dxf").apply { parentFile!!.mkdirs() }
        sheet.writeText(made.replace("SIKKATU_SHEET", "ANOTHER_THING"))
        File(sheet.parentFile, "folder.json").writeText("{\"source\": \"sikkatu\"}")
        val c = main()
        c.newIntent(ForegroundTracker.intentFor(c.get(), ShowRequest("HOUSE/plan.dxf", null, emptyList(), emptyList())))
        opened("plan.dxf")
        val main = c.get()
        main.addLine()
        press(main, R.id.actionFile, R.string.save_next)
        until("it is told; the screen says ${main.status}") { question()?.contains("This sheet was drawn by SIKKATU") == true }
    }

    @Test
    fun whatIsMissingInATitleBlockIsTold() {
        val screen = sheetsOf(viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()).get()
        fill(screen)
        assertEquals("${words(screen)}", 1, words(screen).count { "Empty in the title block: Drawn by, Code of the project, Organisation" in it })
    }

    @Test
    fun theRequestHasOnlyWhatAPersonHasSaid() {
        val say: Say = { id, args -> app.getString(id, *args) }
        val empty = SheetWish(JSONObject().put("lang", "ru"))
        val fields = empty.stampFields(say, JSONObject().put("object", "House").put("building", ""), JSONObject().put("organisation", "Studio"))
        assertEquals("House", fields.first { it.key == "object" }.initial)
        assertEquals("the office is that of the last model", "Studio", fields.first { it.key == "organisation" }.initial)
        val told = empty.with(JSONObject().put("code", "12").put("drawn", "Иванов").put("organisation", " "), fields).request()
        assertEquals("""{"code":"12","people":[{"role":"Разраб.","name":"Иванов"}]}""", told.getJSONObject("stamp").toString())
        // what a person has emptied is not filled in again from the model
        assertEquals("", empty.with(JSONObject().put("object", ""), fields).request().getJSONObject("stamp").getString("object"))
        assertEquals("""["general","plans","schemes","formwork","steel","nodes","embeds","bars"]""", told.getJSONArray("what").toString())
        assertEquals("""["general","schemes","formwork","steel","nodes","embeds","bars"]""", empty.reinforcement().request().getJSONArray("what").toString())
        // the bars of SIKKATU are drawn by SIKKATU
        val theirs = JSONObject().put("bars", true).put("sikkatu", true)
        assertEquals("""["general","plans","embeds","bars"]""", empty.request(theirs).getJSONArray("what").toString())
        assertTrue(empty.contentFields(say, theirs).none { it.key in setOf("steel", "schemes", "formwork", "nodes") })
        val less = empty.with(JSONObject().put("plans", false).put("schemes", false).put("formwork", false).put("steel", false).put("nodes", false).put("embeds", false).put("bars", false).put("scale", "50").put("notes", "one\n\n two "), empty.contentFields(say, JSONObject().put("bars", true).put("embeds", true))).request()
        assertEquals(50.0, less.getDouble("scale"), 0.0)
        assertEquals("""["one","two"]""", less.getJSONArray("notes").toString())
        assertEquals("""["general"]""", less.getJSONArray("what").toString())
    }
}
