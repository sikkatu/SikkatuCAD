// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject

/**
 * Editing of the open IFC model through its Rust session (phase 6A): the same `edit` requests an agent sends.
 * Lengths are metres in world coordinates, angles are degrees. All methods block: call them from the worker thread.
 *
 * The model is checked by the library when an element is made or changed (an authoring batch is all or nothing),
 * so the whole-model `validate` is not run after every touch here; an agent or the user can ask for it separately.
 */
class IfcEditor(val session: Long) {

    private fun request(op: String, build: JSONObject.() -> Unit = {}): Result<JSONObject> =
        CadBridge.call(session, JSONObject().put("op", op).put("session", session).apply(build))

    /** `target` is the GlobalId of the element; null for the actions that name none (the `add_*` that start a new element). */
    fun edit(target: String?, action: String, params: JSONObject = JSONObject()): Result<JSONObject> =
        request("edit") {
            if (target != null) put("target", target)
            put("action", action)
            // C12.1: on the screen the pipes and ducts connected to a moved element follow it
            // C14.3: and the walls joined to a moved wall
            val p = if (action == "move" || action == "rotate" || action == "move_normal") {
                JSONObject(params.toString()).apply {
                    if (!has("drag_runs") && action != "move_normal") put("drag_runs", true)
                    if (!has("drag_joined")) put("drag_joined", true)
                }
            } else {
                params
            }
            put("params", p)
            put("validate", false)
            // the guard against an emptied model (C18.3) is for agents: the person here deletes on purpose and has undo
            put("allow_empty", true)
        }

    fun undo(): Result<JSONObject> = request("undo")

    fun redo(): Result<JSONObject> = request("redo")

    fun status(): Result<DrawingEditor.Status> = request("status").map { with(DrawingEditor) { it.toStatus() } }

    /** The words of the model that a person reads: names, descriptions, text properties (`extract_texts`). */
    fun extractTexts(): Result<List<TextTranslations.Entry>> = request("extract_texts").map { reply ->
        val arr = reply.optJSONArray("texts") ?: JSONArray()
        List(arr.length()) { i ->
            val o = arr.getJSONObject(i)
            TextTranslations.Entry(o.optString("id"), o.optString("type"), o.optString("text"), o.optString("layer"))
        }
    }

    /**
     * Put texts in (`apply_texts`): [texts] maps the id of a text to its new words. The reply has `applied`, `failed`
     * and `steps`, the number of history steps that the change took (`undo` that many times takes it back).
     */
    fun applyTexts(texts: Map<String, String>): Result<JSONObject> = request("apply_texts") {
        put("texts", JSONArray().apply { texts.forEach { (id, text) -> put(JSONObject().put("id", id).put("text", text)) } })
    }

    // ---- stage C10: what the model has for networks, and the storeys to place on

    /** Any read operation of the session (`ports`, `trace`, `systems`, `mep_check`, `storeys` ...). */
    fun read(op: String, build: JSONObject.() -> Unit = {}): Result<JSONObject> = request(op, build)

    /** The storeys of the model: GlobalId, name and the height of the floor in the world (metres). */
    fun storeys(): Result<List<Storey>> = request("storeys").map { reply ->
        val arr = reply.optJSONArray("storeys") ?: JSONArray()
        List(arr.length()) { i ->
            val o = arr.getJSONObject(i)
            Storey(o.optString("guid"), o.optString("name"), o.optDouble("z", 0.0))
        }
    }

    data class Storey(val guid: String, val name: String, val z: Double)

    /** Make the session visible to an agent (`sessions`). */
    fun share(): Result<JSONObject> = request("share")

    /** Write the model to [path] as IFC. The library reads it back and compares entity counts and GlobalIds. */
    fun save(path: String, passport: Boolean = false, appVersion: String? = null): Result<JSONObject> = request("save") {
        put("path", path)
        put("overwrite", true)
        if (passport) {
            put("passport", true) // the passport goes beside the file: NAME.json
            appVersion?.let { put("app_version", it) }
        }
    }

    companion object {
        /** Actions that start a new element and name no target. */
        val CREATE = listOf(
            "add_storey", "add_wall", "add_slab", "add_column", "add_beam",
            // stage C10
            "add_element", "add_type", "add_preset", "add_run", "add_system",
        )
    }
}
