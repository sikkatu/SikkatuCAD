// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context

/**
 * C15.2: the kinds of door the form offers, in the order and with the names of the core's table (`ifc_door.rs`,
 * `palette.door_kinds`); the words are the app's. The test `DoorKindsTest` keeps the two lists alike.
 */
object DoorKinds {
    val KINDS: List<Pair<String, Int>> = listOf(
        "single_swing_left" to R.string.door_single_swing_left,
        "single_swing_right" to R.string.door_single_swing_right,
        "double_door_single_swing" to R.string.door_double_door_single_swing,
        "double_swing_left" to R.string.door_double_swing_left,
        "double_swing_right" to R.string.door_double_swing_right,
        "sliding_to_left" to R.string.door_sliding_to_left,
        "sliding_to_right" to R.string.door_sliding_to_right,
        "double_door_sliding" to R.string.door_double_door_sliding,
        "folding_to_left" to R.string.door_folding_to_left,
        "folding_to_right" to R.string.door_folding_to_right,
        "double_door_folding" to R.string.door_double_door_folding,
        "rollingup" to R.string.door_rollingup,
        "revolving" to R.string.door_revolving,
        "userdefined" to R.string.door_userdefined,
    )

    /** (kind, its name in the app's language). */
    fun labels(ctx: Context): List<Pair<String, String>> = KINDS.map { it.first to ctx.getString(it.second) }
}
