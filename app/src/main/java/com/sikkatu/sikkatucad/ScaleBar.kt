// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.util.Locale
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.ln
import kotlin.math.log10
import kotlin.math.pow

/**
 * The numbers behind the scale corner: how long one and two cells of the grid are, said in millimetres, centimetres,
 * metres or kilometres. No Android class is used here.
 *
 * A cell is a "nice" length (1, 2 or 5 times a power of ten) that is about [DEFAULT_TARGET_PX] pixels wide on the
 * screen, so the grid follows the zoom in steps and a cell is always a number a person can read at a glance.
 */
object ScaleBar {

    /** The unit a length is said in. [UNITS] is a drawing without units: the number of its own units. */
    enum class Unit { MM, CM, M, KM, UNITS }

    /** A length as it is shown: [value] in [unit]. */
    class Label(val value: Double, val unit: Unit) {
        override fun equals(other: Any?): Boolean = other is Label && other.unit == unit && other.value == value
        override fun hashCode(): Int = value.hashCode() * 31 + unit.hashCode()
        override fun toString(): String = "${format(value)} $unit"
    }

    /**
     * One cell: [step] drawing units, [stepPx] pixels on the screen, [one] and [two] are the labels of one and of two
     * cells.
     */
    class Cell(val step: Double, val stepPx: Double, val one: Label, val two: Label)

    /** The width of a cell on the screen that the grid aims at, in pixels (the tablet's density makes it about a centimetre). */
    const val DEFAULT_TARGET_PX = 64.0

    /** The largest a cell can come out at for a target, as a multiple of the target: the nice steps are 2, 2.5 and 2 apart. */
    const val MAX_RATIO = 1.6

    /** How many millimetres one drawing unit is, from the units name the core reports (`$INSUNITS`); null when unknown. */
    fun mmPerUnit(units: String?): Double? {
        val key = units?.trim()?.lowercase(Locale.ROOT) ?: return null
        return when (key) {
            "millimeters", "millimetres", "mm" -> 1.0
            "centimeters", "centimetres", "cm" -> 10.0
            "decimeters", "decimetres" -> 100.0
            "meters", "metres", "m" -> 1000.0
            "decameters", "decametres" -> 10_000.0
            "hectometers", "hectometres" -> 100_000.0
            "kilometers", "kilometres", "km" -> 1_000_000.0
            "inches", "in" -> 25.4
            "feet", "ft" -> 304.8
            "yards" -> 914.4
            "miles" -> 1_609_344.0
            "mils" -> 0.0254
            "microinches" -> 0.0000254
            "micrometers", "micrometres" -> 0.001
            "nanometers", "nanometres" -> 0.000001
            "angstroms" -> 0.0000001
            else -> null // "Unspecified", "Unit code …", astronomical units and the like
        }
    }

    /** The 1, 2 or 5 times a power of ten nearest to [raw] on a logarithmic scale; null for a number that is not positive. */
    fun nice(raw: Double): Double? {
        if (!(raw > 0.0) || raw.isInfinite()) return null
        val exp = floor(log10(raw))
        val base = 10.0.pow(exp)
        var best = base
        var bestGap = Double.MAX_VALUE
        for (m in doubleArrayOf(1.0, 2.0, 5.0, 10.0)) {
            val gap = abs(ln(raw / (base * m)))
            if (gap < bestGap) {
                bestGap = gap
                best = base * m
            }
        }
        // powers of ten are exact in decimal but not in binary: 10^-3 * 5 must read 0.005, not 0.005000000000000001
        return round12(best)
    }

    private fun round12(v: Double): Double = String.format(Locale.ROOT, "%.12g", v).toDouble()

    /**
     * The cell for a view that shows [pxPerUnit] pixels per drawing unit; [mmPerUnit] is what a unit is worth (null =
     * unknown, the labels then count drawing units). Null when the scale is not a usable number.
     */
    fun cell(pxPerUnit: Double, mmPerUnit: Double?, targetPx: Double = DEFAULT_TARGET_PX): Cell? {
        if (!(pxPerUnit > 0.0) || pxPerUnit.isInfinite() || !(targetPx > 0.0)) return null
        val mm = mmPerUnit?.takeIf { it > 0.0 && it.isFinite() }
        val rawUnits = targetPx / pxPerUnit
        val step: Double
        if (mm != null) {
            val stepMm = nice(rawUnits * mm) ?: return null
            step = stepMm / mm
        } else {
            step = nice(rawUnits) ?: return null
        }
        return Cell(step, step * pxPerUnit, labelOf(step, mm), labelOf(step * 2.0, mm))
    }

    /** [lengthUnits] drawing units, said in the unit that reads best: mm below 1 cm, cm below 1 m, m below 1 km, km above. */
    fun labelOf(lengthUnits: Double, mmPerUnit: Double?): Label {
        if (mmPerUnit == null || !(mmPerUnit > 0.0)) return Label(round12(lengthUnits), Unit.UNITS)
        val mm = lengthUnits * mmPerUnit
        return when {
            mm < 10.0 - 1e-9 -> Label(round12(mm), Unit.MM)
            mm < 1_000.0 - 1e-9 -> Label(round12(mm / 10.0), Unit.CM)
            mm < 1_000_000.0 - 1e-9 -> Label(round12(mm / 1_000.0), Unit.M)
            else -> Label(round12(mm / 1_000_000.0), Unit.KM)
        }
    }

    /** A number without a trailing zero or a locale: 2, 0.5, 12.5. */
    fun format(value: Double): String {
        if (value == floor(value) && abs(value) < 1e15) return String.format(Locale.ROOT, "%d", value.toLong())
        val s = String.format(Locale.ROOT, "%.4f", value).trimEnd('0').trimEnd('.')
        return if (s.isEmpty() || s == "-") "0" else s
    }
}
