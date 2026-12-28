// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BarFindingsTest {
    private val joint =
        """{"code":"joint","severity":"error","count":8,"has":5.0,"needs":17.28,"unit":"mm","of":["upper","upright"],"hosts_total":2,"at":[1,2,3],"guids":["a","b","c"],"bars":2,
        "hosts":[{"guid":"h","name":"Б2","class":"IfcBeam","storey":"Этаж 1"},{"guid":"k","name":"К1","class":"IfcColumn","storey":"Этаж 1"}],"move":{"side":0,"by":15,"way":"up"},"msg":"m"}"""

    private fun cover(needs: Int, name: String) =
        """{"code":"cover","severity":"warning","count":3,"has":10,"needs":$needs,"unit":"mm","of":["lower"],"hosts":[{"name":"$name","class":"IfcSlab"}],"guids":[],
        "clause":{"doc":"СП 63.13330.2018","clause":"10.3.2"}}"""

    @Test
    fun whatIsWrongIsSaidWithItsPlaceItsWayOutAndItsClause() {
        val ru = Words("values-ru").say
        val f = BarFindings.finding(JSONObject(joint), ru)
        assertEquals("Б2 + К1, Этаж 1", f.place)
        assertEquals("Верхние стержни упираются в стоячие стержни, мест: 8, до 13 мм. Освободятся, если верхние стержни сдвинуть на 15 мм вверх", f.text)
        assertEquals(listOf(1.0, 2.0, 3.0), f.at!!.toList())
        assertEquals("Нижние стержни: бетона над ними 10 мм, нужно не меньше 20 мм; стержней: 3. СП 63.13330.2018, 10.3.2", BarFindings.finding(JSONObject(cover(20, "П1")), ru).text)
    }

    @Test
    fun alikeFindingsAreOneLineAndErrorsComeFirst() {
        val reply = JSONObject("""{"norm":"sp63","findings_total":3,"findings":[${cover(20, "П1")},${cover(30, "П2")},$joint]}""")
        val all = BarFindings(reply, Words("values-ru").say)
        assertTrue(all.byNorm)
        val classes = listOf("IfcBeam", "IfcColumn", "IfcSlab").map { VersionChanges.classWord(it, Words("values-ru").say).lowercase() }
        assertEquals(
            listOf("Стержни на одном месте: верхние стержни + стоячие стержни (${classes[0]}, ${classes[1]})" to 1, "Мало бетона над стержнями: нижние стержни (${classes[2]})" to 2),
            all.groups.map { it.title to it.findings.size },
        )
        assertFalse(BarFindings(JSONObject("""{"norm":null}"""), Words("values").say).byNorm)
    }

    @Test
    fun everyCodeHasWordsInEveryLanguage() {
        for (folder in listOf("values", "values-ru", "values-zh", "values-es", "values-th")) for (code in BarFindings.TITLES.keys) {
            val f = BarFindings.finding(JSONObject("""{"code":"$code","of":["${if (code == "opening") "pipe" else "ties"}","lower"],"has":1.5,"needs":2,"unit":"${if (code == "least") "%" else "mm"}","count":2,"mark":"7","share":50,"hosts":[]}"""), Words(folder).say)
            assertTrue("$folder $code: ${f.text}", f.text.isNotEmpty() && "%" !in f.text.replace(Regex("""\d ?%"""), "") && "null" !in f.text)
        }
    }
}
