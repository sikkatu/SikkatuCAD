// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.ceil
import kotlin.math.cos
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/**
 * A person in the model ([WalkWorld]): where the feet are, where the eyes look. [step] moves the person by what the fingers ask
 * for, or along a way ([follow]); it belongs to the thread that draws. Lengths in metres, angles in degrees; [heading] is
 * clockwise from +Y.
 */
class Walker(@Volatile var world: WalkWorld, x: Double, y: Double, z: Double, heading: Double) {
    @Volatile var x = x
        private set
    @Volatile var y = y
        private set
    @Volatile var z = z
        private set
    @Volatile var heading = heading
        private set

    /** Up is positive. */
    var pitch = 0.0
        private set

    /** The eyes follow the feet over a step softly. */
    private var carried = z
    val eye: DoubleArray get() = doubleArrayOf(x, y, carried + WalkWorld.EYE)

    /** What the finger on the pad asks for: forwards and to the right, -1 to 1. */
    @Volatile var ahead = 0f
    @Volatile var aside = 0f

    /** The keys of a keyboard turn the head: -1 to the left, 1 to the right. */
    @Volatile var turning = 0f

    /** Walls do not stop: for a model in which a door is missing. */
    @Volatile var through = false

    /** The way is barred by what is overhead, so high above the feet; null: it is not. */
    var low: Double? = null
        private set

    private var way: List<DoubleArray> = emptyList()
    private var stuck = 0.0
    private var falling = 0.0
    private var steps = world.Steps()
    private var of = world

    fun look(right: Double, up: Double) {
        heading = ((heading + right) % 360.0 + 360.0) % 360.0
        pitch = (pitch + up).coerceIn(-MOST_PITCH, MOST_PITCH)
    }

    fun follow(corners: List<DoubleArray>) {
        way = corners
        stuck = 0.0
    }

    /** Stands at another place at once. */
    fun put(p: DoubleArray, towards: Double? = null) {
        x = p[0]
        y = p[1]
        z = p[2]
        carried = z
        falling = 0.0
        way = emptyList()
        towards?.let { heading = it }
    }

    /** So much time has gone by; true: something moves, another picture is needed. */
    fun step(seconds: Double): Boolean {
        if (of !== world) {
            of = world
            steps = of.Steps()
        }
        // where pictures come slowly one walks as fast all the same, in several strides for each of them
        val whole = seconds.coerceIn(0.0, PAUSE)
        val n = max(1, ceil(whole / LONGEST - 1e-6).toInt())
        var moves = false
        repeat(n) { moves = stride(whole / n) || moves }
        return moves
    }

    private fun stride(dt: Double): Boolean {
        val (fx, fy) = ahead to aside
        val pushed = hypot(fx, fy)
        var moving = turning != 0f
        if (moving) look(turning * TURNS * dt, 0.0)
        if (pushed > DEAD) {
            way = emptyList()
            val h = Math.toRadians(heading)
            val k = min(1f, pushed) / pushed * SPEED * dt
            walk((sin(h) * fx + cos(h) * fy) * k, (cos(h) * fx - sin(h) * fy) * k)
            moving = true
        } else if (way.isNotEmpty()) {
            along(dt)
            moving = true
        }
        return sink(dt) || moving
    }

    private fun along(dt: Double) {
        val to = way.first()
        val dx = to[0] - x
        val dy = to[1] - y
        val left = hypot(dx, dy)
        val go = min(left, SPEED * dt)
        if (left > 1e-6) {
            // the head turns the way the feet go, unless the rest is a step
            if (left > 0.4 || way.size > 1) {
                val want = Math.toDegrees(atan2(dx, dy))
                val turn = ((want - heading) % 360.0 + 540.0) % 360.0 - 180.0
                if (abs(turn) > 60.0 || way.size > 1) look(turn * (1 - exp(-TURN * dt)), 0.0)
            }
            walk(dx / left * go, dy / left * go)
        }
        val now = hypot(to[0] - x, to[1] - y)
        stuck = if (now > left - 0.3 * go) stuck + dt else 0.0
        if (now < 0.05) way = way.drop(1) else if (stuck > 0.6) way = emptyList()
    }

    private fun walk(dx: Double, dy: Double) {
        val n = max(1, ceil(hypot(dx, dy) / WalkWorld.STRIDE).toInt())
        val (x0, y0) = x to y
        low = null
        for (i in 0 until n) {
            val px = x + dx / n
            val py = y + dy / n
            if (through) {
                x = px
                y = py
            } else {
                val p = steps.free(px, py, z)
                if (p == null) {
                    low = steps.low(px, py, z)
                    return
                }
                val up = of.floorUnder(p[0], p[1], z)
                // a step up into a lintel or a slab
                if (up != null && up > z + 0.02 && steps.free(p[0], p[1], up) == null) {
                    low = steps.low(p[0], p[1], up)
                    return
                }
                x = p[0]
                y = p[1]
            }
            of.floorUnder(x, y, z)?.let { if (it > z) z = it }
        }
        // pushed back by something that only the head runs against
        if (!through && hypot(x - x0, y - y0) < 0.3 * hypot(dx, dy)) low = steps.low(x0 + dx, y0 + dy, z)
    }

    /** Down to the floor: over a step at once, from an edge as one falls, but no faster than one can bear to look at. */
    private fun sink(dt: Double): Boolean {
        val floor = of.floorUnder(x, y, z)
        if (floor != null && floor < z) {
            if (z - floor <= WalkWorld.STEP) {
                z = floor
                falling = 0.0
            } else {
                falling = min(falling + 9.8 * dt, MOST_FALL)
                z = max(floor, z - falling * dt)
                carried = z
            }
        } else {
            falling = 0.0
        }
        val off = z - carried
        if (abs(off) < 1e-3) {
            carried = z
            return floor != null && floor < z
        }
        carried += off * (1 - exp(-SOFT * dt))
        return true
    }

    companion object {
        /** Metres a second: a quick walk. */
        const val SPEED = 2.2
        private const val MOST_PITCH = 80.0
        private const val DEAD = 0.05f
        private const val LONGEST = 0.1

        /** After a longer time than this nobody has walked: the app was away. */
        private const val PAUSE = 0.5
        private const val TURN = 4.0

        /** Degrees a second with a key. */
        private const val TURNS = 90.0
        private const val SOFT = 9.0
        private const val MOST_FALL = 4.0
    }
}
