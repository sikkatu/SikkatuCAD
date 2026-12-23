// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import kotlin.math.abs
import kotlin.math.pow

/** Turns a string id and its arguments into text: `getString` on a screen, any stand-in in a JVM test. */
typealias Say = (Int, Array<Any>) -> String

/** A string without arguments. */
fun Say.word(@StringRes id: Int): String = invoke(id, emptyArray())

/**
 * The unit of a drawing (`$INSUNITS`, by the name the core gives it) in the language of the app, and the lengths and the
 * areas counted in it. Plain Kotlin apart from the string ids, so a JVM test runs it with any [Say].
 */
object DrawingUnits {

    /** The short sign of the unit; null when the drawing names none (or one that nobody measures a house in). */
    @StringRes
    fun sign(units: String?): Int? = when (units) {
        "Millimeters" -> R.string.scale_unit_mm
        "Centimeters" -> R.string.scale_unit_cm
        "Decimeters" -> R.string.unit_dm
        "Meters" -> R.string.scale_unit_m
        "Kilometers" -> R.string.scale_unit_km
        "Micrometers" -> R.string.unit_um
        "Nanometers" -> R.string.unit_nm
        "Inches" -> R.string.unit_in
        "Feet" -> R.string.unit_ft
        "Yards" -> R.string.unit_yd
        "Miles" -> R.string.unit_mi
        else -> null
    }

    /** A number without the zeros at the end of its fraction; what is rounded to nothing is 0 and not -0. */
    fun number(v: Double, decimals: Int = 3): String =
        AppLanguage.formatNumber(if (abs(v) * 10.0.pow(decimals) < 0.5) 0.0 else v, decimals, minDecimals = 0)

    /**
     * A size written along a line of a drawing in [units], without their sign: whole millimetres from a hundred up, for
     * nobody builds a wall to a tenth of one, and what a drawing in metres or without a unit needs to be as exact.
     */
    fun along(v: Double, units: String?): String = number(v, if (units != "Millimeters") 3 else if (abs(v) >= 100.0) 0 else 2)

    /** `20,000 mm`; the bare number when the drawing names no unit. */
    fun length(v: Double, units: String?, say: Say): String = withSign(number(v), sign(units), say)

    /** `20,000 × 30,000 mm`. */
    fun size(width: Double, height: Double, units: String?, say: Say): String =
        withSign("${number(width)} × ${number(height)}", sign(units), say)

    /**
     * An area as a person reads it. A room of a drawing in millimetres is 27.29 m², not 27,290,000 mm²: from a tenth of a
     * square metre up, the units smaller than a metre give way to it, and inches to feet from one square foot up.
     */
    fun area(v: Double, units: String?, say: Say): String {
        val sign = sign(units) ?: return number(v)
        val mm = ScaleBar.mmPerUnit(units) ?: 0.0
        val m2 = v * mm * mm / 1e6
        return when {
            units == "Inches" && v >= 144.0 -> squared(v / 144.0, R.string.unit_ft, say)
            units!!.endsWith("meters") && mm < 1000.0 && m2 >= 0.1 -> squared(m2, R.string.scale_unit_m, say)
            else -> squared(v, sign, say)
        }
    }

    private fun withSign(text: String, sign: Int?, say: Say): String = if (sign == null) text else "$text ${say.word(sign)}"

    /** Two decimals are enough from one square unit up. */
    private fun squared(v: Double, sign: Int, say: Say): String =
        "${number(v, if (v < 1.0) 3 else 2)} ${say(R.string.unit_squared, arrayOf(say.word(sign)))}"
}
