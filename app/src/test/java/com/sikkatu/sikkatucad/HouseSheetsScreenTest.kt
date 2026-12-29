// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.DialogInterface.BUTTON_POSITIVE
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Matrix
import android.net.Uri
import android.os.SystemClock
import android.view.MotionEvent
import android.widget.EditText
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.shadows.ShadowDialog

/** The sheets that another program has written with a house: they are found beside the model, and a touch of them leads on. */
class HouseSheetsScreenTest : ScreenTest() {

    private val reader = PdfSource.open

    @Before
    fun pagesWithoutAReader() {
        PdfSource.open = { f ->
            val pages = Regex("/Type ?/Page[^s]").findAll(f.readBytes().toString(Charsets.ISO_8859_1)).count()
            object : PdfSource {
                override val count = pages
                override fun size(page: Int) = 1190.55f to 841.89f
                override fun draw(page: Int, into: Bitmap, at: Matrix) = Unit
                override fun close() = Unit
            }
        }
    }

    @After
    fun theReaderAgain() {
        PdfSource.open = reader
    }

    private fun words(screen: Activity): List<String> = views(screen).filterIsInstance<TextView>().map { it.text.toString() }

    private fun started(viewer: Viewer3dActivity): Intent {
        var i: Intent? = shadowOf(viewer).nextStartedActivity
        while (i != null && i.component?.className != SheetsActivity::class.java.name) i = shadowOf(viewer).nextStartedActivity
        return requireNotNull(i) { "the sheets are started" }
    }

    private fun screenOf(i: Intent) = Robolectric.buildActivity(SheetsActivity::class.java, i).setup().get()

    private fun sheetsOf(viewer: Viewer3dActivity): SheetsActivity {
        val button = viewer.getString(R.string.sh_title)
        if (views(viewer).none { it is TextView && it.text.toString() == button }) press(viewer, R.id.actionIfcEdit, button) else press(viewer, button)
        return screenOf(started(viewer))
    }

    private fun drawings(s: SheetsActivity) = File(s.privately<File>("home"), "Drawings").listFiles().orEmpty().sortedBy { it.name }

    private fun idle(s: SheetsActivity) = until("the sheets are there") { !s.privately<Boolean>("working") && s.privately<SheetList?>("list") != null && s.privately<PdfPages>("pages").count > 0 }

    private fun fill(s: SheetsActivity) {
        until("the title block is asked") { (ShadowDialog.getLatestDialog() as? AlertDialog)?.isShowing == true }
        views(ShadowDialog.getLatestDialog().window!!.decorView).filterIsInstance<EditText>().first().setText("7-8")
        answer(BUTTON_POSITIVE)
        idle(s)
    }

    /** A house in a folder with the plans of its storeys, as another program could have written them. */
    private fun house(): File {
        val dir = File(folder.root, "release/drawings").apply { mkdirs() }.parentFile!!
        val model = copyOf("sikkatu-house-b.ifc").copyTo(File(dir, "model.ifc"))
        inside(model) { s ->
            val r = CadBridge.call(s, JSONObject("""{"op":"sheet_set","what":["plans"],"lang":"en","stamp":{"organisation":"Studio"},"max_reply_bytes":0}""")).getOrThrow()
            VersionChanges.objects(r.getJSONArray("sheets")).forEachIndexed { i, o -> File(dir, "drawings/A-0${i + 1}_plan.dxf").writeText(o.getString("text").replace("SIKKATU_SHEET", "ANOTHER_THING")) }
        }
        return model
    }

    /** A finger on a page, millimetres from its lower left corner. */
    private fun tap(pages: PdfPages, x: Double, y: Double) {
        val (w, h) = pages.pointsOf(pages.page)
        val rim = 20f * pages.resources.displayMetrics.density
        val k = minOf((pages.width - rim) / w, (pages.height - rim) / h)
        val (px, py) = (pages.width - w * k) / 2 + (x * 72 / 25.4).toFloat() * k to (pages.height - h * k) / 2 + (h - (y * 72 / 25.4).toFloat()) * k
        val down = SystemClock.uptimeMillis()
        for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) MotionEvent.obtain(down, down + 20, action, px, py, 0).also { pages.dispatchTouchEvent(it) }.recycle()
        pass(600)
        worked()
    }

    @Test
    fun theSheetsBesideAModelMakeTheSetAndATouchLeadsOn() {
        val model = house()
        val c = viewerWith(model)
        val viewer = c.get()
        val screen = sheetsOf(viewer)
        until("they are found") { words(screen).any { "Ready sheets lie beside this model: 2." in it } }
        fill(screen)
        assertEquals("the general data and the two that lay there", 3, drawings(screen).size)
        assertTrue("${words(screen)}", words(screen).any { it == "The plans of the storeys are taken from the ready sheets: A-01_plan, A-02_plan" })
        assertTrue("the words of their title blocks are on ours", "Studio" in textsIn(drawings(screen)[0]))
        assertTrue(words(screen).none { "Beside the model lie sheets" in it })

        // ---- the list of the sheets leads to each of them, and back again
        val pages = screen.privately<PdfPages>("pages")
        val links = SheetLinks.read(screen.privately("home"))!!
        val box = links.pages[0].links.first { it.to == 2 }.box
        tap(pages, (box[0] + box[2]) / 2, (box[1] + box[3]) / 2)
        assertEquals(2, pages.page)
        press(screen, "Back to sheet 1")
        assertEquals(0, pages.page)
        assertTrue("nowhere to go back to", words(screen).none { "Back to" in it })

        // ---- a window is what it is, and it is shown in the model
        val window = viewer.model.read("find") { put("selector", "IfcWindow") }.getOrThrow().getJSONArray("items").getJSONObject(0).getString("guid")
        val on = links.on(window).single()
        val spot = inside(model) { s ->
            CadBridge.call(s, JSONObject().put("op", "sheet_links").put("drawings", JSONArray(listOf(File(screen.privately<File>("home"), "Drawings/${links.pages[on].file}").path))).put("guid", window)).getOrThrow()
        }.getJSONArray("sheets").getJSONObject(0).getJSONArray("boxes").getJSONArray(0)
        press(screen, words(screen).first { it.startsWith("${on + 1}  ") })
        assertEquals(on, pages.page)
        tap(pages, (spot.getDouble(0) + spot.getDouble(2)) / 2, (spot.getDouble(1) + spot.getDouble(3)) / 2)
        until("it is told") { words(screen).any { it == screen.getString(R.string.sh_in_3d) } }
        press(screen, R.string.sh_in_3d)
        val back = shadowOf(screen).resultIntent
        assertEquals(window, back.getStringExtra(SheetsActivity.EXTRA_GUID))
        assertTrue(screen.isFinishing)
        val asked = generateSequence { shadowOf(viewer).nextStartedActivityForResult }.last()
        viewer.activityResultRegistry.dispatchResult(asked.requestCode, Activity.RESULT_OK, back)
        until("it is selected") { viewer.privately<Int>("selectedId") != 0 }

        // ---- and from the model to the sheet that has it
        press(viewer, R.string.sh_on_sheets)
        val again = screenOf(started(viewer))
        idle(again)
        until("its sheet is open") { again.privately<PdfPages>("pages").page == on && words(again).any { it == again.getString(R.string.sh_in_3d) } }
        assertEquals("a line goes round it", 1, again.privately<PdfPages>("pages").privately<List<DoubleArray>>("marked").size)

        // ---- the model is changed: the sheet says so; then a newer one lies there, and it is taken
        viewer.edit { it.edit(window, "slide", JSONObject("""{"along":0.2}""")) }
        val third = sheetsOf(viewer).also { idle(it) }
        assertTrue("${words(third)}", words(third).any { "The model was changed after this sheet was drawn. Stands otherwise:" in it })
        assertFalse(third.privately<SheetList?>("list")!!.stale)
        val file = File(model.parentFile, "drawings/A-0${on}_plan.dxf")
        file.writeText(file.readText().replace("Studio", "Office"))
        val fourth = sheetsOf(viewer).also { idle(it) }
        assertTrue("${words(fourth)}", words(fourth).any { it == "Beside the model lie sheets that are not in the set as they are now: A-0${on}_plan" })
        press(fourth, R.string.sh_beside_take)
        until("it is taken") { !fourth.privately<Boolean>("working") && "Office" in textsIn(drawings(fourth)[on]) && words(fourth).none { "Beside the model lie sheets" in it } }
        assertEquals(3, drawings(fourth).size)
        // both plans are drawn as well when somebody wants that
        press(fourth, R.string.sh_content)
        until("it is asked") { (ShadowDialog.getLatestDialog() as? AlertDialog)?.isShowing == true }
        views(ShadowDialog.getLatestDialog().window!!.decorView).filterIsInstance<android.widget.CheckBox>().first { fourth.getString(R.string.sh_own_plans) in it.text.toString() || it.contentDescription == fourth.getString(R.string.sh_own_plans) }.isChecked = true
        answer(BUTTON_POSITIVE)
        until("they are there") { !fourth.privately<Boolean>("working") && drawings(fourth).size == 5 }
    }

    /** What SIKKATU has written of a house stays together when it comes as a ZIP; the lists have the model, not each of its sheets. */
    @Test
    fun aHouseFromAnArchiveStaysTogether() {
        val model = house()
        val zip = File(folder.root, "release.zip")
        fun pack(results: String) = ZipOutputStream(zip.outputStream()).use { z ->
            fun put(name: String, bytes: ByteArray) {
                z.putNextEntry(ZipEntry(name))
                z.write(bytes)
                z.closeEntry()
            }
            // in an order that no program has to keep
            put("out/drawings/A-01_plan.dxf", File(model.parentFile, "drawings/A-01_plan.dxf").readBytes())
            put("out/model.results.json", results.toByteArray())
            put("out/drawings/A-02_plan.dxf", File(model.parentFile, "drawings/A-02_plan.dxf").readBytes())
            put("site.dxf", copyOf("title-block.dxf").readBytes())
            put("out/model.ifc", model.readBytes())
            put("out/manifest.json", "{}".toByteArray())
            put("out/schedules/rooms.csv", "a;b".toByteArray())
        }
        pack("""{"n":1}""")
        val store = FileLibraryStore(app)
        fun open() = store.importArchiveToManagedStorage(app.contentResolver, Uri.fromFile(zip), "release.zip").map { File(it.localPath!!) }
        val first = open()
        assertEquals(listOf("model.ifc", "site.dxf"), first.map { it.name })
        val dir = first[0].parentFile!!
        assertEquals(setOf("model.ifc", "model.results.json", "manifest.json", "drawings"), dir.list()!!.toSet())
        assertEquals(setOf("A-01_plan.dxf", "A-02_plan.dxf"), File(dir, "drawings").list()!!.toSet())
        assertFalse(File(dir.parentFile, "coming").exists())
        assertEquals("the same archive once more is the same house", first, open())
        // the house was reckoned again and its model is the same: that is another release
        pack("""{"n":2}""")
        val second = open()
        assertNotEquals(first[0], second[0])
        assertEquals("""{"n":2}""", File(second[0].parentFile, "model.results.json").readText())
        // the screen finds them beside the file, though it works on a copy
        val screen = sheetsOf(viewerWith(first[0]).get())
        until("they are found") { words(screen).any { "Ready sheets lie beside this model: 2." in it } }
        assertNotNull(screen)
    }
}
