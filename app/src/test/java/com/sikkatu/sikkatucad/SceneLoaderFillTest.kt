// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** T18: the scene's FILL primitive (hatch regions) becomes a [DxfFill]. Loops come as flat x, y, z lists. */
class SceneLoaderFillTest {
    private fun load(prims: String) =
        SceneLoader.fromSceneJson("t.dxf", JSONObject("""{"prims":$prims,"layers":[]}"""))

    @Test
    fun loopsKeepTheirPointsLayerAndHandle() {
        val doc = load(
            """[{"k":"FILL","loops":[[0,0,0,10,0,0,10,10,0,0,10,0],[2,2,0,4,2,0,4,4,0,2,4,0]],"l":"HATCH","h":"AB"}]"""
        )
        val fill = doc.entities.single() as DxfFill
        assertEquals(2, fill.loops.size)
        assertEquals(4, fill.loops[0].size)
        assertEquals(Point2(4.0, 4.0), fill.loops[1][2])
        assertEquals("HATCH", fill.layer)
        assertEquals("AB", fill.handle)
    }

    @Test
    fun aLoopOfTwoPointsPaintsNothingAndKeepsItsPlace() {
        val doc = load("""[{"k":"FILL","loops":[[0,0,0,1,1,0]],"l":"X"},{"k":"LINE","p":[0,0,0,5,5,0],"l":"0"}]""")
        // the numbers of `parts` in a scene count every primitive: one that shows nothing is an object without points
        assertEquals(2, doc.entities.size)
        assertTrue(doc.entities[1] is DxfLine)
        assertEquals(RectBounds(0.0, 0.0, 5.0, 5.0), RectBounds.fromEntities(doc.entities))
    }

    @Test
    fun fillsCountInTheExtents() {
        val doc = load("""[{"k":"FILL","loops":[[0,0,0,10,0,0,10,10,0,0,10,0]],"l":"H"}]""")
        val b = RectBounds.fromEntities(doc.entities)
        assertEquals(0.0, b.minX, 0.0)
        assertEquals(10.0, b.maxX, 0.0)
        assertEquals(10.0, b.maxY, 0.0)
    }

    @Test
    fun aFillAFaceAndAPointKeepTheirColour() {
        val doc = load(
            """[{"k":"FILL","loops":[[0,0,0,10,0,0,10,10,0]],"l":"H","col":16711680},
                {"k":"FACE","p":[0,0,0,1,0,0,1,1,0],"l":"H","col":65280,"fill":true},{"k":"POINT","p":[1,1,0],"l":"H","col":255}]"""
        )
        assertEquals(listOf(0xFF0000, 0x00FF00, 0x0000FF), doc.entities.map { it.color })
    }

    @Test
    fun whatIsNotDrawnIsCountedByType() {
        val doc = SceneLoader.fromSceneJson(
            "t.dxf", JSONObject("""{"prims":[],"layers":[],"unsupported":{"IMAGE":2,"PANIC::IMAGE":1,"CYCLE::DOOR":4,"XREF":1}}""")
        )
        assertEquals(mapOf("IMAGE" to 3, "XREF" to 1), doc.notShown())
    }

    @Test
    fun anArcTakesWhatIsDrawnOfItAndNotItsWholeCircle() {
        fun box(from: Double, to: Double) = RectBounds.fromEntities(listOf(DxfArc(Point2(180.0, 100.0), 30.0, from, to, "0")))
            .let { b -> listOf(b.minX, b.minY, b.maxX, b.maxY).map { Math.round(it * 10) / 10.0 } }
        assertEquals("the corner of a plate", listOf(150.0, 70.0, 180.0, 100.0), box(180.0, 270.0))
        assertEquals("over the top", listOf(154.0, 115.0, 206.0, 130.0), box(30.0, 150.0))
        assertEquals("through zero", listOf(201.2, 78.8, 210.0, 121.2), box(315.0, 45.0))
        assertEquals("a whole one", listOf(150.0, 70.0, 210.0, 130.0), box(0.0, 360.0))
    }

    /** What covers the drawing under it is a mask, a picture has its corners, a body is seen in 3D: each is one object. */
    @Test
    fun masksPicturesAndBodiesAreOneObjectEach() {
        val doc = load(
            """[{"k":"FILL","ty":"WIPEOUT","loops":[[0,0,0,10,0,0,10,10,0]],"l":"M","h":"A1"},
                {"k":"IMAGE","file":"/no/such/photo.jpg","at":[0,0,0,4,0,0,0,3,0],"edge":[0,0,0,4,0,0,4,3,0,0,3,0],"l":"P","h":"A2"},
                {"k":"MESH","triangles":12,"l":"B","h":"A3"},
                {"k":"LINE","p":[0,0,0,5,5,0],"l":"0","h":"A4"}]"""
        )
        assertEquals(listOf("A1", "A2", "A3", "A4"), doc.entities.map { it.handle })
        assertTrue((doc.entities[0] as DxfFill).mask)
        val picture = doc.entities[1] as DxfPicture
        assertEquals(listOf(Point2(0.0, 0.0), Point2(4.0, 0.0), Point2(0.0, 3.0)), picture.at)
        assertEquals(4, picture.edge.size)
        assertEquals("a body has no surface on the sheet", RectBounds(0.0, 0.0, 10.0, 10.0), RectBounds.fromEntities(doc.entities))
    }
}
