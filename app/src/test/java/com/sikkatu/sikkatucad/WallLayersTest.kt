// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** C14.2: layers in millimetres between the screen and the core, and wall types of one's own. */
class WallLayersTest {
    @Test
    fun aTypeOfThePaletteBecomesMillimetresAndGoesBackInMetres() {
        val type = JSONObject("""{"name":"ЖБ панель","layers":[{"material":"eps","name":"Пенополистирол (EPS)","thickness":0.05},{"material":"precast_concrete","name":"Сборный железобетон","thickness":0.16}]}""")
        val l = WallLayers.fromType(type)
        assertEquals(listOf(WallLayer("Пенополистирол (EPS)", 50.0), WallLayer("Сборный железобетон", 160.0)), l)
        assertEquals(210.0, WallLayers.totalMm(l), 1e-9)
        val back = WallLayers.toParams(l.map { if (it.mm == 160.0) it.copy(mm = 180.0) else it })
        assertEquals(0.18, back.getJSONObject(1).getDouble("thickness"), 1e-12)
    }

    @Test
    fun aWallWithoutLayersOffersOneOfItsThickness() {
        assertEquals(listOf(WallLayer("", 200.0)), WallLayers.fromReport(JSONObject("""{"kind":"wall","thickness":0.2}""")))
    }

    @Test
    fun wrongLayersAreNamed() {
        assertEquals(1 to "material", WallLayers.problem(listOf(WallLayer(" ", 10.0))))
        assertEquals(2 to "mm", WallLayers.problem(listOf(WallLayer("a", 10.0), WallLayer("b", Double.NaN))))
        assertNull(WallLayers.problem(listOf(WallLayer("a", 0.5))))
    }

    @Test
    fun anOwnTypeIsPutIntoThePaletteAndReplacedByName() {
        val items = """{"version":1,"categories":[{"id":"x","items":[{"id":"my_unit"}]}]}"""
        val once = JSONObject(WallLayers.putUserType(items, "Панель 180", listOf(WallLayer("Сборный железобетон", 180.0))))
        assertEquals("my_unit", once.getJSONArray("categories").getJSONObject(0).getJSONArray("items").getJSONObject(0).getString("id"))
        val twice = JSONObject(WallLayers.putUserType(once.toString(), "Панель 180", listOf(WallLayer("Сборный железобетон", 200.0))))
        val types = twice.getJSONArray("wall_types")
        assertEquals(1, types.length())
        assertEquals(0.2, types.getJSONObject(0).getJSONArray("layers").getJSONObject(0).getDouble("thickness"), 1e-12)
        assertTrue(types.getJSONObject(0).getString("id").startsWith("user_панель_180_"))
    }
}
