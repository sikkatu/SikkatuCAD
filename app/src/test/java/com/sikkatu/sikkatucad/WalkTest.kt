// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.hypot

/** A house of boxes: 10 x 8 m, a wall across with a door, a stair of 14 steps to a floor at 2.8 m. */
class WalkTest {
    private class Box(val x0: Double, val y0: Double, val z0: Double, val x1: Double, val y1: Double, val z1: Double)

    private val floor = Box(0.0, 0.0, -0.2, 10.0, 8.0, 0.0)
    private val walls = listOf(
        // the outer walls, with a door of 0.9 m in the front one from x = 2 to 2.9
        Box(0.0, 0.0, 0.0, 2.0, 0.2, 2.6), Box(2.9, 0.0, 0.0, 10.0, 0.2, 2.6), Box(2.0, 0.0, 2.1, 2.9, 0.2, 2.6),
        Box(0.0, 7.8, 0.0, 10.0, 8.0, 2.6), Box(0.0, 0.2, 0.0, 0.2, 7.8, 2.6), Box(9.8, 0.2, 0.0, 10.0, 7.8, 2.6),
        // across the house at x = 5, a door of 0.8 m at its far end
        Box(5.0, 0.2, 0.0, 5.12, 6.8, 2.6), Box(5.0, 7.6, 0.0, 5.12, 7.8, 2.6), Box(5.0, 6.8, 2.1, 5.12, 7.6, 2.6),
    )
    private val door = Box(2.0, 0.05, 0.0, 2.9, 0.1, 2.1)
    // up along y at x = 8 to 9.2, 14 steps of 0.2 x 0.27 m, solid below
    private val stair = (0 until 14).map { Box(8.0, 1.5 + it * 0.27, 0.0, 9.2, 1.5 + (it + 1) * 0.27, (it + 1) * 0.2) }
    // the floor above lies round the stair
    private val upper = listOf(Box(0.0, 0.0, 2.6, 8.0, 8.0, 2.8), Box(8.0, 5.28, 2.6, 10.0, 8.0, 2.8))

    private fun mesh(boxes: List<Box>): MeshModel {
        val b = SkmbBuilder()
        for ((i, x) in boxes.withIndex()) {
            val at = SkmbBuilder.CUBE_POS.mapIndexed { k, v ->
                (when (k % 3) { 0 -> x.x0 + v * (x.x1 - x.x0); 1 -> x.y0 + v * (x.y1 - x.y0); else -> x.z0 + v * (x.z1 - x.z0) }).toFloat()
            }
            b.add(SkmbBuilder.El(i + 1, at.toFloatArray(), SkmbBuilder.CUBE_IDX, flags = 1))
        }
        return MeshModel.parse(b.build(), listOf("") + boxes.indices.map { "e$it" })
    }

    private val all = listOf(floor) + walls + door + stair + upper
    private val model = mesh(all)
    private val c = model.centre
    private val world = WalkWorld(model, { all[it.id - 1] !== door }, -0.15 - c[2], listOf(floatArrayOf((0 - c[0]).toFloat(), (0 - c[1]).toFloat(), (10 - c[0]).toFloat(), (8 - c[1]).toFloat())))
    private val steps = world.Steps()

    private fun at(x: Double, y: Double, z: Double) = doubleArrayOf(x - c[0], y - c[1], z - c[2])
    private fun back(p: DoubleArray) = p.mapIndexed { i, v -> v + c[i] }

    @Test
    fun floorsStepsAndTheGroundCarry() {
        fun h(x: Double, y: Double, top: Double) = at(x, y, top).let { world.floorAt(it[0], it[1], it[2]) }?.plus(c[2])
        assertEquals(0.0, h(1.0, 1.0, 1.0)!!, 1e-6)
        assertEquals("the floor above, from above", 2.8, h(1.0, 1.0, 5.0)!!, 1e-6)
        assertEquals("the third step", 0.6, h(8.5, 1.5 + 2.5 * 0.27, 1.0)!!, 1e-6)
        assertEquals("the ground before the house", -0.15, h(2.5, -3.0, 0.3)!!, 1e-6)
        assertNull("the ground is not in the air", h(2.5, -3.0, -0.5))
    }

    @Test
    fun wallsStopAndOnePassesAlongThem() {
        val p = back(steps.free(at(4.95, 3.0, 0.0)[0], at(4.95, 3.0, 0.0)[1], -c[2])!!)
        assertEquals("a quarter of a metre from the wall", 4.75, p[0], 0.01)
        assertEquals(3.0, p[1], 1e-6)
        // slantwise into the wall for two seconds: along it to its door side, never through it
        val w = Walker(world, at(4.0, 2.0, 0.0)[0], at(4.0, 2.0, 0.0)[1], -c[2], 45.0)
        w.ahead = 1f
        repeat(60) { w.step(1 / 30.0) }
        assertEquals(4.75, w.x + c[0], 0.01)
        assertTrue("${w.y + c[1]}", w.y + c[1] > 4.8)
        w.through = true
        repeat(30) { w.step(1 / 30.0) }
        assertTrue("walls do not stop when they are not to", w.x + c[0] > 5.5)
    }

    @Test
    fun aWayLeadsInAtTheDoorRoundTheWallAndUpTheStair() {
        val way = steps.way(at(2.5, -3.0, -0.15), at(1.0, 7.0, 2.8))
        assertNotNull(way)
        val w = Walker(world, at(2.5, -3.0, -0.15)[0], at(2.5, -3.0, -0.15)[1], -0.15 - c[2], 0.0)
        w.follow(way!!)
        var high = 0.0
        var acrossAt = Double.NaN
        var before = w.x + c[0]
        var n = 0
        while (w.step(1 / 30.0) && n++ < 3000) {
            val x = w.x + c[0]
            if (before < 5.06 && x >= 5.06 && w.z + c[2] < 1) acrossAt = w.y + c[1]
            before = x
            high = maxOf(high, w.z + c[2])
        }
        assertTrue("in ${n / 30} s", n in 200..2000)
        assertEquals("through the door in the wall across", 7.2, acrossAt, 0.25)
        assertEquals(2.8, high, 1e-6)
        assertEquals(1.0, w.x + c[0], 0.1)
        assertEquals(7.0, w.y + c[1], 0.1)
        assertEquals("the eyes", 4.4, w.eye[2] + c[2], 0.01)
    }

    /** Two pictures a second, on a weak phone with a heavy model: as far as with sixty, and no further through a wall. */
    @Test
    fun slowPicturesDoNotSlowTheWalk() {
        fun walked(each: Double, seconds: Double, x: Double): DoubleArray {
            val w = Walker(world, at(x, 1.0, 0.0)[0], at(x, 1.0, 0.0)[1], -c[2], 0.0)
            w.ahead = 1f
            repeat((seconds / each).toInt()) { w.step(each) }
            return doubleArrayOf(w.x + c[0], w.y + c[1])
        }
        assertEquals(1.0 + 2 * Walker.SPEED, walked(0.5, 2.0, 2.0)[1], 0.01)
        assertEquals(walked(1 / 60.0, 2.0, 2.0)[1], walked(0.5, 2.0, 2.0)[1], 0.05)
        assertEquals("the wall at the end of the room", walked(1 / 60.0, 6.0, 2.0)[1], walked(0.5, 6.0, 2.0)[1], 0.05)
    }

    @Test
    fun whatCannotBeReachedIsWalkedTowards() {
        // a closed door: with it in the way nobody gets in
        val shut = WalkWorld(model, { true }, -0.15 - c[2], world.floors).Steps()
        val way = shut.way(at(2.5, -3.0, -0.15), at(1.0, 3.0, 0.0))!!
        val end = back(way.last())
        assertTrue("outside, round the corner, before the nearest wall: $end", end[0] < 0.0 && hypot(end[0] - 1.0, end[1] - 3.0) < 1.5)
    }

    /** A beam across the stair: the feet have room, the head has not, and it is said how high it is. */
    @Test
    fun aBeamAcrossTheStairIsTold() {
        val beam = Box(7.0, 3.0, 2.2, 10.0, 3.3, 2.6)
        val m = mesh(all + beam)
        val low = WalkWorld(m, { it.id != all.indexOf(door) + 1 }, -0.15, world.floors)
        val w = Walker(low, 8.6, 1.2, 0.0, 0.0)
        w.ahead = 1f
        var told: Double? = null
        var stood = 0.0
        repeat(90) {
            w.step(1 / 30.0)
            if (told == null) w.low?.let {
                told = it
                stood = w.z
            }
        }
        assertTrue("before the beam: ${w.y}", w.y in 2.4..2.8)
        assertEquals("from the step on which one stands or would stand", 2.2 - stood, told!!, 0.21)
        // an ordinary wall says nothing of the sort
        val wall = Walker(world, 4.0, 3.0, 0.0, 90.0)
        wall.ahead = 1f
        repeat(60) {
            wall.step(1 / 30.0)
            assertNull(wall.low)
        }
    }

    @Test
    fun oneFallsFromAnEdgeAndLandsOnTheFloor() {
        // off the floor above into the hole of the stair
        val w = Walker(world, at(7.5, 3.0, 2.8)[0], at(7.5, 3.0, 2.8)[1], 2.8 - c[2], 90.0)
        w.ahead = 1f
        repeat(20) { w.step(1 / 30.0) }
        w.ahead = 0f
        repeat(120) { w.step(1 / 30.0) }
        assertTrue("on the stair or beside it: ${w.z + c[2]}", w.z + c[2] in -0.01..2.0)
    }

    @Test
    fun theRoomOneIsInIsKnownByItsOutline() {
        fun room(name: String?, long: String?, x: Double, floor: Double) = """{"name":${name?.let { "\"$it\"" }},"long_name":${long?.let { "\"$it\"" }},"storey_name":"1","area":12.0,"floor":$floor,"top":${floor + 3},
            "label_at":[${x + 1},1],"outline":[[$x,0],[${x + 4},0],[${x + 4},3],[$x,3]],"holes":[[[${x + 2},1],[${x + 3},1],[${x + 3},2],[${x + 2},2]]]}"""
        val rooms = WalkRooms.parse(org.json.JSONObject("""{"rooms":[${room("spc-3", "Кухня", 0.0, 0.0)},${room("12a", "Hall", 4.0, 0.0)},${room("Bath", null, 0.0, 3.0)},${room(null, null, 4.0, 3.0)}]}"""))
        assertEquals(listOf("Кухня", "12a Hall", "Bath", ""), rooms.all.map { it.name })
        assertEquals("Кухня", rooms.at(1.0, 1.0, 0.0)?.name)
        assertEquals("a step above its floor is the room too", "12a Hall", rooms.at(5.0, 2.5, 0.2)?.name)
        assertEquals("Bath", rooms.at(1.0, 1.0, 2.95)?.name)
        assertNull("in a shaft in the middle of it", rooms.at(2.5, 1.5, 0.0))
        assertNull(rooms.at(9.0, 1.0, 0.0))
    }

    @Test
    fun aPlaceToStandIsFoundOnAnyFloor() {
        val p = back(steps.standing(at(5.06, 3.0, 0.0)[0], at(5.06, 3.0, 0.0)[1], -0.1 - c[2], 0.3 - c[2])!!)
        assertEquals(0.0, p[2], 1e-6)
        assertTrue("beside the wall: $p", p[0] < 4.76 || p[0] > 5.36)
        assertEquals(2.8, back(steps.standing(at(9.0, 3.0, 0.0)[0], at(9.0, 3.0, 0.0)[1], 2.6 - c[2], 3.0 - c[2])!!)[2], 1e-6)
        assertNull(steps.standing(0.0, 0.0, 10.0, 11.0))
    }
}
