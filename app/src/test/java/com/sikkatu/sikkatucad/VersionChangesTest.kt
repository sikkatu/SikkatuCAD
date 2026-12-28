// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.ByteArrayOutputStream
import java.util.Locale
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The difference of two versions in words and in one picture. */
class VersionChangesTest {
    private val before = AppLanguage.currentLocale

    @After
    fun asBefore() = AppLanguage.remember(before)

    private val model = JSONObject(
        """{"format":"ifc","total":2,"totals":{"added":0,"removed":1,"changed":3,"unchanged":9},"changes":[
            {"kind":"changed","guid":"W","class":"IfcWallStandardCase","name":"wal-15","storey":"1","box":[[0,1,2],[3,4,5]],
             "what":[{"field":"moved","by":[0,0.2,-0.05],"distance":0.2062},{"field":"length","old":3.3,"new":3.55}],
             "with":[{"kind":"removed","guid":"V","class":"IfcWall","name":"wal-2"},{"kind":"changed","guid":"D","class":"IfcDoor","name":"d","what":[{"field":"moved","by":[0,0.2,0],"distance":0.2}]},
              {"kind":"changed","guid":"R","class":"IfcSpace","name":"Hall","what":[{"field":"quantity","name":"NetFloorArea","old":24.3225,"new":25.015}]}]},
            {"kind":"changed","guid":"N","old_guid":"O","class":"IfcPump","name":null,"storey":null,
             "what":[{"field":"property","set":"P","name":"Fire","old":null,"new":true},{"field":"turned","degrees":-30}]}]}""",
    )

    private val drawing = JSONObject(
        """{"format":"drawing","units":"Millimeters","total":4,"totals":{"added":1,"removed":1,"changed":2,"unchanged":9},"changes":[
            {"kind":"changed","h":"A","type":"TEXT","layer":"T","text":"Kitchen\nnew","box":[[0,0],[10,10]],"layout":"A3","what":[{"field":"text","old":"Kitchen","new":"Kitchen\nnew"},{"field":"color","old":{"aci":256},"new":{"rgb":[1,2,3]}}]},
            {"kind":"changed","type":"LAYER","name":"T","what":[{"field":"color","old":65280,"new":255},{"field":"off","old":false,"new":true}]},
            {"kind":"changed","box":[[0,0],[5,5]],"what":[{"field":"redrawn","added":1,"removed":1}],"with":[{"kind":"added","h":"B","type":"LINE","layer":"0"},{"kind":"removed","h":"C","type":"LINE","layer":"0"}]},
            {"kind":"changed","h":"V","type":"VIEWPORT","layer":"0","what":[{"field":"scale","old":50,"new":100}]}]}""",
    )

    private fun read(reply: JSONObject, folder: String = "values", locale: Locale = Locale.ENGLISH): VersionChanges {
        AppLanguage.remember(locale)
        return VersionChanges(reply, Words(folder).say)
    }

    private fun lines(c: VersionChanges.Change) = listOf("${c.kind.sign} ${c.said.title}") + c.said.words + listOfNotNull(c.after)

    @Test
    fun anEditOfAWallIsToldWithWhatFollowedFromIt() {
        val all = read(model)
        val wall = all.changes[0]
        assertEquals(
            listOf("≠ Walls: wal-15 · 1", "Moved by 206.2 mm (Y +200, Z −50)", "Length: 3,300 mm → 3,550 mm", "With it: Walls 1, Doors 1, Rooms 1"),
            lines(wall),
        )
        assertEquals(listOf("− Walls: wal-2", "≠ Doors: d", "≠ Rooms: Hall"), wall.others.map { "${it.kind.sign} ${it.title}" })
        assertEquals(listOf("Area: 24.32 m² → 25.02 m²"), wall.others[2].words)
        assertArrayEquals(doubleArrayOf(0.0, 1.0, 2.0, 3.0, 4.0, 5.0), wall.box, 0.0)
        assertEquals(listOf("W", "V", "D", "R"), wall.things.map { it.key })
        assertEquals(1, all.count(VersionChanges.Kind.REMOVED))

        val pump = all.changes[1]
        assertEquals(listOf("≠ Pump", "Fire: — → yes", "Turned by -30°"), lines(pump))
        assertEquals("O", pump.things.single().was)
        assertNull("it has no place", pump.box)
    }

    /** The list as a table: a line for an edit, then one for each object that followed, all with the number of the edit. */
    @Test
    fun theListIsATable() {
        val sheet = read(model).sheets("Compare versions", "a.ifc → b.ifc").single()
        val rows = sheet.rows.map { row -> row.map { c -> (c as? Table.Text)?.text ?: (c as? Table.Number)?.let { Table.shown(it) } } }
        assertEquals(listOf(listOf("Compare versions"), listOf("a.ifc → b.ifc"), listOf("Edit", "Kind", "Name", "What is different", "GUID")), rows.take(3))
        assertEquals(listOf("1", "Changed", "Walls: wal-15 · 1", "Moved by 206.2 mm (Y +200, Z −50); Length: 3,300 mm → 3,550 mm", "W"), rows[3])
        assertEquals(listOf("1", "Removed", "Walls: wal-2", null, "V"), rows[4])
        assertEquals(listOf("2", "Changed", "Pump", "Fire: — → yes; Turned by -30°", "N"), rows.last())
        assertEquals(3 + 5, rows.size)
        assertEquals(listOf(Table.Look.SECTION, Table.Look.PLAIN), sheet.rows.slice(3..4).map { it[0]!!.look })
        val drawn = read(drawing).sheets("Compare versions", "").single().rows
        assertEquals("Handle", (drawn[2][4] as Table.Text).text)
        assertEquals("Text «Kitchen new» · T · Sheet “A3”", (drawn[3][2] as Table.Text).text)
        // a layer has no number
        assertNull(drawn[4][4])
        for (f in listOf(Table.Format.ODS, Table.Format.XLSX)) f.write(read(drawing).sheets("Compare versions", ""), ByteArrayOutputStream())
    }

    @Test
    fun aDrawingIsToldInItsOwnWordsAndUnits() {
        val all = read(drawing)
        assertEquals(listOf("≠ Text «Kitchen new» · T", "Text: «Kitchen» → «Kitchen new»", "Colour: By layer → RGB 1, 2, 3"), lines(all.changes[0]))
        assertEquals("A3", all.changes[0].sheet)
        assertEquals(listOf("≠ Layer: T", "Colour: #00FF00 → #0000FF", "Hidden: no → yes"), lines(all.changes[1]))
        assertEquals(emptyList<VersionChanges.Thing>(), all.changes[1].things)
        assertEquals(listOf("≠ A place of the drawing", "Drawn anew: 1 removed, 1 added"), lines(all.changes[2]))
        assertEquals(listOf("B", "C"), all.changes[2].things.map { it.key })
        assertEquals(listOf("≠ Viewport · 0", "Scale: 1:50 → 1:100"), lines(all.changes[3]))
    }

    @Test
    fun everyLanguageHasTheWords() {
        for ((folder, tag) in listOf("values-ru" to "ru", "values-zh" to "zh", "values-es" to "es-MX", "values-th" to "th")) {
            for (reply in listOf(model, drawing)) read(reply, folder, Locale.forLanguageTag(tag)).changes.forEach { lines(it) }
        }
        assertEquals("Сдвинуто на 206,2 мм (Y +200, Z −50)", read(model, "values-ru", Locale.forLanguageTag("ru")).changes[0].said.words[0])
    }

    // ---- the picture

    private fun line(h: String, y: Double) = DxfLine(Point2(0.0, y), Point2(100.0, y), "0", handle = h, color = 0xFFFFFF)

    private fun sheet(vararg all: DxfEntity) = DxfDocument("a.dxf", all.toList(), "Millimeters")

    private fun thing(kind: VersionChanges.Kind, key: String, was: String = key, body: Boolean = true) = VersionChanges.Thing(kind, key, was, false, body)

    @Test
    fun bothVersionsOfADrawingAreInOnePicture() {
        val old = sheet(line("1", 0.0), line("2", 10.0), line("3", 20.0), line("5", 40.0))
        val new = sheet(line("1", 0.0), line("7/4", 15.0), line("4", 30.0), line("5", 40.0))
        val things = listOf(
            thing(VersionChanges.Kind.CHANGED, "7", was = "2"),
            thing(VersionChanges.Kind.REMOVED, "3"),
            thing(VersionChanges.Kind.ADDED, "4"),
            thing(VersionChanges.Kind.CHANGED, "5", body = false),
        )
        fun seen(look: VersionPicture.Look) = VersionPicture.drawing(old, new, things, look).entities.map { (it as DxfLine).start.y to it.color }
        val (rest, others) = seen(VersionPicture.Look.BOTH).partition { it.first == 0.0 }
        assertEquals("what did not change is there once", 1, rest.size)
        assertEquals(
            listOf(10.0 to VersionPicture.REMOVED, 20.0 to VersionPicture.REMOVED, 15.0 to VersionPicture.CHANGED, 30.0 to VersionPicture.ADDED, 40.0 to VersionPicture.CHANGED),
            others,
        )
        assertEquals(listOf(10.0 to VersionPicture.CHANGED, 20.0 to VersionPicture.REMOVED, 40.0 to VersionPicture.CHANGED), seen(VersionPicture.Look.WAS).drop(1))
        assertEquals(listOf(15.0 to VersionPicture.CHANGED, 30.0 to VersionPicture.ADDED, 40.0 to VersionPicture.CHANGED), seen(VersionPicture.Look.NOW).drop(1))
    }

    /** Cubes of a metre with their middles at [at] along x, in a model whose centre is [centre], as `mesh_buffers` gives it. */
    private fun cube(centre: Double, vararg at: Float): VersionPicture.Meshes {
        val b = SkmbBuilder(doubleArrayOf(centre, 0.0, 0.0))
        at.forEachIndexed { i, x -> b.add(SkmbBuilder.El(i + 1, SkmbBuilder.CUBE_POS, SkmbBuilder.CUBE_IDX, matrix = SkmbBuilder.translation(x - 0.5f, 0f, 0f))) }
        return VersionPicture.Meshes(b.build(), listOf("") + at.indices.map { "G$it" })
    }

    @Test
    fun bothVersionsOfAModelAreInOneWorld() {
        // G0 stays, G1 was at 10 and is at 12 now, G2 is gone; the older model counts from another centre
        val new = cube(100.0, 0f, 12f)
        val old = cube(90.0, 10f, 20f, 40f)
        val things = listOf(thing(VersionChanges.Kind.CHANGED, "G1"), thing(VersionChanges.Kind.REMOVED, "G2"))
        val m = VersionPicture.model(old, new, things, VersionPicture.Look.BOTH)
        fun where(e: MeshElement) = m.centre[0] + (e.lo[0] + e.hi[0]) / 2
        val seen = m.elements.map { Triple(m.guidOf(it.id), where(it), it.rgba[3] >= 0.999f) }.sortedBy { it.second }
        assertEquals(listOf(Triple("G0", 100.0, false), Triple("G1", 110.0, false), Triple("G1", 112.0, true), Triple("G2", 130.0, false)), seen)
        assertEquals(12 * 4, m.triangleCount)
        assertEquals(0, m.droppedTriangles)
        assertEquals(3, VersionPicture.model(old, null, things, VersionPicture.Look.WAS).elements.size)
        assertEquals(2, VersionPicture.model(null, new, things, VersionPicture.Look.NOW).elements.size)
    }
}
