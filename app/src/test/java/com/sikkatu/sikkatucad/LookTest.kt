// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.SkmbBuilder.Companion.CUBE_IDX
import com.sikkatu.sikkatucad.SkmbBuilder.Companion.CUBE_POS
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Five cubes in a row: a wall and a beam below, a wall and a beam above, and the ground; a room has no mesh. */
class LookTest {

    private val ids = listOf("", "wall-1", "beam-1", "wall-2", "beam-2", "ground", "room")

    private val mesh = SkmbBuilder().also { b ->
        for (id in 1..5) b.add(SkmbBuilder.El(id, CUBE_POS, CUBE_IDX, flags = 1, matrix = SkmbBuilder.translation(id * 10f, 0f, 0f)))
    }.let { MeshModel.parse(it.build(), ids) }

    private val groups = LookGroups.parse(
        JSONObject(
            """{"by":"kind","storeys":[{"name":"Ground floor","guid":"S1","elevation":0,"count":3},{"name":"Loft","guid":"S2","elevation":3,"count":2}],
            "kinds":[{"kind":"wall","count":2},{"kind":"beam","count":2},{"kind":"other","class":"IfcSite","count":1},{"kind":"space","count":1}],
            "storey":[0,0,1,1,null,0],"kind":[0,1,0,1,2,3]}""",
        ),
        mesh.elements.map { it.id }.toSet(),
    )!!

    private val paint = LookPaint.parse(
        JSONObject(
            """{"ids":["","wall-1","beam-1","wall-2","beam-2","ground","room"],"rgb":[13225686,1193046,13225686,6636321,13225686,13225686],
            "row":[null,0,null,1,null,null],"number":[null,0.4,null,1.2,null,null],"shown":[1,2,1,2,1,0],
            "legend":[{"color":"#123456","label":"<= 1","count":1,"from":null,"to":1},{"color":"#654321","label":"> 1","count":1,"from":1,"to":null},
                      {"color":"#c9ced6","label":"(no value)","count":3,"none":true}],
            "scale":{"title":"Use","unit":"","count":2,"min":0.4,"max":1.2,"sum":1.6,"mean":0.8,"limit":1,"over":1,"breaks":[1],"smallest":"beam-1","largest":"beam-2"}}""",
        ),
        ids,
    )!!

    private fun signs(look: Look, p: LookPaint? = null) = LookTable(mesh, groups, look, p).let { t -> (1..5).map(t::signOf) }

    @Test
    fun onlyTheBarsThatBelongTogetherKeepTheirColours() {
        val look = Look().painted(JSONObject().put("color_by", "rebar:position"))
        assertTrue(look.bars)
        val signs = signs(look.copy(among = setOf("beam-1", "beam-2")), paint)
        assertEquals(listOf(LookTable.PALE, LookTable.PAINTED, LookTable.PALE, LookTable.PAINTED, LookTable.PALE), signs)
        assertNull("the choice is not kept", Look.decode(look.copy(among = setOf("beam-1")).encode()).among)
        assertNull("other colours end it", look.copy(among = setOf("beam-1")).painted(null).among)
    }

    @Test
    fun theGroupsCountWhatIsOnTheScreen() {
        assertEquals(listOf("S1" to 2, "S2" to 2, LookGroups.NOWHERE to 1), groups.storeys.map { it.key to it.count })
        assertEquals(listOf("wall" to 2, "beam" to 2, "other:IfcSite" to 1, "space" to 0), groups.kinds.map { it.key to it.count })
        assertEquals("Loft", groups.storey(3)?.name)
        assertEquals("wall", groups.kind(3)?.name)
        assertNull(groups.kind(99))
        assertNull(LookGroups.parse(null, emptySet()))
    }

    @Test
    fun aStoreyAKindAndOneElementAreHidden() {
        assertEquals(listOf(0, 0, 0, 0, 0), signs(Look()))
        assertEquals(listOf(0, 0, 1, 1, 0), signs(Look(storeys = setOf("S2"))))
        // what is of a hidden kind stays hidden when its storey comes back
        assertEquals(listOf(1, 0, 1, 1, 0), signs(Look(storeys = setOf("S2"), kinds = setOf("wall"))))
        val t = LookTable(mesh, groups, Look(elements = setOf("beam-1", "ground")), null)
        assertEquals(2, t.hidden)
        assertFalse(t.touches(2))
        assertTrue(t.touches(1))
        assertArrayEquals("the box of what is shown", floatArrayOf(10f, 0f, 0f), t.box!!.first, 1e-3f)
        assertArrayEquals(floatArrayOf(41f, 1f, 1f), t.box!!.second, 1e-3f)
        assertNull("all of it", LookTable(mesh, groups, Look(), null).box)
    }

    @Test
    fun onlyOneStoreyAndAllAgain() {
        val one = groups.onlyStorey(Look(), "S1")
        assertEquals(setOf("S2", LookGroups.NOWHERE), one.storeys)
        assertEquals(listOf(0, 0, 1, 1, 1), signs(one))
        assertEquals(setOf("S1", LookGroups.NOWHERE), groups.onlyStorey(one, "S2").storeys)
        assertEquals(emptySet<String>(), groups.onlyStorey(one, "S1").storeys)
        assertEquals(listOf(1, 0, 1, 0, 1), signs(groups.onlyKind(Look(), "beam")))
    }

    @Test
    fun coloursStandForNumbersAndTheRestIsAShadow() {
        val look = Look(paint = "{}")
        val t = LookTable(mesh, groups, look, paint)
        assertEquals(listOf(2, 255, 2, 255, 2), (1..5).map(t::signOf))
        assertEquals(listOf(0x12, 0x34, 0x56), (0..2).map { t.bytes[2 * 4 + it].toInt() and 0xFF })
        assertTrue(t.shadows)
        assertFalse("a finger goes through a shadow", t.touches(1))
        assertEquals("rows and what has no value", listOf(1, 1, 3), t.counts.toList())
        assertEquals(listOf(1, 255, 1, 255, 1), signs(look.copy(rest = Look.Rest.HIDDEN), paint))
        assertEquals(listOf(255, 255, 255, 255, 255), signs(look.copy(rest = Look.Rest.SHOWN), paint))
        assertEquals("one step of the legend", listOf(2, 2, 2, 255, 2), signs(look.copy(only = 1), paint))
        assertEquals(listOf(1, 1, 1, 255, 1), signs(look.copy(only = 1, rest = Look.Rest.HIDDEN), paint))
        val lower = LookTable(mesh, groups, look.copy(storeys = setOf("S2")), paint)
        assertEquals(listOf(2, 255, 1, 1, 2), (1..5).map(lower::signOf))
        assertEquals("what is hidden does not count", listOf(1, 0, 2), lower.counts.toList())
        assertEquals(1.2, paint.numberOf(4)!!, 0.0)
        assertNull(paint.numberOf(1))
    }

    @Test
    fun theColoursOfTheFileAreNoLegend() {
        val p = LookPaint.parse(JSONObject("""{"ids":["","wall-1","beam-1","wall-2","beam-2","ground","room"],"rgb":[1,2,3,4,5,6],"row":[null,null,null,null,null,null],"legend":[]}"""), ids)!!
        assertFalse(p.meant)
        assertEquals(listOf(255, 255, 255, 255, 255), signs(Look(paint = "{}"), p))
    }

    /** Colours of another state of the model would be on the wrong elements. */
    @Test
    fun coloursOfAnotherModelAreNotTaken() {
        assertNotNull(paint)
        assertNull(LookPaint.parse(JSONObject("""{"ids":["","wall-1"],"rgb":[1],"row":[null],"legend":[]}"""), ids))
        assertNull(LookPaint.parse(JSONObject("""{"ids":["","beam-1","wall-1","wall-2","beam-2","ground","room"],"rgb":[],"row":[],"legend":[]}"""), ids))
        assertNull(LookPaint.parse(null, ids))
    }

    @Test
    fun aLookIsKept() {
        val look = Look(setOf("S1"), setOf("wall", "other:IfcSite"), setOf("beam-1"), """{"color_by":"storey"}""", 2, Look.Rest.HIDDEN, true, CutPlane(doubleArrayOf(0.6, 0.8, 0.0), 4.25))
        val back = Look.decode(look.encode())
        assertEquals(look.copy(cut = null), back.copy(cut = null))
        assertEquals(look.cut!!.encode(), back.cut!!.encode())
        assertEquals(Look(), Look.decode(Look().encode()))
        for (wrong in listOf(null, "", "{", "[]", """{"rest":"BLUE"}""")) assertEquals(Look(), Look.decode(wrong))
        // Android takes only so much from a screen that goes
        val many = Look(elements = (0..60_000).map { "guid-$it" }.toSet(), storeys = setOf("S1"))
        assertEquals(Look(storeys = setOf("S1")), Look.decode(many.encode()))
    }
}
