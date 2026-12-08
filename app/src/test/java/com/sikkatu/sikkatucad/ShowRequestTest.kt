// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ShowRequestTest {
    @Test
    fun aRequestReadsFromTheCoreReply() {
        val data = org.json.JSONObject(
            """{"requests":[
              {"file":"h/m.ifc","folder":"h","select":"G1","highlight":["G1","G2"],"isolate":[],"at":"t"},
              {"file":"h/p.dxf","folder":"h","select":null,"highlight":[],"isolate":["A"],"at":"t"},
              {"folder":"h"}]}"""
        )
        val r = ShowRequest.list(data, "requests")
        assertEquals(2, r.size)
        assertEquals(ShowRequest("h/m.ifc", "G1", listOf("G1", "G2"), emptyList()), r[0])
        assertNull(r[1].select)
        assertEquals(listOf("A"), r[1].isolate)
        assertEquals(emptyList<ShowRequest>(), ShowRequest.list(org.json.JSONObject("{}"), "requests"))
    }
}
