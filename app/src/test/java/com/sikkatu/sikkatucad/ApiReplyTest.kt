// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/** The reply of the core is `<status> <json>`: the T15 acceptance found `new_dxf` parsing the whole string as JSON. */
class ApiReplyTest {

    @Test
    fun newDrawingReplyGivesTheSession() {
        val raw = """200 {"data":{"session":7,"format":"dxf","rev":0,"unsaved":true},"ok":true}"""
        assertEquals(7L, ApiReply.session(raw))
    }

    @Test
    fun theStatusPrefixIsNotPartOfTheJson() {
        val d = ApiReply.data("""200 {"ok":true,"data":{"a":1}}""")
        assertEquals(1, d.getInt("a"))
    }

    @Test
    fun aRefusedRequestKeepsCodeAndMessage() {
        try {
            ApiReply.data("""400 {"ok":false,"error":{"code":"bad_args","msg":"units must be mm, cm, m, in or ft"}}""")
            fail("must throw")
        } catch (e: IllegalStateException) {
            assertTrue(e.message!!.contains("code=bad_args"))
            assertEquals("units must be mm, cm, m, in or ft", e.message!!.substringAfter("msg="))
        }
    }

    @Test
    fun aReplyWithoutAStatusIsAnInternalError() {
        try {
            ApiReply.data("""{"ok":true,"data":{}}""")
            fail("must throw")
        } catch (e: IllegalStateException) {
            assertTrue(e.message!!.contains("code=internal"))
        }
    }

    @Test
    fun anEmptyDataIsAnEmptyObject() {
        assertEquals(0, ApiReply.data("""200 {"ok":true}""").length())
    }
}
