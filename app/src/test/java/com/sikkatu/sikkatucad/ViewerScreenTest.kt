// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.os.Bundle
import android.widget.EditText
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

    // ---- saving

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
    private fun afterTheProcessWasGone(c: ActivityController<Viewer3dActivity>, target: File?): Viewer3dActivity {
        save(c.get())
        val request = askedWhere(c.get())
        val state = Bundle()
        c.pause().stop().saveInstanceState(state).destroy()
        ViewerMemory.closedByUser() // what is kept in memory goes with the process, the file on the disk stays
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
    }

    @Test
    fun editsThatWentWithTheAppAreNotPassedOverInSilence() {
        val c = viewerWith(house)
        c.get().addStorey()
        val screen = afterTheProcessWasGone(c, null)
        assertEquals(screen.getString(R.string.viewer_edits_lost), screen.banner)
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
