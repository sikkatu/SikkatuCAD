// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject

/**
 * Talks to the Rust core for the 3D viewer: `mesh_buffers` for the geometry and the health verdict of an IFC model,
 * `get` for the properties of one element, `view` for the agent's picture.
 * Every function blocks: call them from a worker thread.
 */
object Viewer3dLoader {

    class Loaded(
        val mesh: MeshModel,
        /** "ifc" or "drawing" (what `mesh_buffers` reports). */
        val kind: String,
        /** "model_broken", "suspect_units" or null. IFC only. */
        val verdict: String?,
        val failedProducts: Int,
        val totalProducts: Int,
        /** The revision of the session that this is: an edit after it is not in here. */
        val rev: Long,
        /** The storeys and kinds of the elements; null: the core did not tell them. */
        val groups: LookGroups?,
        /** The colours that were asked for; null: none were, or the model has nothing (more) to colour by. */
        val paint: LookPaint?,
        /** The axes of the building; none in a drawing and in a model without them. */
        val axes: List<GridAxis>,
        /** Time for the Rust side and the conversion, ms. */
        val loadMs: Long,
    )

    class AgentView(val png: ByteArray, val width: Int, val height: Int, val ms: Long)

    /**
     * [filter]: what a `show` asked to highlight or isolate; it is part of the mesh, so every reload passes it again.
     * [paint]: what the elements are coloured by ([Look.paint]).
     */
    fun load(session: Long, filter: ViewFilter = ViewFilter.NONE, paint: String? = null): Result<Loaded> = runCatching {
        val t0 = SystemClock.elapsedRealtime()
        // everything about one state of the model comes in one answer: asked for in pieces, an edit could come in between
        val request = filter.applyTo(JSONObject().put("op", "mesh_buffers").put("bundle", true).put("groups", true))
        if (paint != null) request.put("paint", JSONObject(paint))
        val bundle = CadBridge.callBytes(session, request).getOrThrow()
        if (bundle.isEmpty()) {
            // the same request through `call`: the reason of the failure
            CadBridge.call(session, request).getOrThrow()
            error("mesh_buffers returned no data")
        }
        val parts = ViewBundle.unpack(bundle)
        val meta = JSONObject(String(parts[0], Charsets.UTF_8))
        val idArray = meta.optJSONArray("ids") ?: JSONArray()
        val ids = List(idArray.length()) { if (idArray.isNull(it)) "" else idArray.optString(it) }
        val mesh = MeshModel.parse(parts[1], ids)
        val kind = if (meta.isNull("kind")) "ifc" else meta.optString("kind")

        // The verdict is advice for the user, never a reason to refuse the model.
        val health = meta.optJSONObject("health")
        val verdict = health?.takeIf { !it.isNull("verdict") }?.optString("verdict")
        val failed = health?.optInt("failed", 0) ?: 0
        val total = failed + (health?.optInt("ok", 0) ?: 0)
        val axes = if (kind != "ifc") emptyList() else CadBridge.call(session, JSONObject().put("op", "grid_axes").put("max_reply_bytes", 0))
            .mapCatching { GridAxes.parse(it, mesh.centre) }.getOrDefault(emptyList())
        val groups = LookGroups.parse(meta.optJSONObject("groups"), mesh.elements.mapTo(HashSet()) { it.id })
        val colours = LookPaint.parse(meta.optJSONObject("paint"), ids)
        Loaded(mesh, kind, verdict, failed, total, meta.optLong("rev"), groups, colours, axes, SystemClock.elapsedRealtime() - t0)
    }

    /** Other colours for the mesh that is on the screen; null: the model has changed since. */
    fun paint(session: Long, by: String, mesh: MeshModel): Result<LookPaint?> =
        CadBridge.call(session, JSONObject(by).put("op", "paint")).mapCatching { LookPaint.parse(it, mesh.ids) }

    /** Properties of the element with this GlobalId (IFC only). */
    fun properties(session: Long, guid: String): Result<JSONObject> =
        CadBridge.call(session, JSONObject().put("op", "get").put("guid", guid))

    /**
     * What the agent would see: the CPU renderer of the Rust core, 1024 x 768, with the [look] of the viewer (`section`,
     * `filter`, `color_by` ... as `view` takes them) and its selected element. The camera is isometric (north-east) unless [camera] (the one on the screen) is given. The time is
     * what the owner reads on the tablet.
     */
    fun agentView(session: Long, look: JSONObject, selectedGuid: String?, camera: CameraView? = null): Result<AgentView> = runCatching {
        val width = 1024
        val height = 768
        val req = JSONObject()
            .put("op", "view")
            .put("size", JSONArray().put(width).put(height))
            .put("want", JSONArray().put("png"))
            .put(
                "camera",
                if (camera == null) {
                    JSONObject().put("preset", "iso_ne")
                } else {
                    JSONObject()
                        .put("eye", JSONArray().put(camera.eye[0]).put(camera.eye[1]).put(camera.eye[2]))
                        .put("target", JSONArray().put(camera.target[0]).put(camera.target[1]).put(camera.target[2]))
                        .put("fov", camera.fovDeg)
                }
            )
        for (key in look.keys()) req.put(key, look.get(key))
        if (selectedGuid != null) {
            req.put("highlight", JSONObject().put("guids", JSONArray().put(selectedGuid)))
        }
        val t0 = SystemClock.elapsedRealtime()
        val bundle = CadBridge.callBytes(session, req).getOrThrow()
        val ms = SystemClock.elapsedRealtime() - t0
        if (bundle.isEmpty()) {
            // same request through `call`: the reason of the failure
            CadBridge.call(session, req).getOrThrow()
            error("view returned no data")
        }
        val parts = ViewBundle.unpack(bundle)
        val png = parts.drop(1).firstOrNull { ViewBundle.isPng(it) } ?: error("view returned no picture")
        AgentView(png, width, height, ms)
    }
}
