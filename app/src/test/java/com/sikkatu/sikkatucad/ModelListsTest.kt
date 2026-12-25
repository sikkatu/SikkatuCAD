// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What the core answers about networks, the sun and the way of a run, as the lists of the 3D screen show it. */
class ModelListsTest {

    @Test
    fun theFindingsOfTheNetworksAreCountedByKind() {
        val f = MepFindings.of(
            JSONObject(
                """{"findings":[
                {"kind":"open_port","severity":"warning","element":"A"},
                {"kind":"open_port","severity":"warning","element":"B","on_pipe":"P","fix":{"action":"split_run","target":"P","params":{"at":[1,2,3]}}},
                {"kind":"hot_below_cold","severity":"warning","elements":["H","C"]},
                {"kind":"runs_uphill","severity":"error","element":"D"},
                {"kind":"open_port","severity":"warning","element":"A"}]}""",
            ),
        )
        assertEquals(
            "what is an error stands first",
            listOf(R.string.mep_k_runs_uphill to 1, R.string.mep_k_open_port to 2, R.string.mep_k_on_pipe to 1, R.string.mep_k_hot_below_cold to 1),
            f.groups.map { it.label to it.count },
        )
        assertEquals(listOf(listOf("D"), listOf("A"), listOf("B", "P"), listOf("H", "C")), f.groups.map { it.guids })
        assertEquals("P", f.tees.getJSONObject(0).getString("target"))
    }

    /** A kind that the core finds and the app has no words for would pass unseen. */
    @Test
    fun everyKindOfTheCoreHasItsWords() {
        val dir = listOf("../rust-bridge/src/ifc_doc", "rust-bridge/src/ifc_doc").map { File(it) }.first { it.isDirectory }
        val mep = File(dir, "ifc_mep.rs").readText()
        val check = mep.substring(mep.indexOf("fn op_mep_check")).substringBefore("\n}\n")
        val kinds = Regex("""note\(\s*"([a-z_]+)",""").findAll(check).map { it.groupValues[1] } +
            Regex("""Incompatible\("([a-z_]+)"\)""").findAll(mep).map { it.groupValues[1] } +
            Regex("""(?m)^//! \| `([a-z_]+)` \| (?:error|warning)""").findAll(File(dir, "ifc_mep_rules.rs").readText()).map { it.groupValues[1] }
        val all = kinds.toSet()
        assertTrue("$all", all.size >= 16)
        for (kind in all) assertNotNull(kind, MepFindings.WORDS[kind])
        val route = File(dir, "ifc_route.rs").readText()
        val ways = Regex("""Taste \{ kind: "([a-z_]+)"""").findAll(route).map { it.groupValues[1] }.toSet()
        assertEquals(RunWay.WORDS.keys, ways)
    }

    @Test
    fun theDarkestWindowStandsFirst() {
        val s = SunHours.of(
            JSONObject(
                """{"date":"2026-03-22","sunrise":"06:10","sunset":"18:20","windows":[
                {"guid":"S","name":"South","hours":8.17,"spans":[["08:00","16:10"]]},
                {"guid":"N","name":null,"hours":0,"spans":[]}]}""",
            ),
        )
        assertEquals(listOf("N", "S"), s.windows.map { it.guid })
        assertEquals(listOf("", "South"), s.windows.map { it.name })
        assertEquals(listOf("08:00–16:10"), s.windows[1].spans)
    }

    @Test
    fun theWaysOfARunAreRead() {
        val w = RunWay.listOf(
            JSONObject(
                """{"routes":[{"kind":"short","path":[[0,0,1],[2,0,1],[2,3,1]],"length":5,"bends":1,
                "through":[{"guid":"W","class":"IfcWall","name":"W1"},{"guid":"X","class":"IfcSlab","name":null}]}]}""",
            ),
        ).single()
        assertEquals(R.string.way_short, w.word)
        assertEquals(listOf("W1", "IfcSlab"), w.through)
        assertEquals(listOf(2.0, 3.0, 1.0), w.path[2].toList())
        assertEquals(0.022 to 0.022, ModelQuestions.sizeOf(JSONObject("""{"profile":{"circle":0.022}}""")))
        assertEquals(0.3 to 0.2, ModelQuestions.sizeOf(JSONObject("""{"profile":{"rect":[0.3,0.2]}}""")))
        assertEquals(0.05 to 0.05, ModelQuestions.sizeOf(JSONObject()))
    }
}
