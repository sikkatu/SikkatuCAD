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

    /**
     * Distance, angle or area of [points] (`measure_points` of the core): each point is `[x, y, z]` in the coordinates of the
     * model, so the numbers are those of the space (the reply has `dz`, `horizontal`, `slope` for a distance).
     */
    fun measure(kind: String, points: JSONArray): Result<JSONObject> = request("measure_points") {
        put("kind", kind)
        put("points", points)
    }

    /** Many [edits] as one step of the history; what cannot be done is left out and named in the reply. */
    fun batch(edits: JSONArray): Result<JSONObject> = request("edit_batch") { put("edits", edits).put("atomic", false).put("validate", false) }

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

    // ---- stage C10: what the model has for networks, and the storeys to place on

    /** Any read operation of the session (`ports`, `trace`, `systems`, `mep_check`, `storeys` ...). */
    fun read(op: String, build: JSONObject.() -> Unit = {}): Result<JSONObject> = request(op, build)

    /**
     * An edit tried and taken back (`dry_run`), with the findings of `model_check` it would bring (C12.4, C12.9).
     * The reply is the full one; nothing changes in the model or its history.
     */
    fun tryEdit(target: String?, action: String, params: JSONObject): Result<JSONObject> =
        request("edit") {
            if (target != null) put("target", target)
            put("action", action)
            put("params", params)
            put("dry_run", true)
            put("check", JSONArray().put("model_check"))
            put("validate", false)
            put("allow_empty", true)
        }

    /** C12.9: a piece of run can start from a port: the core lays 0.3 m out of it without a refusal and through no wall. */
    fun buildsFrom(port: JSONObject): Boolean {
        val at = port.optJSONArray("at") ?: return false
        val dir = port.optJSONArray("dir") ?: return false
        val to = JSONArray()
        for (i in 0 until 3) to.put(at.optDouble(i) + 0.3 * dir.optDouble(i))
        val kind = when (port.optString("kind")) {
            "DUCT" -> "duct"
            "CABLECARRIER" -> "cable_tray"
            else -> "pipe"
        }
        val d = port.optDouble("diameter").takeIf { it.isFinite() && it > 0.0 } ?: 0.05
        val profile = if (kind == "pipe") JSONObject().put("circle", d) else JSONObject().put("rect", JSONArray().put(0.2).put(0.1))
        val p = JSONObject().put("from", port.optString("guid")).put("path", JSONArray().put(to)).put("profile", profile).put("kind", kind)
        val r = tryEdit(null, "add_run", p).getOrNull() ?: return false
        val found = r.optJSONObject("checks")?.optJSONObject("model_check")?.optJSONArray("new") ?: return true
        for (i in 0 until found.length()) if (found.optJSONObject(i)?.optString("code") == "run_through_host") return false
        return true
    }

    /** The storeys of the model: GlobalId, name and the height of the floor in the world (metres). */
    fun storeys(): Result<List<Storey>> = request("storeys").map { reply ->
        val arr = reply.optJSONArray("storeys") ?: JSONArray()
        List(arr.length()) { i ->
            val o = arr.getJSONObject(i)
            Storey(o.optString("guid"), o.optString("name"), o.optDouble("z", 0.0))
        }
    }

    data class Storey(val guid: String, val name: String, val z: Double)

    /** The type objects of the model (`IfcWindowType` ...): what `retype` can give an element. */
    fun types(): Result<List<TypeObject>> = request("find") { put("selector", "IfcTypeObject").put("limit", 20_000) }.map { reply ->
        val arr = reply.optJSONArray("items") ?: JSONArray()
        List(arr.length()) { i ->
            val o = arr.getJSONObject(i)
            TypeObject(o.optString("guid"), o.optString("class"), if (o.isNull("name")) "" else o.optString("name"), o.optLong("id"))
        }
    }

    /** [id] is the number of the object in the file: it tells apart types of the same name. */
    data class TypeObject(val guid: String, val cls: String, val name: String, val id: Long)

    /** Make the session visible to an agent (`sessions`). */
    fun share(): Result<JSONObject> = request("share")

    /**
     * Write the model to [path] as IFC. The library reads it back and compares entity counts and GlobalIds. With [texts]
     * (id of a text to its new words) the file is a translated copy: the open model keeps its own words and its history.
     */
    fun save(
        path: String,
        passport: Boolean = false,
        appVersion: String? = null,
        texts: Map<String, String>? = null,
    ): Result<JSONObject> = request("save") {
        put("path", path)
        put("overwrite", true)
        texts?.let { put("texts", DrawingEditor.textList(it)) }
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

        /** Classes of IFC2X3 that say only "a part of a pipe": the class of their type is another word (IfcPipeSegmentType). */
        private val LOOSE = Regex("IfcFlow.*|IfcDistribution.*|IfcEnergyConversionDevice|IfcFurnishingElement")

        /** Those of [all] that are made for elements of the class [cls]: IfcWallType for a wall, IfcDoorType and IfcDoorStyle for a door. */
        fun typesFor(cls: String?, all: List<TypeObject>): List<TypeObject> {
            if (cls == null) return all
            val element = cls.removeSuffix("StandardCase").removeSuffix("ElementedCase")
            val own = all.filter { it.cls.removeSuffix("Type").removeSuffix("Style") == element }
            return if (own.isEmpty() && LOOSE.matches(cls)) all else own
        }

        /** What to call [types] in a list: by name; the class goes with it when they differ in it, the number when the names repeat. */
        fun namesOf(types: List<TypeObject>): List<String> {
            val mixed = types.map { it.cls }.toSet().size > 1
            val names = types.map { if (it.name.isBlank()) it.cls else if (mixed) "${it.name} · ${it.cls}" else it.name }
            val times = names.groupingBy { it }.eachCount()
            return types.indices.map { i -> if (times.getValue(names[i]) > 1) "${names[i]} · #${types[i].id}" else names[i] }
        }
    }
}
