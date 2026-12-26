// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import androidx.annotation.DrawableRes

/**
 * The pictures of the palette (stage C10) by the `icon` of an item of the core's `palette`. Every icon of
 * `rust-bridge/assets/palette.json` has its line here and its `ic_p_<icon>.xml`: the Rust test `palette_icons`
 * checks both, so a new item without a picture fails before it reaches the screen.
 */
object PaletteIcons {

    private val table: Map<String, Int> = mapOf(
        "pad_footing" to R.drawable.ic_p_pad_footing,
        "pile" to R.drawable.ic_p_pile,
        "strip_footing" to R.drawable.ic_p_strip_footing,
        "ground_beam" to R.drawable.ic_p_ground_beam,
        "roof_slab" to R.drawable.ic_p_roof_slab,
        "floor_finish" to R.drawable.ic_p_floor_finish,
        "ceiling" to R.drawable.ic_p_ceiling,
        "railing" to R.drawable.ic_p_railing,
        "stair" to R.drawable.ic_p_stair,
        "proxy" to R.drawable.ic_p_proxy,
        "embed_plate" to R.drawable.ic_p_embed_plate,
        "embed_plate_long" to R.drawable.ic_p_embed_plate_long,
        "anchor_bolt" to R.drawable.ic_p_anchor_bolt,
        "anchor_bolt_plate" to R.drawable.ic_p_anchor_bolt_plate,
        "vrf_outdoor" to R.drawable.ic_p_vrf_outdoor,
        "vrf_wall" to R.drawable.ic_p_vrf_wall,
        "vrf_cassette" to R.drawable.ic_p_vrf_cassette,
        "vrf_ducted" to R.drawable.ic_p_vrf_ducted,
        "refnet" to R.drawable.ic_p_refnet,
        "ms_box" to R.drawable.ic_p_ms_box,
        "hydro_module" to R.drawable.ic_p_hydro_module,
        "dhw_tank" to R.drawable.ic_p_dhw_tank,
        "expansion_tank" to R.drawable.ic_p_expansion_tank,
        "pump" to R.drawable.ic_p_pump,
        "run_refrigerant" to R.drawable.ic_p_run_refrigerant,
        "run_refrigerant_gas" to R.drawable.ic_p_run_refrigerant_gas,
        "run_condensate" to R.drawable.ic_p_run_condensate,
        "exhaust_fan" to R.drawable.ic_p_exhaust_fan,
        "supply_valve" to R.drawable.ic_p_supply_valve,
        "breezer" to R.drawable.ic_p_breezer,
        "grille" to R.drawable.ic_p_grille,
        "diffuser" to R.drawable.ic_p_diffuser,
        "run_duct_round" to R.drawable.ic_p_run_duct_round,
        "run_duct_rect" to R.drawable.ic_p_run_duct_rect,
        "run_cold_water" to R.drawable.ic_p_run_cold_water,
        "run_hot_water" to R.drawable.ic_p_run_hot_water,
        "manifold" to R.drawable.ic_p_manifold,
        "valve" to R.drawable.ic_p_valve,
        "water_meter" to R.drawable.ic_p_water_meter,
        "water_filter" to R.drawable.ic_p_water_filter,
        "run_sewer_110" to R.drawable.ic_p_run_sewer_110,
        "run_sewer_50" to R.drawable.ic_p_run_sewer_50,
        "floor_trap" to R.drawable.ic_p_floor_trap,
        "toilet" to R.drawable.ic_p_toilet,
        "washbasin" to R.drawable.ic_p_washbasin,
        "shower" to R.drawable.ic_p_shower,
        "bath" to R.drawable.ic_p_bath,
        "kitchen_sink" to R.drawable.ic_p_kitchen_sink,
        "washing_machine" to R.drawable.ic_p_washing_machine,
        "dishwasher" to R.drawable.ic_p_dishwasher,
        "distribution_board" to R.drawable.ic_p_distribution_board,
        "socket" to R.drawable.ic_p_socket,
        "switch" to R.drawable.ic_p_switch,
        "light" to R.drawable.ic_p_light,
        "cooker" to R.drawable.ic_p_cooker,
        "fridge" to R.drawable.ic_p_fridge,
        "run_cable_tray" to R.drawable.ic_p_run_cable_tray,
        "run_conduit" to R.drawable.ic_p_run_conduit,
        "bed" to R.drawable.ic_p_bed,
        "table" to R.drawable.ic_p_table,
        "chair" to R.drawable.ic_p_chair,
        "sofa" to R.drawable.ic_p_sofa,
        "desk" to R.drawable.ic_p_desk,
        "wardrobe" to R.drawable.ic_p_wardrobe,
        "kitchen_cabinet" to R.drawable.ic_p_kitchen_cabinet
    )

    /** The drawing of an item; a plain box for an icon this build does not know (a newer core). */
    @DrawableRes
    fun of(icon: String): Int = table[icon] ?: R.drawable.ic_p_proxy

    fun all(): Map<String, Int> = table
}
