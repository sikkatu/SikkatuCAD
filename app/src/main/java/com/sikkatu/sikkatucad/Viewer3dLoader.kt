// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject

/**
 * Talks to the Rust core for the 3D viewer: `mesh_buffers` for the geometry, `mesh_report` for the health
 * verdict of an IFC model, `get` for the properties of one element, `view` for the agent's picture.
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
        /** Time for the Rust side and the conversion, ms. */
        val loadMs: Long,
    )

    class AgentView(val png: ByteArray, val width: Int, val height: Int, val ms: Long)

    /** [filter]: what a `show` asked to highlight or isolate; it is part of the mesh, so every reload passes it again. */
    fun load(session: Long, filter: ViewFilter = ViewFilter.NONE): Result<Loaded> = runCatching {
        val t0 = SystemClock.elapsedRealtime()
        val request = filter.applyTo(JSONObject().put("op", "mesh_buffers"))
        val bytes = CadBridge.callBytes(session, request).getOrThrow()
        // `callBytes` gives an empty array when the operation failed; the same request through `call`
        // fails with the reason.
        val meta = CadBridge.call(session, request).getOrThrow()
        check(bytes.isNotEmpty()) { "mesh_buffers returned no data" }
        val idArray = meta.optJSONArray("ids") ?: JSONArray()
        val ids = List(idArray.length()) { if (idArray.isNull(it)) "" else idArray.optString(it) }
        val mesh = MeshModel.parse(bytes, ids)
        val kind = if (meta.isNull("kind")) "ifc" else meta.optString("kind")

        var verdict: String? = null
        var failed = 0
        var total = 0
        if (kind == "ifc") {
            // The verdict is advice for the user, never a reason to refuse the model.
            val report = CadBridge.call(session, JSONObject().put("op", "mesh_report")).getOrNull()
            if (report != null) {
                if (!report.isNull("verdict")) verdict = report.optString("verdict")
                val totals = report.optJSONObject("totals")
                if (totals != null) {
                    failed = totals.optInt("failed", 0)
                    total = totals.optInt("ok", 0) + failed
                }
            }
        }
        Loaded(mesh, kind, verdict, failed, total, SystemClock.elapsedRealtime() - t0)
    }

    /** Properties of the element with this GlobalId (IFC only). */
    fun properties(session: Long, guid: String): Result<JSONObject> =
        CadBridge.call(session, JSONObject().put("op", "get").put("guid", guid))

    /**
     * What the agent would see: the CPU renderer of the Rust core, 1024 x 768, with the section and the selected element
     * of the viewer. The camera is isometric (north-east) unless [camera] (the one on the screen) is given. The time is
     * what the owner reads on the tablet.
     */
    fun agentView(session: Long, sectionWorldZ: Double?, selectedGuid: String?, camera: CameraView? = null): Result<AgentView> = runCatching {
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
        if (sectionWorldZ != null) {
            req.put("section", JSONObject().put("axis", "z").put("at", sectionWorldZ).put("keep", "below"))
        }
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
