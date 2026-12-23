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
              {"file":"h/p.dxf","folder":"h","select":null,"highlight":[],"isolate":["A"],"look":{"color_by":"storey"},"at":"t"},
              {"folder":"h"}]}"""
        )
        val r = ShowRequest.list(data, "requests")
        assertEquals(2, r.size)
        assertEquals(ShowRequest("h/m.ifc", "G1", listOf("G1", "G2"), emptyList()), r[0])
        assertNull(r[1].select)
        assertEquals(listOf("A"), r[1].isolate)
        assertEquals("""{"color_by":"storey"}""", r[1].look)
        assertEquals(emptyList<ShowRequest>(), ShowRequest.list(org.json.JSONObject("{}"), "requests"))
    }

    @Test
    fun aViewFilterIsPartOfTheMeshRequest() {
        val none = ViewFilter.NONE.applyTo(org.json.JSONObject().put("op", "mesh_buffers"))
        assertEquals(true, ViewFilter.NONE.isEmpty)
        assertEquals(false, none.has("filter"))
        assertEquals(false, none.has("highlight"))

        val f = ViewFilter.of(ShowRequest("h/m.ifc", "G1", listOf("G1", "G2"), listOf("G1", "G2", "G3")))
        assertEquals(false, f.isEmpty)
        val req = f.applyTo(org.json.JSONObject().put("op", "mesh_buffers"))
        assertEquals("mesh_buffers", req.getString("op"))
        val isolate = req.getJSONObject("filter").getJSONArray("isolate_guids")
        assertEquals(3, isolate.length())
        assertEquals("G3", isolate.optString(2))
        val hl = req.getJSONObject("highlight").getJSONArray("guids")
        assertEquals(2, hl.length())

        // only a highlight: nothing is hidden
        val only = ViewFilter(highlight = listOf("A")).applyTo(org.json.JSONObject())
        assertEquals(false, only.has("filter"))
        assertEquals(true, only.has("highlight"))
    }
}
