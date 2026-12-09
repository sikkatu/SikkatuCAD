// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PickedTest {
    private fun hit(json: String) = Picked.fromHit(JSONObject(json))

    @Test
    fun aHitWithShapesIsRead() {
        val p = hit(
            """{"h":"2F","g":"G-1","ty":"LWPOLYLINE","layer":"WALLS","dist":0.3,"bbox":[0,0,4,2],
              "geom":[{"k":"line","p":[0,0,4,0]},
                      {"k":"poly","p":[0,0,4,0,4,2],"closed":true},
                      {"k":"circle","c":[1,1],"r":2},
                      {"k":"arc","c":[0,0],"r":3,"a0":10,"a1":80},
                      {"k":"point","p":[5,6]}]}"""
        )!!
        assertEquals("2F", p.handle)
        assertEquals("LWPOLYLINE", p.kind)
        assertEquals("WALLS", p.layer)
        assertEquals("G-1", p.guid)
        assertArrayEquals(doubleArrayOf(0.0, 0.0, 4.0, 2.0), p.box, 0.0)
        assertEquals(5, p.shapes.size)
        val poly = p.shapes[1] as PickShape.Poly
        assertTrue(poly.closed)
        assertEquals(6, poly.xy.size)
        val arc = p.shapes[3] as PickShape.Arc
        assertEquals(80.0, arc.a1, 0.0)
        assertEquals(5.0, (p.shapes[4] as PickShape.Dot).x, 0.0)
        assertFalse(p.outlineBox)
    }

    @Test
    fun aHitThatNamesNothingIsNothing() {
        assertNull(Picked.fromHit(null))
        assertNull(hit("""{"ty":"LINE"}"""))
        assertNull(hit("""{"h":"  ","ty":"LINE"}"""))
    }

    @Test
    fun nullLayerAndGuidStayNull() {
        val p = hit("""{"h":"A","ty":"LINE","layer":null,"g":null}""")!!
        assertNull(p.layer)
        assertNull(p.guid)
        assertNull(hit("""{"h":"A","ty":"LINE","g":""}""")!!.guid)
    }

    @Test
    fun theBoxIsOutlinedWhenThereIsNothingBetter() {
        val bare = hit("""{"h":"A","ty":"TEXT","bbox":[1,2,3,4]}""")!!
        assertTrue(bare.outlineBox)
        val cut = hit("""{"h":"A","ty":"LWPOLYLINE","bbox":[1,2,3,4],"geom":[{"k":"line","p":[1,2,3,4]}],"geom_truncated":true}""")!!
        assertTrue(cut.truncated)
        assertTrue(cut.outlineBox)
        val noBox = hit("""{"h":"A","ty":"TEXT"}""")!!
        assertNull(noBox.box)
        assertFalse(noBox.outlineBox)
    }

    @Test
    fun brokenShapesAreSkippedAndABadBoxIsDropped() {
        val p = hit(
            """{"h":"A","ty":"X","bbox":[0,0,"nan",1],
              "geom":[{"k":"line","p":[1,2]},{"k":"circle","r":1},{"k":"mystery","p":[1,2,3,4]},{"k":"point","p":[7,8]}]}"""
        )!!
        assertEquals(1, p.shapes.size)
        assertEquals(7.0, (p.shapes[0] as PickShape.Dot).x, 0.0)
        assertNotNull(p.shapes[0])
    }

    @Test
    fun aBoxOnlyPickIsWhatAProgramAskedToShow() {
        val p = Picked.ofBox("5A", "CIRCLE", "0", 1.0, 2.0, 3.0, 4.0)
        assertEquals("5A", p.handle)
        assertTrue(p.shapes.isEmpty())
        assertTrue(p.outlineBox)
        assertNull(p.guid)
    }
}
