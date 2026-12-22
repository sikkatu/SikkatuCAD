// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** С25: the house sketch on the screen: the tools, their requests, the numbers and the findings of `sketch`. */
class HouseSketchTest {
    @Test
    fun aDrawingIsASketchByItsLayersAndALayerSaysItsStorey() {
        assertTrue(HouseSketch.isSketch(listOf("0", "SKT_PLOT")))
        assertTrue(HouseSketch.isSketch(listOf("skt_room")))
        assertFalse(HouseSketch.isSketch(listOf("0", "WALL", "SKT_LABEL")))
        assertEquals(1, HouseSketch.storeyOf("SKT_ROOM"))
        assertEquals(2, HouseSketch.storeyOf("SKT_LABEL-2"))
        assertNull(HouseSketch.storeyOf("SKT_PLOT"))
        assertNull(HouseSketch.storeyOf("WALL"))
    }

    @Test
    fun pointsGoOnTheGridOf100Mm() {
        assertEquals(Point2(1200.0, -300.0), HouseSketch.onGrid(Point2(1234.0, -251.0)))
        assertEquals(100.0, HouseSketch.gridOf("Millimeters"), 0.0)
        assertEquals("a sketch of another program in metres", 0.1, HouseSketch.gridOf("Meters"), 1e-12)
        assertEquals("a drawing that names no units", 100.0, HouseSketch.gridOf(null), 0.0)
    }

    @Test
    fun aRoomDrawnAsARectangleIsFourCornersWithItsKindAndName() {
        val p = HouseSketch.params(HouseSketch.Tool.ROOM, 2, listOf(Point2(0.0, 0.0), Point2(4000.0, 3000.0)), "kitchen", " Cocina ")!!
        assertEquals("room", p.getString("item"))
        assertEquals(2, p.getInt("storey"))
        assertEquals("kitchen", p.getString("kind"))
        assertEquals("Cocina", p.getString("name"))
        val pts = p.getJSONArray("pts")
        assertEquals(4, pts.length())
        assertEquals(4000.0, pts.getJSONArray(2).getDouble(0), 0.0)
        // a rectangle of no height is not a room
        assertNull(HouseSketch.params(HouseSketch.Tool.ROOM, 1, listOf(Point2(0.0, 0.0), Point2(4000.0, 0.0)), "hall"))
    }

    @Test
    fun aDoorIsAPointAndAWidthAndTheSiteHasNoStorey() {
        val d = HouseSketch.params(HouseSketch.Tool.DOOR, 1, listOf(Point2(10.0, 20.0)), reach = 500.0)!!
        assertEquals(HouseSketch.DOOR_MM, d.getDouble("width"), 0.0)
        assertEquals(500.0, d.getDouble("reach"), 0.0)
        val e = HouseSketch.params(HouseSketch.Tool.ENTRY, 3, listOf(Point2(1.0, 2.0)))!!
        assertFalse(e.has("storey"))
        assertNull(HouseSketch.params(HouseSketch.Tool.NORTH, 1, listOf(Point2(1.0, 2.0), Point2(1.0, 2.0))))
    }

    private val lang = object : HouseSketch.Lang {
        override fun area(m2: Double) = "$m2 m²"
        override fun side(m: Double) = "$m m"
        override fun plot(m2: Double, share: Double) = "$m2 m² / ${share * 100} %"
    }

    private val answered = JSONObject(
        """{"ok":false,
          "issues":[{"code":"sketch-open-contour","level":"error","handles":["2A"],"storey":1,"data":{"gap_mm":120}},
                    {"code":"sketch-stair-missing","level":"warning","handles":[],"storey":1}],
          "rooms":[{"h":"2A","storey":1,"area_m2":30.0,"at":[6000,5500],"pts":[[3000,3000],[9000,3000],[9000,8000],[3000,8000]],
                    "label":{"h":"2B","text":"Kitchen","kind":"kitchen"},"parts":["2B","2C"]},
                   {"h":"2D","storey":1,"area_m2":4.0,"at":[4000,4000],"pts":[[3000,3000],[5000,3000],[5000,5000],[3000,5000]],"label":null,"parts":[]},
                   {"h":"3B","storey":2,"area_m2":25.0,"at":[1,1],"pts":[[0,0],[5000,0],[5000,5000],[0,5000]],"label":null,"parts":[]}],
          "plot":{"h":"1F","area_m2":300.0,"built_share":0.25,"at":[1600,14200],"pts":[[0,0],[20000,0],[20000,15000],[0,15000]]}}"""
    )

    @Test
    fun theAnswerOfSketchGivesTheFindingsTheRoomsAndThePlot() {
        val info = HouseSketch.read(answered)
        assertFalse(info.ok)
        assertEquals(listOf("sketch-open-contour", "sketch-stair-missing"), info.issues.map { it.code })
        assertTrue(info.issues[0].error)
        assertEquals(listOf("2A"), info.issues[0].handles)
        assertEquals(120, info.issues[0].data!!.getInt("gap_mm"))
        val kitchen = info.rooms.first()
        assertEquals(listOf("Kitchen", "kitchen", "2B"), listOf(kitchen.name, kitchen.kind, kitchen.label))
        assertEquals(setOf("2B", "2C"), kitchen.parts)
        assertEquals(RectBounds(3000.0, 3000.0, 9000.0, 8000.0), kitchen.box)
        assertEquals(0.25, info.plot!!.share, 0.0)
    }

    @Test
    fun aTouchInTheMiddleOfARoomMeansTheSmallestRoomOfTheStoreyThere() {
        val rooms = HouseSketch.read(answered).rooms
        assertEquals("2A", HouseSketch.roomAt(rooms, 1, Point2(8000.0, 7000.0))!!.handle)
        assertEquals("the closet in the corner of the kitchen", "2D", HouseSketch.roomAt(rooms, 1, Point2(4000.0, 4000.0))!!.handle)
        assertEquals("3B", HouseSketch.roomAt(rooms, 2, Point2(4000.0, 4000.0))!!.handle)
        assertNull(HouseSketch.roomAt(rooms, 1, Point2(1000.0, 1000.0)))
        assertEquals(listOf("SKT_ROOM", "SKT_DOOR-3"), HouseSketch.otherStoreys(listOf("SKT_ROOM", "SKT_ROOM-2", "SKT_DOOR-3", "SKT_PLOT", "0"), 2))
    }

    @Test
    fun aRoomTurnedByAQuarterStaysOnTheGrid() {
        for (box in listOf(RectBounds(0.0, 0.0, 3000.0, 2000.0), RectBounds(400.0, 100.0, 3500.0, 2100.0), RectBounds(-700.0, 300.0, 200.0, 1500.0))) {
            val c = HouseSketch.turnCentre(box)
            for ((x, y) in listOf(box.minX to box.minY, box.maxX to box.maxY)) {
                val turned = Point2(c.x - (y - c.y), c.y + (x - c.x))
                assertEquals("a corner of $box", HouseSketch.onGrid(turned), turned)
            }
            assertEquals(0.0, Math.hypot(c.x - (box.minX + box.maxX) / 2, c.y - (box.minY + box.maxY) / 2), 100.0)
        }
    }

    @Test
    fun theNumbersAreThoseOfTheStoreyOnTheScreenInMetres() {
        val name = DxfText(Point2(5500.0, 5400.0), "Kitchen", 200.0, "SKT_LABEL", handle = "2B", width = 1000.0)
        val doc = DxfDocument("s", listOf(name), units = "Millimeters")
        val marks = HouseSketch.numbers(HouseSketch.read(answered), 1, doc, lang).on(SketchNumbersTest.screen(0.1, 2000, 1500))
        assertEquals(setOf("Kitchen\n30.0 m²", "4.0 m²", "6.0 m", "5.0 m", "2.0 m", "300.0 m² / 25.0 %"), marks.map { it.text }.toSet())
        assertTrue("the plot is on every storey", HouseSketch.numbers(HouseSketch.read(answered), 3, doc, lang).on(SketchNumbersTest.screen(0.1, 2000, 1500)).single().text.startsWith("300"))
    }

    /** 1.3.5 (Б4): the project folders first, "Share…" always last; errors stop a send, warnings do not. */
    @Test
    fun sendOffersTheFoldersAndAlwaysShare() {
        val t = HouseSketch.sendTargets(listOf("p01" to "p01 (House)", "p02" to "p02"))
        assertEquals(3, t.size)
        assertEquals(HouseSketch.SendTarget.Folder("p01", "p01 (House)"), t[0])
        assertEquals(HouseSketch.SendTarget.Share, t.last())
        assertEquals(listOf(HouseSketch.SendTarget.Share), HouseSketch.sendTargets(emptyList()))
        val warn = HouseSketch.Issue("sketch-label-many", false, emptyList(), 1, null)
        val error = HouseSketch.Issue("sketch-open-contour", true, emptyList(), 1, null)
        assertEquals(listOf(error), HouseSketch.blocking(listOf(warn, error)))
    }

    /** 1.3.5 (Б3): the 15 kinds of Sikkatu, "other" being a name of the person's own. */
    /** PR 3.13 of Sikkatu: the words of the new findings: five objects not read and the number of the rest, the corner. */
    @Test
    fun theNewFindingsOfTheSketchGiveTheirWords() {
        val items = (0 until 8).joinToString(",") { """{"h":"${40 + it}","layer":"SKT_ROOM","type":"CIRCLE"}""" }
        val (shown, more) = HouseSketch.unused(JSONObject("""{"items":[$items]}"""))
        assertEquals(5, shown.size)
        assertEquals(3, more)
        assertEquals(HouseSketch.Unused("CIRCLE", "SKT_ROOM", "40"), shown[0])
        assertEquals(Pair(emptyList<HouseSketch.Unused>(), 0), HouseSketch.unused(null))
        val (two, none) = HouseSketch.unused(JSONObject("""{"items":[{"h":"47","layer":"SKT_ROOM","type":"CIRCLE"},{"h":"48","layer":"SKT_PLOT","type":"LINE"}]}"""))
        assertEquals(listOf("47", "48"), two.map { it.handle })
        assertEquals(0, none)
        assertEquals(Pair(412345L, 6012345L), HouseSketch.originMetres(JSONObject("""{"origin_mm":[412345000,6012345000]}""")))
        assertNull(HouseSketch.originMetres(JSONObject("{}")))
        assertEquals(6, HouseSketch.suggestedUnits(JSONObject("""{"insunits":4,"suggest_insunits":6}""")))
        assertNull(HouseSketch.suggestedUnits(JSONObject("""{"insunits":4}""")))
    }

    @Test
    fun theKindsAreThoseOfSikkatu() {
        assertEquals(15, HouseSketch.KINDS.size + 1)
        assertTrue(HouseSketch.KINDS.containsAll(listOf("dining", "stair")))
        assertFalse(HouseSketch.KINDS.contains(HouseSketch.OTHER))
    }

    /**
     * 1.3.5: an empty sketch opens on 40 × 28 m. On the 1000 × 700 mm sheet of an empty drawing a plot drawn across the
     * screen is under the 3 m of the check (`sketch-units-suspect`); here even a fifth of the screen is a plot.
     */
    @Test
    fun anEmptySketchOpensOnASheetAPlotFitsOn() {
        val sketch = listOf("0", "SKT_PLOT", "SKT_ROOM", "SKT_LABEL", "SKT_ENTRY", "SKT_NORTH", "SKT_DOOR", "SKT_WINDOW", "SKT_STAIR")
        val sheet = HouseSketch.emptySheet(sketch)
        assertEquals(HouseSketch.SHEET, sheet)
        assertTrue(sheet.width / 5.0 >= 3000.0 && sheet.height / 5.0 >= 3000.0)
        assertEquals(RectBounds(0.0, 0.0, 1000.0, 700.0), HouseSketch.emptySheet(listOf("0")))
    }
}
