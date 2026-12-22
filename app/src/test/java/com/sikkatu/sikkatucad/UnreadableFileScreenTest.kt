// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.widget.TextView
import java.io.File
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** A drawing that does not open says why on the screen, and no empty sheet takes its place. */
class UnreadableFileScreenTest : ScreenTest() {

    /** The first half of a drawing, as a download that broke off leaves it. */
    private fun half(whole: File): File =
        File(folder.root, "half.${whole.extension}").apply { writeBytes(whole.readBytes().let { it.copyOf(it.size / 2) }) }

    private fun plan(): File = copyOf("sikkatu-p01.dxf", "plan.dxf")

    private fun planAsDwg(): File = File(folder.root, "plan.dwg").also { dwg ->
        inside(plan()) { CadBridge.saveDwg(it, dwg.path).getOrThrow() }
    }

    /** Opens [file] and waits for these words. */
    private fun says(words: String, file: File) {
        val screen = main(viewOf(file)).get()
        fun shown() = views(screen).filterIsInstance<TextView>().joinToString("\n") { it.text }
        until("the screen says \"$words\"; it says\n${shown()}", seconds = 20) { words in shown() }
        assertNull("nothing is drawn", OpenDrawing.document)
    }

    @Test
    fun aWholeDrawingOpens() {
        mainWith(planAsDwg())
        assertTrue("the plan is on the screen", shown > 0)
    }

    @Test
    fun halfOfADwgSaysThatItIsNotWhole() = says("The file is damaged or was not downloaded completely.", half(planAsDwg()))

    @Test
    fun halfOfADxfSaysThatItIsNotWhole() = says("The file is damaged or was not downloaded completely.", half(plan()))

    @Test
    fun theReasonIsInTheLanguageOfTheApp() {
        val file = half(planAsDwg())
        AppLanguageContext.save(app, "ru")
        says("Файл повреждён или скачан не до конца.", file)
    }

    @Test
    fun aDwgOfAnOldVersionNamesTheVersion() {
        val old = File(folder.root, "old.dwg").apply { writeBytes("AC1.50".toByteArray().copyOf(4000)) }
        says("A DWG of version AC1.50 is not supported: save it as a newer DWG or as DXF.", old)
    }
}
