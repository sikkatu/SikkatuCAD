// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.widget.EditText
import android.widget.ScrollView
import java.io.File
import java.util.Collections
import java.util.concurrent.CountDownLatch
import java.util.concurrent.ExecutorService
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The 3D viewer goes on while something large is under way, and shows the model as it is (see [NoWaitingScreenTest]). */
class NoWaitingViewerTest : ScreenTest() {

    private val house get() = copyOf("sikkatu-house-b.ifc", "house.ifc")

    private val asked: MutableList<JSONObject> = Collections.synchronizedList(ArrayList())

    /** Listens to the questions to the core from now on; what [before] throws is an answer that did not come. */
    private fun listen(before: (JSONObject) -> Unit = {}) {
        val first = CadBridge.listener
        asked.clear()
        CadBridge.listener = {
            first?.invoke(it)
            if (it.startsWith("{")) JSONObject(it).let { request -> asked += request; before(request) }
        }
    }

    /** Everything the viewer has asked its worker for is done and shown. */
    private fun worked(screen: Viewer3dActivity) = repeat(2) {
        val done = AtomicBoolean()
        screen.privately<ExecutorService>("worker").execute { done.set(true) }
        until("the worker is free") { done.get() }
    }

    private fun askedFor(op: String): Int = synchronized(asked) { asked.count { it.optString("op") == op } }

    private fun storeysOf(model: IfcEditor): Int = model.read("storeys").getOrThrow().getJSONArray("storeys").length()

    private fun addStorey(model: IfcEditor) = model.edit(null, "add_storey", JSONObject().put("name", "Attic").put("elevation", 9.0))

    /** A wall that is on the screen. */
    private fun wall(screen: Viewer3dActivity): String {
        val walls = screen.model.read("find") { put("selector", "IfcWall") }.getOrThrow().getJSONArray("items")
        val mesh = screen.privately<Viewer3dLoader.Loaded>("loaded").mesh
        return (0 until walls.length()).map { walls.getJSONObject(it).getString("guid") }.first { mesh.idOf(it) != null }
    }

    /** How high the element [guid] stands on the screen, metres. */
    private fun heightOf(screen: Viewer3dActivity, guid: String): Double {
        val mesh = screen.privately<Viewer3dLoader.Loaded>("loaded").mesh
        return mesh.centre[2] + mesh.element(mesh.idOf(guid)!!)!!.lo[2]
    }

    // ---- error 52

    @Test
    fun anEditOfAnAgentThatCannotBeReadAtOnceIsReadLater() {
        val screen = viewerWith(house).get()
        val guid = wall(screen)
        val before = heightOf(screen, guid)
        var readings = 0
        listen { if (it.optString("op") == "mesh_buffers" && ++readings <= 2) throw OutOfMemoryError("no room for the model") }
        screen.model.edit(guid, "move", JSONObject("""{"dx":0,"dy":0,"dz":1.5}""")).getOrThrow()
        until("the first reading fails") { readings == 1 }
        until("the edit counts as unsaved all the same") { screen.hasUnsavedEdits() }
        assertEquals("the screen shows the model as it was", before, heightOf(screen, guid), 1e-6)
        until("the model on the screen is the one of the session") { heightOf(screen, guid) > before + 1 }
        assertEquals("tried again until it worked", 3, readings)
        pass(3000)
        until("the worker is free") { askedFor("status") > 4 }
        assertEquals("and not after that", 3, readings)
    }

    @Test
    fun anEditOfThePersonThatCannotBeReadAtOnceIsReadLater() {
        val screen = viewerWith(house).get()
        val guid = wall(screen)
        val before = heightOf(screen, guid)
        var readings = 0
        listen { if (it.optString("op") == "mesh_buffers" && ++readings <= 1) throw OutOfMemoryError("no room for the model") }
        screen.edit { it.edit(guid, "move", JSONObject("""{"dx":0,"dy":0,"dz":1.5}""")) }
        until("the model on the screen is the one of the session") { heightOf(screen, guid) > before + 1 }
        assertNotEquals("it was no program", screen.getString(R.string.ed_agent_changed), screen.banner)
    }

    // ---- error 51

    @Test
    fun twoViewersInARowHaveTheirOwnCopies() {
        val first = viewerWith(house).get()
        val second = viewerWith(copyOf("sikkatu-house-b.ifc", "other.ifc")).get()
        val (a, b) = listOf(first, second).map { it.privately<File>("tempFile") }
        assertNotEquals(a.path, b.path)
        assertTrue("the first one still has its copy", a.isFile)
        assertTrue(b.isFile)
    }

    // ---- error 49

    @Test
    fun theCoreIsLeftAloneWhileTheViewerIsOutOfSight() {
        val c = viewerWith(house)
        val screen = c.get()
        listen()
        pass(3500)
        until("it looks for the edits of agents") { askedFor("status") >= 2 }
        c.pause().stop()
        worked(screen)
        asked.clear()
        pass(20_000)
        worked(screen)
        assertEquals("out of sight", 0, askedFor("status"))
        val storeys = storeysOf(screen.model)
        addStorey(screen.model).getOrThrow() // an agent
        c.start().resume()
        until("the edit made meanwhile shows; the viewer says \"${screen.banner}\"") { screen.banner == screen.getString(R.string.ed_agent_changed) }
        assertEquals(storeys + 1, storeysOf(screen.model))
    }

    // ---- error 31

    @Test
    fun aModelOfTheAppIsWrittenWhileThePersonGoesOn() {
        val dir = FileLibraryStore(app).drawingsDirectory()
        val own = house.copyTo(File(dir, "mine.ifc"), overwrite = true)
        val screen = viewerWith(own).get()
        val storeys = storeysOf(screen.model)
        val slow = CountDownLatch(1)
        listen { if (it.optString("op") == "save") slow.await(30, TimeUnit.SECONDS) }
        fun edit(name: String) {
            val ask = Viewer3dActivity::class.java.declaredMethods.single { it.name == "runEdit" }.apply { isAccessible = true }
            val what: (IfcEditor) -> Result<JSONObject> = { it.edit(null, "add_storey", JSONObject().put("name", name).put("elevation", 9.0)) }
            ask.invoke(screen, "Edit", null, what)
            ready(screen)
        }
        for (i in 1..4) edit("Attic $i") // the file of the first edit is still being written
        assertEquals("the edits do not wait for the file", storeys + 4, storeysOf(screen.model))
        assertTrue(screen.hasUnsavedEdits())
        assertEquals("one write at a time", 1, askedFor("save"))
        slow.countDown()
        until("the model is saved") { !screen.hasUnsavedEdits() }
        written()
        assertEquals("the edits that came meanwhile went into the file at once", 2, askedFor("save"))
        assertEquals(storeys + 4, inside(own) { storeysOf(IfcEditor(it)) })
        assertFalse("no copy is kept beside a file of the app", copies.exists() && copies.listFiles()!!.isNotEmpty())
    }

    // ---- error 30

    @Test
    fun theTextsOfAModelComeInPortionsAndNoneIsLeftOut() {
        val screen = viewerWith(house).get()
        press(screen, R.id.btnTexts, R.string.ifc_extract_texts)
        until("the texts are read; the viewer says \"${screen.banner}\"") { screen.privately<TextTranslations>("texts").entries.isNotEmpty() }
        val all = screen.privately<TextTranslations>("texts").entries.size
        assertEquals(screen.getString(R.string.texts_found, all), screen.banner)
        fun fields() = views(screen).filterIsInstance<EditText>().size
        val languages = screen.privately<TextTranslations>("texts").languages.size
        pass(300)
        val first = fields() / languages
        assertTrue("$first rows of $all are made at once", first in 10 until all)
        val list = views(screen).filterIsInstance<EditText>().first()
        val scroll = generateSequence(list.parent) { it.parent }.filterIsInstance<ScrollView>().first()
        var last = 0
        while (fields() != last) {
            last = fields()
            scroll.scrollTo(0, scroll.getChildAt(0).height)
            pass(100)
        }
        assertEquals("all of them come", all, fields() / languages)
    }
}
