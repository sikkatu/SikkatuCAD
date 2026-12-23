// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What `ids_check` and `clash` answer, in words; the strings are told apart by their numbers here. */
class IdsReportTest {

    /** Every string is its arguments: what is tested is what goes into it. */
    private val say: Say = { _, args -> args.joinToString("|", "<", ">") }

    private fun report(spec: String) = IdsReport(JSONObject("""{"status":"fail","info":{"title":"T","author":"a@b.c","date":null},"problems":[],"specs":[$spec]}"""), say)

    private fun wants(facet: String): String =
        report("""{"index":0,"name":"n","status":"fail","applies":[],"requirements":[{"cardinality":"required","wants":$facet,"failed":0,"groups":[]}]}""").specs[0].requirements[0].text

    @Test
    fun aRequirementIsToldInFull() {
        val p = """"kind":"property","set":{"is":"Pset_DoorCommon"},"name":{"is":"Width"}"""
        assertEquals("Pset_DoorCommon · Width", wants("{$p}"))
        assertEquals("Pset_DoorCommon · Width = 0.9 m", wants("""{$p,"value":{"is":"0.9"},"unit":"m"}"""))
        assertEquals("Pset_DoorCommon · Width ≥ 0.9 m, < 2 m", wants("""{$p,"value":{"min":"0.9","below":"2"},"unit":"m"}"""))
        assertEquals("Pset_DoorCommon · Width <A, B>", wants("""{$p,"value":{"one_of":["A","B"]}}"""))
        // releases and kinds of a system are one word
        val whole = report("""{"index":0,"name":"n","status":"fail","applies":[{"kind":"part_of","class":{"one_of":["A","B"]},"classes":["IfcSystem","IfcDistributionSystem","IFCBUILTSYSTEM","IfcZoneThing"]}],"requirements":[]}""")
        assertEquals("<<>, ZoneThing>", whole.specs[0].about)
        assertEquals("<Name> <RAL.*>, <3>", wants("""{"kind":"attribute","name":{"is":"Name"},"value":{"pattern":["RAL.*"],"min_length":3}}"""))
    }

    @Test
    fun whatIsWrongKeepsTheValueThatWasFound() {
        val r = report(
            """{"index":0,"name":null,"status":"fail","applicable":3,"failed":2,"applies":[{"kind":"class","class":{"one_of":["IFCWALL"]},"classes":["IfcDuctThing"]}],"requirements":[{"cardinality":"optional","failed":2,"wants":{"kind":"material"},"groups":[
                {"reason":"property_value","args":["P","Q"],"found":"7 m","msg":"m","n":2,"items":[{"id":5,"guid":"G","name":"W1","entity":"IfcDuctThing","storey":"1"},{"id":6,"name":null,"entity":"IfcMaterial"}],
                 "fix":{"action":"set_prop","params":{"pset":"P","name":"Q"},"values":[12.5],"kind":"number","unit":{"si":"m","factor":1000.0}}},
                {"reason":"something_new","args":[],"found":null,"msg":"said by the core","n":0,"items":[]}]}]}""",
        )
        val s = r.specs[0]
        assertEquals("#1", s.name)
        assertEquals("DuctThing", s.about)
        assertEquals(listOf("<P|Q>: 7 m", "said by the core"), s.groups.map { it.reason })
        assertEquals("a material is no element of the model", listOf("G"), s.guids)
        assertEquals(listOf("DuctThing: W1 · 1", "Material #6"), s.groups[0].items.map { it.title })
        val fix = s.groups[0].fix!!
        assertEquals(listOf<Any>("set_prop", "Q", "number", "m", 1000.0), listOf(fix.action, fix.name, fix.kind, fix.unit, fix.factor))
        assertNull(s.groups[1].fix)
        val (all, bad) = r.sheets("Title", "house.ifc")
        assertEquals("a line for the file's requirement and one for what it asks", 3 + 2, all.rows.size)
        assertEquals("a line for each element", 3 + 2, bad.rows.size)
        assertTrue(all.rows.all { it.size <= all.widths.size } && bad.rows.all { it.size <= bad.widths.size })
    }

    @Test
    fun aRunIsToldWithItsWaysOut() {
        fun hit(depth: String, note: String = "") = """{"kind":"structure","group":0,"a":{"file":0,"guid":"R","class":"IfcPipeThing","name":"p"},"b":{"file":1,"guid":"B","class":"IfcBeamThing","name":"b"},"at":[1,2,3],$depth,
            "place":{"height":0.4,"width":0.2,"from_bottom":0.25,"from_end":1.5}$note}"""
        fun list(findings: String, moves: String) = ClashList(
            JSONObject("""{"total":2,"counts":{"structure":2},"warnings":[],"findings":[$findings],"groups":[{"id":0,"runs":[{"file":0,"guid":"R","class":"IfcPipeThing","name":"p","storey":"1"}],"size":{"diameter":0.11},"findings":[0,1],"moves":[$moves]}]}"""), say,
        )
        val free = """{"dir":"down","way":[0,0,-1],"by":0.32,"openings":0}"""
        val stopped = """{"dir":"up","way":[0,0,1],"by":0.5,"stopped_by":{"file":1,"guid":"S","class":"IfcSlabThing","name":"s"}}"""
        val l = list(hit(""""depth":0.2""") + "," + hit(""""gap":0.012"""), "$free,$stopped")
        val g = l.groups.single()
        assertEquals("PipeThing: p · ⌀110 · 1", g.title)
        assertEquals(listOf("BeamThing: b · <200> · <250|400|1,500>", "BeamThing: b · <12> · <250|400|1,500>"), g.hits.map { l.words(it) })
        assertEquals("↓ <320>", l.advice(g))
        assertEquals("↑ <<>|SlabThing: s>", l.words(g.moves[1]))
        assertEquals(listOf(0.5, 1.5, 2.5, 1.5, 2.5, 3.5), g.box.toList())
        assertTrue(!g.accepted && !g.noted)
        // with both looked at it is settled; with nothing free there is no shift to offer
        val done = list(hit(""""depth":0.2""", ""","note":{"guid":"N","status":"resolved"}""") + "," + hit(""""depth":0.1""", ""","note":{"guid":"N","status":"resolved"}"""), stopped).groups.single()
        assertTrue(done.accepted && done.noted && done.best == null)
        assertEquals("a line for each body", 3 + 2, l.sheets("t", "a", l.groups).single().rows.size)
    }
}
