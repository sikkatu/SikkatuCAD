// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.ClipboardManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Which build of the app this is: the last line of the settings of both screens. */
class AppBuildTest : ScreenTest() {

    private fun line(version: String, git: String, date: String = "2026-12-25", debug: Boolean = false, folder: String = "values") =
        AppBuild(version, git, date, debug).line(Words(folder).say)

    @Test
    fun everyBuildHasItsName() {
        assertEquals("v1.5.0 · 2026-12-24", line("1.5.0", "v1.5.0-0-g1a2b3c4", "2026-12-24"))
        assertEquals("v1.5.0 + 2 · f3e3c2d · 2026-12-25", line("1.5.0", "v1.5.0-2-gf3e3c2d"))
        assertEquals("v1.5.0 + 84 · 1a2b3c4, will be 1.5.1 · 2026-12-25", line("1.5.1", "v1.5.0-84-g1a2b3c4"))
        assertEquals("v1.5.0 + 84 · 1a2b3c4, будет 1.5.1 · 2026-12-25 · отладочная сборка", line("1.5.1", "v1.5.0-84-g1a2b3c4", debug = true, folder = "values-ru"))
        assertEquals("1.5.0, build unknown", line("1.5.0", "", ""))
        // the number is raised and nothing else is: that is not the release yet
        assertEquals("v1.5.0 + 0 · 1a2b3c4, will be 1.5.1", AppBuild("1.5.1", "v1.5.0-0-g1a2b3c4", "", false).code)
        assertEquals("v1.6.0-beta.1 + 3 · 1a2b3c4", AppBuild("1.6.0-beta.1", "v1.6.0-beta.1-3-g1a2b3c4", "", true).code)
    }

    @Test
    fun theSettingsOfBothScreensEndWithItAndATouchCopiesIt() {
        val clipboard = app.getSystemService(ClipboardManager::class.java)
        val line = AppInfoUi.buildLine(app)
        assertTrue(line, line.startsWith("SikkatuCAD ") && ApiRuntime.appVersion(app) in line)
        val main = mainWith(copyOf("sikkatu-p01.dxf", "plan.dxf")).get()
        press(main, R.id.actionSettings, line)
        assertEquals(line, clipboard.primaryClip!!.getItemAt(0).text.toString())
        clipboard.clearPrimaryClip()
        val viewer = viewerWith(copyOf("sikkatu-house-b.ifc", "house.ifc")).get()
        press(viewer, R.id.btnSettings, line)
        assertEquals(line, clipboard.primaryClip!!.getItemAt(0).text.toString())
    }
}
