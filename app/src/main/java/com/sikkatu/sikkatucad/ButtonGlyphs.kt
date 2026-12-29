// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes

/** What a button shows besides its text: a small drawing and a tooltip (hover, or a long press on a touch screen). */
data class Glyph(@DrawableRes val icon: Int, @StringRes val tip: Int)

/**
 * The drawing and the tooltip of every button of the side panels, by the string resource of the button's label.
 * A button whose label is not listed still gets its label as the tooltip; `ResourceStringsTest` checks that every
 * resource named here exists (the tips in all languages).
 */
object ButtonGlyphs {

    private fun g(@DrawableRes icon: Int, @StringRes tip: Int) = Glyph(icon, tip)

    private val table: Map<Int, Glyph> = mapOf(
        // files
        R.string.ed_new_title to g(R.drawable.ic_new_file, R.string.tip_new_drawing),
        R.string.ed_save_dxf to g(R.drawable.ic_download, R.string.tip_save_dxf),
        R.string.ed_save_dwg to g(R.drawable.ic_download, R.string.tip_save_dwg),
        R.string.ui_translation_panel to g(R.drawable.ic_globe, R.string.tip_translate),
        R.string.s0092 to g(R.drawable.ic_folder, R.string.tip_open_folder),
        R.string.s0094 to g(R.drawable.ic_star_off, R.string.tip_fav_remove),
        R.string.s0095 to g(R.drawable.ic_star, R.string.tip_fav_add),
        R.string.s0103 to g(R.drawable.ic_history, R.string.tip_history_all),
        R.string.s0107 to g(R.drawable.ic_trash, R.string.tip_history_clear),
        R.string.s0148 to g(R.drawable.ic_search, R.string.tip_search),
        R.string.files_stop to g(R.drawable.ic_close, R.string.tip_search_stop),
        R.string.s0142 to g(R.drawable.ic_back, R.string.tip_up),
        R.string.s0362 to g(R.drawable.ic_back, R.string.tip_back_files),
        R.string.s0381 to g(R.drawable.ic_back, R.string.tip_back_import),
        R.string.s0374 to g(R.drawable.ic_folder, R.string.tip_open_file),
        R.string.s0375 to g(R.drawable.ic_pin_off, R.string.tip_unpin),
        R.string.s0376 to g(R.drawable.ic_pin, R.string.tip_pin),
        R.string.s0378 to g(R.drawable.ic_close, R.string.tip_remove_history),
        R.string.s0379 to g(R.drawable.ic_trash, R.string.tip_delete_copy),
        R.string.files_delete to g(R.drawable.ic_trash, R.string.tip_files_delete),
        R.string.export_mine to g(R.drawable.ic_download, R.string.tip_export_mine),
        R.string.s0383 to g(R.drawable.ic_star_off, R.string.tip_fav_remove),
        R.string.s0084 to g(R.drawable.ic_star, R.string.tip_fav_add),
        R.string.s0384 to g(R.drawable.ic_upload, R.string.tip_pick_again),
        // view
        R.string.agent_view_screen to g(R.drawable.ic_eye, R.string.tip_agent_screen),
        R.string.agent_view_iso to g(R.drawable.ic_fit_all, R.string.tip_agent_iso),
        R.string.ui_fit_drawing to g(R.drawable.ic_fit, R.string.tip_fit_drawing),
        R.string.ui_fit_all to g(R.drawable.ic_fit_all, R.string.tip_fit_all),
        R.string.ui_lineweights to g(R.drawable.ic_lineweight, R.string.tip_lineweights),
        R.string.ifc_extract_texts to g(R.drawable.ic_text, R.string.tip_ifc_extract),
        R.string.s0172 to g(R.drawable.ic_eye, R.string.tip_show_all),
        R.string.s0173 to g(R.drawable.ic_eye_off, R.string.tip_hide_all),
        // settings
        R.string.ui_save_png to g(R.drawable.ic_image, R.string.tip_png),
        R.string.api_menu_row to g(R.drawable.ic_plug, R.string.tip_api),
        R.string.inbox_title to g(R.drawable.ic_folder, R.string.tip_inbox),
        R.string.ui_view_readme to g(R.drawable.ic_doc, R.string.tip_readme),
        R.string.ui_link_github to g(R.drawable.ic_code, R.string.tip_github),
        R.string.ui_link_tg_channel to g(R.drawable.ic_send, R.string.tip_tg_channel),
        R.string.ui_link_tg_chat to g(R.drawable.ic_chat, R.string.tip_tg_chat),
        // translation
        R.string.ui_extract to g(R.drawable.ic_text, R.string.tip_extract),
        R.string.ui_load_json to g(R.drawable.ic_upload, R.string.tip_load_json),
        R.string.ui_export_json to g(R.drawable.ic_download, R.string.tip_export_json),
        R.string.ui_add_lang to g(R.drawable.ic_plus, R.string.tip_add_lang),
        // measuring
        R.string.s0184 to g(R.drawable.ic_ruler, R.string.ui_hint_distance),
        R.string.s0186 to g(R.drawable.ic_angle, R.string.ui_hint_angle),
        R.string.s0188 to g(R.drawable.ic_area, R.string.ui_hint_area),
        R.string.s0190 to g(R.drawable.ic_cursor, R.string.ui_hint_exit),
        R.string.s0192 to g(R.drawable.ic_area, R.string.tip_autoclose_on),
        R.string.s0193 to g(R.drawable.ic_area_open, R.string.tip_autoclose_off),
        R.string.s0194 to g(R.drawable.ic_check, R.string.tip_area_done),
        R.string.s0195 to g(R.drawable.ic_undo, R.string.ui_hint_undo),
        R.string.s0196 to g(R.drawable.ic_eraser, R.string.ui_hint_reset),
        // the 3D measuring bar: what one finger does
        R.string.m3_rotate to g(R.drawable.ic_rotate, R.string.tip_m3_rotate),
        R.string.m3_aim to g(R.drawable.ic_t_point, R.string.tip_m3_aim),
        // the switch of a move or a copy in the 3D view: where the finger carries the ghost
        R.string.live_axis_floor to g(R.drawable.ic_move, R.string.tip_live_axis_floor),
        R.string.live_axis_z to g(R.drawable.ic_axis_z, R.string.tip_live_axis_z),
        R.string.s0198 to g(R.drawable.ic_pencil, R.string.tip_tools),
        // changing an object
        R.string.ed_apply to g(R.drawable.ic_check, R.string.tip_apply),
        R.string.ed_move to g(R.drawable.ic_move, R.string.tip_move),
        R.string.ed_rotate to g(R.drawable.ic_rotate, R.string.tip_rotate),
        R.string.ed_scale to g(R.drawable.ic_scale, R.string.tip_scale),
        R.string.ed_copy to g(R.drawable.ic_copy, R.string.tip_copy),
        R.string.ed_mirror to g(R.drawable.ic_mirror, R.string.tip_mirror),
        R.string.ed_explode to g(R.drawable.ic_explode, R.string.tip_explode),
        R.string.ed_set_text to g(R.drawable.ic_text, R.string.tip_set_text),
        R.string.ed_set_layer to g(R.drawable.ic_layers, R.string.tip_set_layer),
        R.string.ed_set_color to g(R.drawable.ic_palette, R.string.tip_set_color),
        R.string.ed_set_linetype to g(R.drawable.ic_linetype, R.string.tip_set_linetype),
        R.string.ed_set_lineweight to g(R.drawable.ic_lineweight, R.string.tip_set_lineweight),
        R.string.ed_undo to g(R.drawable.ic_undo, R.string.tip_undo),
        R.string.ed_redo to g(R.drawable.ic_redo, R.string.tip_redo),
        R.string.ed_make_block to g(R.drawable.ic_t_block, R.string.tip_make_block),
        R.string.ed_delete to g(R.drawable.ic_trash, R.string.tip_delete),
        R.string.ed_show_in_model to g(R.drawable.ic_cube, R.string.tip_show_in_model),
        R.string.ext_open_new to g(R.drawable.ic_swap, R.string.tip_ext_open_new),
        R.string.ext_keep_mine to g(R.drawable.ic_check, R.string.tip_ext_keep_mine),
        R.string.ed_close to g(R.drawable.ic_close, R.string.tip_close_panel),
// the tools of the sheet
        R.string.tool_close to g(R.drawable.ic_close, R.string.tip_close_panel),
        R.string.tool_group to g(R.drawable.ic_tool_frame, R.string.tip_tool_group),
        R.string.tool_like to g(R.drawable.ic_tool_like, R.string.tip_tool_like),
        R.string.tool_all to g(R.drawable.ic_fit_all, R.string.tip_tool_all),
        R.string.tool_none to g(R.drawable.ic_eraser, R.string.tip_tool_none),
        R.string.tool_trim to g(R.drawable.ic_tool_trim, R.string.tip_tool_trim),
        R.string.tool_extend to g(R.drawable.ic_tool_extend, R.string.tip_tool_extend),
        R.string.tool_fillet to g(R.drawable.ic_tool_fillet, R.string.tip_tool_fillet),
        R.string.tool_chamfer to g(R.drawable.ic_tool_chamfer, R.string.tip_tool_chamfer),
        R.string.tool_corner_all to g(R.drawable.ic_t_rect, R.string.tip_tool_corner_all),
        R.string.tool_parallel to g(R.drawable.ic_tool_parallel, R.string.tip_tool_parallel),
        R.string.tool_other_line to g(R.drawable.ic_swap, R.string.tip_tool_other_line),
        R.string.tool_stretch to g(R.drawable.ic_tool_stretch, R.string.tip_tool_stretch),
        R.string.tool_other_frame to g(R.drawable.ic_tool_frame, R.string.tip_tool_other_frame),
        R.string.tool_mirror_keep to g(R.drawable.ic_copy, R.string.tip_tool_mirror_keep),
        R.string.tool_dimension to g(R.drawable.ic_t_dim, R.string.tip_tool_dimension),
        R.string.tool_dim_aligned to g(R.drawable.ic_t_dim, R.string.tip_tool_dim_kind),
        R.string.tool_dim_horizontal to g(R.drawable.ic_t_dim, R.string.tip_tool_dim_kind),
        R.string.tool_dim_vertical to g(R.drawable.ic_axis_z, R.string.tip_tool_dim_kind),
        R.string.tool_dim_radius to g(R.drawable.ic_t_circle, R.string.tip_tool_dim_kind),
        R.string.tool_dim_diameter to g(R.drawable.ic_t_circle2, R.string.tip_tool_dim_kind),
        R.string.tool_dim_arc to g(R.drawable.ic_t_arc, R.string.tip_tool_dim_kind),
        R.string.tool_join to g(R.drawable.ic_tool_join, R.string.tip_tool_join),
        R.string.tool_loupe to g(R.drawable.ic_tool_loupe, R.string.tip_tool_loupe),
        R.string.tool_text to g(R.drawable.ic_search, R.string.tip_tool_text),
        R.string.tool_text_go to g(R.drawable.ic_search, R.string.tip_tool_text_go),
        R.string.tool_text_here to g(R.drawable.ic_tool_replace, R.string.tip_tool_text_here),
        R.string.tool_text_all to g(R.drawable.ic_tool_replace, R.string.tip_tool_text_all),
        R.string.tool_blocks to g(R.drawable.ic_tool_count, R.string.tip_tool_blocks),
        R.string.tool_walls to g(R.drawable.ic_i_wall, R.string.tip_tool_walls),
        R.string.tool_walls_layers to g(R.drawable.ic_layers, R.string.tip_tool_walls_layers),
        R.string.tool_walls_none to g(R.drawable.ic_eraser, R.string.tip_tool_walls_none),
        R.string.tool_walls_all to g(R.drawable.ic_fit_all, R.string.tip_tool_walls_all),
                R.string.ed_layer_add to g(R.drawable.ic_plus, R.string.tip_layer_add),
        R.string.ed_layer_props to g(R.drawable.ic_layers, R.string.tip_layer_props),
        R.string.ed_layer_color to g(R.drawable.ic_palette, R.string.tip_layer_color),
        R.string.ed_layer_ltype to g(R.drawable.ic_linetype, R.string.tip_layer_ltype),
        R.string.ed_move_numbers to g(R.drawable.ic_sliders, R.string.tip_move_numbers),
        R.string.s0134 to g(R.drawable.ic_close, R.string.tip_cancel_action),
        R.string.ifc_open_file to g(R.drawable.ic_folder, R.string.tip_ifc_open_file),
        R.string.ed_layer_delete to g(R.drawable.ic_trash, R.string.tip_layer_delete),
        // the 3D model (IFC)
        R.string.ifc_add_storey to g(R.drawable.ic_i_storey, R.string.tip_ifc_storey),
        R.string.ifc_add_wall to g(R.drawable.ic_i_wall, R.string.tip_ifc_wall),
        R.string.ifc_add_slab to g(R.drawable.ic_i_slab, R.string.tip_ifc_slab),
        R.string.ifc_add_column to g(R.drawable.ic_i_column, R.string.tip_ifc_column),
        R.string.ifc_add_beam to g(R.drawable.ic_i_beam, R.string.tip_ifc_beam),
        R.string.ifc_add_opening to g(R.drawable.ic_i_opening, R.string.tip_ifc_opening),
        R.string.ifc_add_door to g(R.drawable.ic_i_door, R.string.tip_ifc_door),
        R.string.ifc_add_window to g(R.drawable.ic_i_window, R.string.tip_ifc_window),
        R.string.ifc_slide to g(R.drawable.ic_i_slide, R.string.tip_ifc_slide),
        R.string.ifc_resize_opening to g(R.drawable.ic_i_resize, R.string.tip_ifc_resize),
        R.string.ifc_move_normal to g(R.drawable.ic_i_across, R.string.tip_ifc_across),
        R.string.ifc_clone to g(R.drawable.ic_copy, R.string.tip_ifc_clone),
        R.string.ifc_set_name to g(R.drawable.ic_pencil, R.string.tip_ifc_name),
        R.string.ifc_set_prop to g(R.drawable.ic_sliders, R.string.tip_ifc_prop),
        R.string.ifc_retype to g(R.drawable.ic_swap, R.string.tip_ifc_retype),
        R.string.ifc_assign_storey to g(R.drawable.ic_i_storey, R.string.tip_ifc_storey_of),
        R.string.ifc_save to g(R.drawable.ic_download, R.string.tip_ifc_save),
        // stage C10: the palette, routes, systems and networks
        R.string.ifc_palette to g(R.drawable.ic_i_palette, R.string.tip_ifc_palette),
        R.string.walk_title to g(R.drawable.ic_walk, R.string.tip_walk),
        R.string.find_title to g(R.drawable.ic_search, R.string.tip_find),
        R.string.ifc_all_classes to g(R.drawable.ic_i_classes, R.string.tip_ifc_all_classes),
        R.string.ifc_systems to g(R.drawable.ic_i_systems, R.string.tip_ifc_systems),
        R.string.ifc_network to g(R.drawable.ic_i_network, R.string.tip_ifc_network),
        R.string.ifc_mep_check to g(R.drawable.ic_i_mep_check, R.string.tip_ifc_mep_check),
        R.string.ifc_model_check to g(R.drawable.ic_check, R.string.tip_ifc_model_check),
        R.string.st_title to g(R.drawable.ic_doc, R.string.tip_st_title),
        R.string.cc_sizes to g(R.drawable.ic_tool_stretch, R.string.tip_cc_sizes),
        R.string.cc_concrete to g(R.drawable.ic_i_takeoff, R.string.tip_cc_concrete),
        R.string.lay_title to g(R.drawable.ic_i_rebar, R.string.tip_lay_title),
        R.string.site_title to g(R.drawable.ic_layers, R.string.tip_site_title),
        R.string.site_back to g(R.drawable.ic_back, R.string.tip_site_back),
        R.string.site_next to g(R.drawable.ic_forward, R.string.tip_site_next),
        R.string.site_take to g(R.drawable.ic_doc, R.string.tip_site_take),
        R.string.pour_title to g(R.drawable.ic_i_pour, R.string.tip_pour_title),
        R.string.joint_add to g(R.drawable.ic_i_joint, R.string.tip_joint_add),
        R.string.lay_hold to g(R.drawable.ic_check, R.string.tip_lay_hold),
        R.string.lay_release to g(R.drawable.ic_swap, R.string.tip_lay_release),
        R.string.barc_tool to g(R.drawable.ic_i_rebar, R.string.tip_barc_tool),
        R.string.clash_title to g(R.drawable.ic_i_across, R.string.tip_clash),
        R.string.ids_title to g(R.drawable.ic_doc, R.string.tip_ids),
        R.string.loads_title to g(R.drawable.ic_i_loads, R.string.tip_loads),
        R.string.results_title to g(R.drawable.ic_i_results, R.string.tip_results),
        R.string.ifc_penetrations to g(R.drawable.ic_i_opening, R.string.tip_ifc_penetrations),
        R.string.ifc_penetration_table to g(R.drawable.ic_doc, R.string.tip_ifc_penetration_table),
        R.string.lc_make to g(R.drawable.ic_t_circle, R.string.tip_lc_make),
        R.string.lc_make_arc to g(R.drawable.ic_t_arc, R.string.tip_lc_make_arc),
        R.string.lc_make_block to g(R.drawable.ic_t_circle, R.string.tip_lc_make_block),
        R.string.lc_make_all to g(R.drawable.ic_t_circle, R.string.tip_lc_make_all),
        R.string.lc_one to g(R.drawable.ic_t_line, R.string.tip_lc_one),
        R.string.cmp_title to g(R.drawable.ic_i_compare, R.string.tip_cmp),
        R.string.ifc_takeoff to g(R.drawable.ic_i_takeoff, R.string.tip_ifc_takeoff),
        R.string.ifc_wall_sheets to g(R.drawable.ic_doc, R.string.tip_ifc_wall_sheets),
        R.string.sh_title to g(R.drawable.ic_paper, R.string.tip_sh_title),
        R.string.sh_make to g(R.drawable.ic_paper, R.string.tip_sh_make),
        R.string.sh_update to g(R.drawable.ic_redo, R.string.tip_sh_update),
        R.string.sh_pdf to g(R.drawable.ic_print, R.string.tip_sh_pdf),
        R.string.sh_zip to g(R.drawable.ic_save, R.string.tip_sh_zip),
        R.string.sh_kzh to g(R.drawable.ic_i_rebar, R.string.tip_sh_kzh),
        R.string.sh_ready to g(R.drawable.ic_plus, R.string.tip_sh_ready),
        R.string.sh_beside_take to g(R.drawable.ic_plus, R.string.tip_sh_beside_take),
        R.string.sh_on_sheets to g(R.drawable.ic_paper, R.string.tip_sh_on_sheets),
        R.string.sh_in_3d to g(R.drawable.ic_eye, R.string.tip_sh_in_3d),
        R.string.sh_next to g(R.drawable.ic_forward, R.string.tip_sh_next),
        R.string.sh_back to g(R.drawable.ic_back, R.string.tip_sh_back),
        R.string.sh_ready_off to g(R.drawable.ic_undo, R.string.tip_sh_ready_off),
        R.string.sh_stamp to g(R.drawable.ic_pencil, R.string.tip_sh_stamp),
        R.string.sh_content to g(R.drawable.ic_sliders, R.string.tip_sh_content),
        R.string.sh_own to g(R.drawable.ic_upload, R.string.tip_sh_own),
        R.string.sh_own_off to g(R.drawable.ic_undo, R.string.tip_sh_own_off),
        R.string.sh_open to g(R.drawable.ic_folder, R.string.tip_sh_open),
        R.string.sun_title to g(R.drawable.ic_sun, R.string.tip_sun),
        R.string.way_find to g(R.drawable.ic_i_network, R.string.tip_way_find),
        R.string.ifc_duplicate_storey to g(R.drawable.ic_doc, R.string.tip_ifc_duplicate_storey),
        R.string.ifc_notes to g(R.drawable.ic_note, R.string.tip_ifc_notes),
        R.string.ifc_add_note to g(R.drawable.ic_note, R.string.tip_ifc_add_note),
        R.string.ifc_room_slab to g(R.drawable.ic_doc, R.string.tip_ifc_room_slab),
        R.string.ifc_room_covering to g(R.drawable.ic_doc, R.string.tip_ifc_room_covering),
        R.string.ifc_stair_measure to g(R.drawable.ic_doc, R.string.tip_ifc_stair_measure),
        R.string.ifc_stair_fit to g(R.drawable.ic_doc, R.string.tip_ifc_stair_fit),
        // C14
        R.string.ifc_spaces to g(R.drawable.ic_i_rooms, R.string.tip_ifc_spaces),
        R.string.ifc_boundary to g(R.drawable.ic_i_boundary, R.string.tip_ifc_boundary),
        R.string.ifc_quick_report to g(R.drawable.ic_i_info, R.string.tip_ifc_quick_report),
        R.string.ifc_split_wall to g(R.drawable.ic_i_split, R.string.tip_ifc_split_wall),
        R.string.ifc_wall_layers to g(R.drawable.ic_layers, R.string.tip_ifc_wall_layers),
        R.string.ifc_take_over_walls to g(R.drawable.ic_i_wall, R.string.tip_ifc_take_over_walls),
        R.string.ifc_std_prop to g(R.drawable.ic_doc, R.string.tip_ifc_std_prop),
        R.string.ifc_palette_import to g(R.drawable.ic_upload, R.string.tip_ifc_palette_import),
        R.string.ifc_new_model to g(R.drawable.ic_i_new_model, R.string.tip_ifc_new_model),
        R.string.ifc_route_done to g(R.drawable.ic_check, R.string.tip_ifc_route_done),
        R.string.ifc_route_undo to g(R.drawable.ic_undo, R.string.tip_ifc_route_undo),
        // the tools of Edit of the 3D viewer: as a strip on the right, or back in the panel
        R.string.ed_dock to g(R.drawable.ic_pin, R.string.tip_ed_dock),
        R.string.ed_undock to g(R.drawable.ic_pin_off, R.string.tip_ed_undock),
        R.string.ifc_save_here to g(R.drawable.ic_download, R.string.tip_ifc_save_here),
        // the property panel and the tee into a segment
        R.string.prop_add to g(R.drawable.ic_plus, R.string.tip_prop_add),
        R.string.ifc_split_run to g(R.drawable.ic_p_refnet, R.string.tip_ifc_split_run),
        R.string.save_next to g(R.drawable.ic_download, R.string.tip_save_next),
        // С25: the house sketch for Sikkatu
        R.string.sk_plot to g(R.drawable.ic_i_boundary, R.string.tip_sk_plot),
        R.string.sk_plot_poly to g(R.drawable.ic_i_boundary, R.string.tip_sk_plot_poly),
        R.string.sk_room to g(R.drawable.ic_i_rooms, R.string.tip_sk_room),
        R.string.sk_room_poly to g(R.drawable.ic_i_rooms, R.string.tip_sk_room_poly),
        R.string.sk_door to g(R.drawable.ic_i_door, R.string.tip_sk_door),
        R.string.sk_window to g(R.drawable.ic_i_window, R.string.tip_sk_window),
        R.string.sk_stair to g(R.drawable.ic_p_stair, R.string.tip_sk_stair),
        R.string.sk_entry to g(R.drawable.ic_t_point, R.string.tip_sk_entry),
        R.string.sk_north to g(R.drawable.ic_axis_z, R.string.tip_sk_north),
        R.string.sk_storey_n to g(R.drawable.ic_i_storey, R.string.tip_sk_storey),
        R.string.sk_check to g(R.drawable.ic_check, R.string.tip_sk_check),
        R.string.sk_show_all to g(R.drawable.ic_eye, R.string.tip_sk_show_all),
        R.string.sk_send to g(R.drawable.ic_send, R.string.tip_sk_send),
        // a room as a whole, a storey once more
        R.string.sk_room_rename to g(R.drawable.ic_text, R.string.tip_sk_room_rename),
        R.string.sk_room_move to g(R.drawable.ic_move, R.string.tip_sk_room_move),
        R.string.sk_room_copy to g(R.drawable.ic_copy, R.string.tip_sk_room_copy),
        R.string.sk_room_turn to g(R.drawable.ic_rotate, R.string.tip_sk_room_turn),
        R.string.sk_room_mirror to g(R.drawable.ic_mirror, R.string.tip_sk_room_mirror),
        R.string.sk_room_delete to g(R.drawable.ic_trash, R.string.tip_sk_room_delete),
        R.string.sk_room_outline to g(R.drawable.ic_t_polyline, R.string.tip_sk_room_outline),
        R.string.sk_copy_storey to g(R.drawable.ic_copy, R.string.tip_sk_copy_storey),
        // the picture under the drawing
        R.string.ul_title to g(R.drawable.ic_image, R.string.tip_ul_title),
        R.string.ul_pick to g(R.drawable.ic_folder, R.string.tip_ul_pick),
        R.string.ul_replace to g(R.drawable.ic_folder, R.string.tip_ul_replace),
        R.string.ul_scale to g(R.drawable.ic_ruler, R.string.tip_ul_scale),
        R.string.ul_move to g(R.drawable.ic_move, R.string.tip_ul_move),
        R.string.ul_hide to g(R.drawable.ic_eye_off, R.string.tip_ul_hide),
        R.string.ul_show to g(R.drawable.ic_eye, R.string.tip_ul_show),
        R.string.ul_remove to g(R.drawable.ic_trash, R.string.tip_ul_remove),
        // the answer to a sheet of plans
        R.string.an_answer to g(R.drawable.ic_chat, R.string.tip_an_answer),
        R.string.an_choose to g(R.drawable.ic_check, R.string.tip_an_choose),
        R.string.an_chosen to g(R.drawable.ic_check, R.string.tip_an_choose),
        R.string.an_remark to g(R.drawable.ic_pencil, R.string.tip_an_remark),
        R.string.an_show to g(R.drawable.ic_fit, R.string.tip_an_show),
        R.string.an_note_add to g(R.drawable.ic_pin, R.string.tip_an_note_add),
        R.string.an_send to g(R.drawable.ic_send, R.string.tip_an_send),
        R.string.an_share to g(R.drawable.ic_upload, R.string.tip_an_share),
        // the drawing on paper
        R.string.pl_open to g(R.drawable.ic_print, R.string.tip_pl_open),
        R.string.pl_paper to g(R.drawable.ic_paper, R.string.tip_pl_paper),
        R.string.pl_turn to g(R.drawable.ic_rotate, R.string.tip_pl_turn),
        R.string.pl_all to g(R.drawable.ic_fit_all, R.string.tip_pl_all),
        R.string.pl_tiles to g(R.drawable.ic_copy, R.string.tip_pl_tiles),
        R.string.pl_colors to g(R.drawable.ic_palette, R.string.tip_pl_colors),
        R.string.pl_notes to g(R.drawable.ic_note, R.string.tip_pl_notes),
        R.string.pl_unit to g(R.drawable.ic_ruler, R.string.tip_pl_unit),
        R.string.pl_save to g(R.drawable.ic_download, R.string.tip_pl_save),
        R.string.pl_print to g(R.drawable.ic_print, R.string.tip_pl_print),
        R.string.pl_share to g(R.drawable.ic_send, R.string.tip_pl_share),
        // the notes at places of the drawing
        R.string.nt_title to g(R.drawable.ic_note, R.string.tip_nt_title),
        R.string.nt_new to g(R.drawable.ic_note, R.string.tip_nt_new),
        R.string.nt_write to g(R.drawable.ic_pencil, R.string.nt_write),
        R.string.nt_open_it to g(R.drawable.ic_forward, R.string.nt_open_it),
        R.string.nt_report to g(R.drawable.ic_doc, R.string.tip_nt_report),
        R.string.nt_share to g(R.drawable.ic_send, R.string.tip_nt_share),
        R.string.nt_point to g(R.drawable.ic_t_point, R.string.tip_nt_point),
        R.string.nt_cloud to g(R.drawable.ic_cloud, R.string.tip_nt_cloud),
        R.string.nt_arrow to g(R.drawable.ic_arrow, R.string.tip_nt_arrow),
        R.string.nt_line to g(R.drawable.ic_t_pen, R.string.tip_nt_line),
        R.string.nt_undo to g(R.drawable.ic_undo, R.string.nt_undo),
        R.string.nt_camera to g(R.drawable.ic_camera, R.string.tip_nt_camera),
        R.string.nt_gallery to g(R.drawable.ic_image, R.string.tip_nt_gallery),
        R.string.nt_record to g(R.drawable.ic_mic, R.string.tip_nt_record),
        R.string.nt_voice_remove to g(R.drawable.ic_trash, R.string.nt_voice_remove),
        R.string.nt_due to g(R.drawable.ic_calendar, R.string.tip_nt_due),
        R.string.nt_no_due to g(R.drawable.ic_close, R.string.nt_no_due),
        R.string.nt_save to g(R.drawable.ic_save, R.string.nt_save),
        R.string.nt_done to g(R.drawable.ic_check, R.string.tip_nt_done),
        R.string.nt_reopen to g(R.drawable.ic_undo, R.string.nt_reopen),
        R.string.nt_delete to g(R.drawable.ic_trash, R.string.nt_delete),
        R.string.nt_photo_keep to g(R.drawable.ic_check, R.string.nt_photo_keep),
        R.string.nt_photo_remove to g(R.drawable.ic_trash, R.string.nt_photo_remove),
        // С28: the FPS test of the drawing screen
        R.string.viewer_fps_test to g(R.drawable.ic_history, R.string.tip_bar_fps),
        R.string.c30_sheets to g(R.drawable.ic_doc, R.string.tip_c30_sheets),
        R.string.c30_model to g(R.drawable.ic_back, R.string.tip_c30_model),
        R.string.c30_show_in_model to g(R.drawable.ic_search, R.string.tip_c30_show_in_model),
    )

    /** The glyph of the button whose label is the string [label]; null when none was drawn for it. */
    fun of(@StringRes label: Int): Glyph? = table[label]

    /** Every listed label with its glyph (for the tests). */
    fun all(): Map<Int, Glyph> = table

    /** The "save a translated copy" buttons: their labels carry the language, so they cannot be keyed by a resource. */
    val saveTranslated = g(R.drawable.ic_download, R.string.tip_save_translated)

    /** The same for a model: its label carries the language too. */
    val saveTranslatedIfc = g(R.drawable.ic_download, R.string.tip_save_translated_ifc)

    /** The drawing that stands for an object type on the "add" buttons. */
    fun forObjectType(type: String): Int = when (type) {
        "LINE" -> R.drawable.ic_t_line
        "RECT" -> R.drawable.ic_t_rect
        "CIRCLE" -> R.drawable.ic_t_circle
        "ARC" -> R.drawable.ic_t_arc
        "LWPOLYLINE" -> R.drawable.ic_t_polyline
        "POLYGON" -> R.drawable.ic_t_polygon
        "ELLIPSE" -> R.drawable.ic_t_ellipse
        "POINT" -> R.drawable.ic_t_point
        "TEXT" -> R.drawable.ic_text
        "MTEXT" -> R.drawable.ic_paragraph
        "DIMENSION" -> R.drawable.ic_t_dim
        "CIRCLE2P" -> R.drawable.ic_t_circle2
        "CIRCLE3P" -> R.drawable.ic_t_circle3
        "ARC3P" -> R.drawable.ic_t_arc3
        "LEADER" -> R.drawable.ic_t_leader
        "BLOCK", "INSERT" -> R.drawable.ic_t_block
        "SMARTPEN" -> R.drawable.ic_t_pen
        else -> R.drawable.ic_plus
    }
}
