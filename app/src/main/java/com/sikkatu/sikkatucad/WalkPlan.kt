// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.hypot
import kotlin.math.sqrt

/**
 * A walk through a model before its first step: what stops and carries ([world]), the doors (they open by themselves, so they
 * stop nobody), the storeys to go to, and where one starts: before the front door, looking at it.
 */
class WalkPlan private constructor(
    val world: WalkWorld,
    /** Image ids of the doors with their middles in plan and heights: x, y, lo, hi. */
    val doors: List<Pair<Int, DoubleArray>>,
    /** The storeys with the height of their floor, from below. */
    val storeys: List<Storey>,
    /** Feet and the direction of the eyes. */
    val start: DoubleArray,
    val heading: Double,
    /** The model has its own ground, a site: none is drawn. */
    val ownGround: Boolean,
) {
    class Storey(val name: String, val floor: Double)

    /** On which storey one is with the feet at [z]; null: below all of them. */
    fun storeyAt(z: Double): Storey? = storeys.lastOrNull { it.floor <= z + ON_FLOOR }

    /** The doors that are open for one who stands at the place. */
    fun open(x: Double, y: Double, z: Double): Set<Int> =
        doors.filter { (_, d) -> hypot(d[0] - x, d[1] - y) < OPENS && z + WalkWorld.HEAD > d[2] && z < d[3] }.mapTo(HashSet()) { it.first }

    companion object {
        /** A slab above the floor of the storey, as thick as a floor is at most, still is on it. */
        private const val ON_FLOOR = 0.6
        private const val OPENS = 1.6

        /** The ground lies so far below the floor of the house when the model has none: one step. */
        private const val SILL = 0.15

        private const val AT_DOOR = 0.7

        /** From so far one sees the front of the house; from the second when there is no room for it. */
        private val BEFORE_DOOR = listOf(8.0, 4.0, 2.0)
        private const val BEFORE_HOUSE = 6.0
        private const val DIRECTIONS = 16

        private val DOORS = setOf("door")
        private val GROUND = setOf("IfcSite", "IfcGeographicElement", "IfcEarthworksFill", "IfcEarthworksCut")

        /**
         * [shown]: whether an element is on the screen. [azimuth]: from where the camera looks at the house (degrees from +Y), the
         * side to start from when the model has no door to the outside.
         */
        fun of(m: MeshModel, groups: LookGroups?, shown: (Int) -> Boolean, azimuth: Double): WalkPlan {
            fun kind(e: MeshElement) = groups?.kind(e.id)
            val doors = m.elements.filter { kind(it)?.name in DOORS && it.triangleCount > 0 }
            val ids = doors.mapTo(HashSet()) { it.id }
            // the storey at the height 0 is where one comes in
            val rows = groups?.storeys.orEmpty().filter { it.elevation != null }.sortedBy { it.elevation }
            val storeys = rows.map { Storey(it.name, it.elevation!! - m.centre[2]) }
            val home = rows.minByOrNull { abs(it.elevation!!) }?.let { it.elevation!! - m.centre[2] } ?: m.lo[2].toDouble()

            val site = m.elements.filter { kind(it)?.cls in GROUND && it.triangleCount > 0 }
            // the floors on which the walls of the entrance storey stand
            val slabs = m.elements.filter { kind(it)?.name in setOf("slab", "footing") && it.hi[2] in (home - 0.8)..(home + 0.5) }
                .sortedByDescending { (it.hi[0] - it.lo[0]) * (it.hi[1] - it.lo[1]) }.take(MOST_FLOORS)
            val body = m.elements.filter { kind(it)?.name in setOf("wall", "column") && it.lo[2] < home + 1.5 && it.hi[2] > home + 0.5 }
            val house = when {
                slabs.isNotEmpty() -> slabs.map { floatArrayOf(it.lo[0], it.lo[1], it.hi[0], it.hi[1]) }
                body.isNotEmpty() -> listOf(floatArrayOf(body.minOf { it.lo[0] }, body.minOf { it.lo[1] }, body.maxOf { it.hi[0] }, body.maxOf { it.hi[1] }))
                else -> listOf(floatArrayOf(m.fitLo[0], m.fitLo[1], m.fitHi[0], m.fitHi[1]))
            }
            val near = doors.filter { it.lo[2] in (home - 1.0)..(home + 1.0) }
            val sill = near.minOfOrNull { it.lo[2].toDouble() }?.let { kotlin.math.min(it, home) } ?: home
            val ground = if (site.isEmpty()) sill - SILL else m.lo[2] - 100.0
            val world = WalkWorld(m, { shown(it.id) && it.id !in ids }, ground, house)
            val steps = world.Steps()

            fun covered(x: Double, y: Double, z: Double) = (world.floorAt(x, y, 1e9) ?: -1e9) > z + WalkWorld.HEAD
            fun groundAt(x: Double, y: Double) = world.floorAt(x, y, sill + 1.0)

            // out of a door on that side of it where there is no roof overhead and no floor of the house
            var start: DoubleArray? = null
            var heading = 0.0
            for (d in near.sortedByDescending { (it.hi[2] - it.lo[2]) * hypot(it.hi[0] - it.lo[0], it.hi[1] - it.lo[1]) }) {
                val n = across(m, d) ?: continue
                val x = 0.5 * (d.lo[0] + d.hi[0])
                val y = 0.5 * (d.lo[1] + d.hi[1])
                for (far in BEFORE_DOOR) for (side in listOf(1, -1)) {
                    if (start != null) break
                    val px = x + side * n[0] * far
                    val py = y + side * n[1] * far
                    if (house.any { px > it[0] && py > it[1] && px < it[2] && py < it[3] } || covered(px, py, sill)) continue
                    val z = groundAt(px, py) ?: continue
                    if (z > sill + 0.5 || steps.free(px, py, z) == null) continue
                    // a door inside the house is seen from outside too, through a window: one walks to the front door without a wall between
                    val near = steps.free(x + side * n[0] * AT_DOOR, y + side * n[1] * AT_DOOR, z)
                    val floor = near?.let { world.floorUnder(it[0], it[1], d.lo[2].toDouble()) }
                    if (near == null || floor == null || !steps.straight(doubleArrayOf(px, py, z), doubleArrayOf(near[0], near[1], floor))) continue
                    start = doubleArrayOf(px, py, z)
                    heading = Math.toDegrees(atan2(x - px, y - py))
                }
                if (start != null) break
            }
            if (start == null) {
                val lo = doubleArrayOf(house.minOf { it[0] }.toDouble(), house.minOf { it[1] }.toDouble())
                val hi = doubleArrayOf(house.maxOf { it[2] }.toDouble(), house.maxOf { it[3] }.toDouble())
                val x = 0.5 * (lo[0] + hi[0])
                val y = 0.5 * (lo[1] + hi[1])
                val far = 0.5 * hypot(hi[0] - lo[0], hi[1] - lo[1]) + BEFORE_HOUSE
                for (k in 0 until DIRECTIONS) {
                    val a = Math.toRadians(azimuth + (if (k % 2 == 0) k / 2 else -(k + 1) / 2) * 360.0 / DIRECTIONS)
                    val px = x + far * kotlin.math.sin(a)
                    val py = y + far * kotlin.math.cos(a)
                    val z = groundAt(px, py) ?: continue
                    if (covered(px, py, z) || steps.free(px, py, z) == null) continue
                    start = doubleArrayOf(px, py, z)
                    heading = Math.toDegrees(atan2(x - px, y - py))
                    break
                }
                if (start == null) start = doubleArrayOf(x, y - far, if (site.isEmpty()) ground else sill)
            }
            val places = doors.map { it.id to doubleArrayOf(0.5 * (it.lo[0] + it.hi[0]), 0.5 * (it.lo[1] + it.hi[1]), it.lo[2].toDouble(), it.hi[2].toDouble()) }
            return WalkPlan(world, places, storeys, start, heading, site.isNotEmpty())
        }

        private const val MOST_FLOORS = 8

        /** The direction that leads through a door: across its largest upright face. */
        private fun across(m: MeshModel, d: MeshElement): DoubleArray? {
            var first = 0
            for (e in m.elements) {
                if (e === d) break
                first += e.triangleCount * 3
            }
            var most = 0.0
            var best: DoubleArray? = null
            for (t in first until first + d.triangleCount * 3 step 3) {
                val p = List(3) { k ->
                    val at = m.indexData.getInt((t + k) * 4) * MeshModel.STRIDE
                    DoubleArray(3) { m.vertexData.getFloat(at + 4 * it).toDouble() }
                }
                val n = CutPlane.cross(DoubleArray(3) { p[1][it] - p[0][it] }, DoubleArray(3) { p[2][it] - p[0][it] })
                val area = sqrt(CutPlane.dot(n, n))
                if (area <= most || abs(n[2]) > 0.1 * area) continue
                most = area
                val flat = hypot(n[0], n[1])
                best = doubleArrayOf(n[0] / flat, n[1] / flat)
            }
            return best
        }
    }
}

/** The rooms of a model (`rooms`), to say in which one a person is. Coordinates of the model, not of the mesh. */
class WalkRooms(val all: List<Room>) {
    class Room(val name: String, val area: Double, val floor: Double, val top: Double, val outline: List<DoubleArray>, val holes: List<List<DoubleArray>>, val at: DoubleArray, val storey: String)

    fun at(x: Double, y: Double, z: Double): Room? = all.filter { z > it.floor - 0.4 && z < it.top - 0.4 && inside(it.outline, x, y) && it.holes.none { h -> inside(h, x, y) } }.minByOrNull { it.area }

    companion object {
        /** "3", "1.02", "12a". */
        private val NUMBER = Regex("[0-9]+([.-][0-9]+)*\\p{L}?")

        fun parse(reply: JSONObject): WalkRooms {
            fun ring(a: org.json.JSONArray) = List(a.length()) { i -> a.getJSONArray(i).let { doubleArrayOf(it.getDouble(0), it.getDouble(1)) } }
            val rooms = reply.optJSONArray("rooms") ?: org.json.JSONArray()
            return WalkRooms(List(rooms.length()) { rooms.getJSONObject(it) }.map { r ->
                // a number and what the room is called: "3 Kitchen"; a mark of the program that wrote it ("spc-3") says nothing
                val name = listOf("name", "long_name").map { k -> if (r.isNull(k)) "" else r.getString(k).trim() }.let { (number, words) ->
                    listOf(number.takeIf { words.isEmpty() || NUMBER.matches(it) && it !in words }.orEmpty(), words).filter { it.isNotEmpty() }
                }
                val holes = r.optJSONArray("holes")
                Room(
                    name.joinToString(" "), r.optDouble("area"), r.getDouble("floor"), r.getDouble("top"),
                    ring(r.getJSONArray("outline")), List(holes?.length() ?: 0) { ring(holes!!.getJSONArray(it)) }, ring(org.json.JSONArray().put(r.getJSONArray("label_at"))).first(),
                    if (r.isNull("storey_name")) "" else r.getString("storey_name"),
                )
            })
        }

        private fun inside(c: List<DoubleArray>, x: Double, y: Double): Boolean {
            var odd = false
            var j = c.size - 1
            for (i in c.indices) {
                val a = c[i]
                val b = c[j]
                if ((a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0]) odd = !odd
                j = i
            }
            return odd
        }
    }
}
