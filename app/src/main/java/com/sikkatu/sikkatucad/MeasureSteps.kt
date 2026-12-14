// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * The points of a measurement in the 3D view, and what is asked of the core and drawn for them (the same three tools as
 * the 2D sheet: distance, angle, area). A point that is put down is a point of the model (centre-relative, x y z). The
 * state is the one of the 2D sheet: a distance or an angle that is complete stays on the screen until the next point
 * starts a new one; an area grows point by point, closes itself when [autoClose] is on, or is finished with a button.
 * Pure Kotlin, unit-tested on the JVM; the numbers come from the core (`measure_points`), never from here.
 */
class MeasureSteps {

    /** What to ask the core: `kind` is the `measure_points` kind, [points] the points to measure. */
    class Plan(val kind: String, val points: List<DoubleArray>)

    var mode = MeasureMode.NONE
        private set

    /** The area closes itself from the third point on (the last point is joined to the first). */
    var autoClose = true

    private var finished = false
    private val down = ArrayList<DoubleArray>()

    val points: List<DoubleArray> get() = down

    /** Starts [m] with no points; [MeasureMode.NONE] puts the tool down. */
    fun start(m: MeasureMode) {
        mode = m
        down.clear()
        finished = false
    }

    /** A point was put down. A measurement that was complete is replaced by a new one that starts with this point. */
    fun add(p: DoubleArray) {
        when (mode) {
            MeasureMode.DISTANCE -> {
                if (down.size >= 2) down.clear()
                down.add(p)
            }

            MeasureMode.ANGLE -> {
                if (down.size >= 3) down.clear()
                down.add(p)
            }

            MeasureMode.AREA -> {
                if (finished) {
                    down.clear()
                    finished = false
                }
                down.add(p)
            }

            MeasureMode.NONE -> Unit
        }
    }

    /** Takes the last point back; false when there was none. */
    fun undo(): Boolean {
        finished = false
        if (down.isEmpty()) return false
        down.removeAt(down.lastIndex)
        return true
    }

    fun clear() {
        down.clear()
        finished = false
    }

    /** The area is closed whatever [autoClose] says; false when it has fewer than three points. */
    fun finishArea(): Boolean {
        if (mode != MeasureMode.AREA || down.size < 3) return false
        finished = true
        return true
    }

    private fun areaClosed(): Boolean = down.size >= 3 && (finished || autoClose)

    /** The measurement of the points that are down, or null while it is not complete. */
    fun result(): Plan? = when (mode) {
        MeasureMode.DISTANCE -> if (down.size == 2) Plan("distance", down.toList()) else null
        MeasureMode.ANGLE -> if (down.size == 3) Plan("angle", down.toList()) else null
        MeasureMode.AREA -> if (areaClosed()) Plan("area", down.toList()) else null
        MeasureMode.NONE -> null
    }

    /**
     * What the small window at the finger shows while [aim] is under it: the measurement as it would be if the aim were put
     * down now (the first leg of an angle or an area is a distance). Null when there is nothing to measure yet: the window
     * then shows where the point is.
     */
    fun live(aim: DoubleArray): Plan? {
        val n = down.size
        return when (mode) {
            MeasureMode.DISTANCE -> if (n == 1) Plan("distance", listOf(down[0], aim)) else null
            MeasureMode.ANGLE -> when (n) {
                1 -> Plan("distance", listOf(down[0], aim))
                2 -> Plan("angle", listOf(down[0], down[1], aim))
                else -> null
            }

            MeasureMode.AREA -> when {
                finished -> null
                n == 1 -> Plan("distance", listOf(down[0], aim))
                n >= 2 -> Plan("area", down + listOf(aim))
                else -> null
            }

            MeasureMode.NONE -> null
        }
    }

    /**
     * The overlay of the view: the points that are down and the lines between them (an area is outlined and tinted once it is
     * closed), the dashed line from the last point to the [aim] and the aim itself, and [tag], the window with the numbers.
     */
    fun overlay(aim: DoubleArray?, tag: OverlayItem.Tag?): List<OverlayItem> {
        val items = ArrayList<OverlayItem>()
        val n = down.size
        if (mode == MeasureMode.AREA) {
            if (n >= 2) items.add(OverlayItem.Poly(down.toList(), OverlayStyle.MEASURE, closed = areaClosed(), fill = areaClosed()))
        } else if (n >= 2) {
            items.add(OverlayItem.Poly(down.toList(), OverlayStyle.MEASURE))
        }
        down.forEach { items.add(OverlayItem.Dot(it, OverlayStyle.MEASURE)) }
        if (aim != null) {
            val open = when (mode) {
                MeasureMode.DISTANCE -> n == 1
                MeasureMode.ANGLE -> n in 1..2
                MeasureMode.AREA -> n >= 1 && !finished
                MeasureMode.NONE -> false
            }
            if (open) {
                items.add(OverlayItem.Poly(listOf(down.last(), aim), OverlayStyle.AIM))
                if (mode == MeasureMode.AREA && autoClose && n >= 2) items.add(OverlayItem.Poly(listOf(aim, down.first()), OverlayStyle.AIM))
            }
            items.add(OverlayItem.Dot(aim, OverlayStyle.AIM))
        }
        if (tag != null) items.add(tag)
        return items
    }
}
