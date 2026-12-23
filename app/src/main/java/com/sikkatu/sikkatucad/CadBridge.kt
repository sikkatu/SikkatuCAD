// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject

/**
 * JNI bridge to the Rust `cadbridge` library (acadrust-based).
 *
 * All native calls return a status string:
 *  - cbOpen         -> "<session_id>" (positive integer as string) or "ERR:..."
 *  - cbSourceFormat -> "dwg" | "dxf" or "ERR:..."
 *  - cbExtractTexts -> JSON array [{"id","type","text","layer"}] or "ERR:..."
 *  - cbApplyTexts   -> "OK:<applied_count>" or "ERR:..."
 *  - cbSaveDxf/Dwg  -> "OK" or "ERR:..."
 *  - cbProbeDump    -> JSON dump (debug) or "ERR:..."
 */
object CadBridge {

    data class TextItem(
        val id: String,
        val type: String,
        val text: String,
        val layer: String
    )

    init {
        System.loadLibrary("cadbridge")
    }

    private external fun cbOpen(path: String): String
    private external fun cbClose(sessionId: Long)
    private external fun cbSourceFormat(sessionId: Long): String
    private external fun cbExtractTexts(sessionId: Long): String
    private external fun cbApplyTexts(sessionId: Long, json: String): String
    private external fun cbSaveDxf(sessionId: Long, path: String): String
    private external fun cbSaveDwg(sessionId: Long, path: String): String
    private external fun cbProbeDump(sessionId: Long): String
    private external fun cbCall(sessionId: Long, request: String): String
    private external fun cbCallBytes(sessionId: Long, request: String): ByteArray
    private external fun cbApiSetDir(path: String): String
    private external fun cbApi(request: String, allowPath: Boolean): String
    private external fun cbApiRead(request: String, allowPath: Boolean): String
    private external fun cbApiBytes(request: String, allowPath: Boolean): ByteArray

    /** Hears of every call before it is made, on the thread that makes it: a test sees that the screen waits for none. */
    internal var listener: ((String) -> Unit)? = null

    private fun asked(what: String) {
        listener?.invoke(what)
    }

    fun open(path: String): Result<Long> = runCatching {
        asked("cbOpen")
        val r = cbOpen(path)
        if (r.startsWith("ERR:")) error(r.removePrefix("ERR:"))
        r.trim().toLongOrNull() ?: error("bad session id: $r")
    }

    fun close(sessionId: Long) = runCatching { asked("cbClose"); cbClose(sessionId) }

    fun sourceFormat(sessionId: Long): Result<String> = runCatching {
        asked("cbSourceFormat")
        val r = cbSourceFormat(sessionId)
        if (r.startsWith("ERR:")) error(r.removePrefix("ERR:"))
        r.trim()
    }

    fun extractTexts(sessionId: Long): Result<List<TextItem>> = runCatching {
        asked("cbExtractTexts")
        val r = cbExtractTexts(sessionId)
        if (r.startsWith("ERR:")) error(r.removePrefix("ERR:"))
        val arr = JSONArray(r)
        buildList {
            for (i in 0 until arr.length()) {
                val o: JSONObject = arr.getJSONObject(i)
                add(
                    TextItem(
                        id = o.optString("id"),
                        type = o.optString("type"),
                        text = o.optString("text"),
                        layer = o.optString("layer")
                    )
                )
            }
        }
    }

    /** [edits] maps entity id -> replacement text. Returns applied count. */
    fun applyTexts(sessionId: Long, edits: Map<String, String>): Result<Int> = runCatching {
        val arr = JSONArray()
        edits.forEach { (id, text) ->
            arr.put(JSONObject().put("id", id).put("text", text))
        }
        asked("cbApplyTexts")
        val r = cbApplyTexts(sessionId, arr.toString())
        if (r.startsWith("ERR:")) error(r.removePrefix("ERR:"))
        r.removePrefix("OK:").trim().toIntOrNull() ?: 0
    }

    fun saveDxf(sessionId: Long, path: String): Result<Unit> = runCatching {
        asked("cbSaveDxf")
        val r = cbSaveDxf(sessionId, path)
        if (r.startsWith("ERR:")) error(r.removePrefix("ERR:"))
    }

    fun saveDwg(sessionId: Long, path: String): Result<Unit> = runCatching {
        asked("cbSaveDwg")
        val r = cbSaveDwg(sessionId, path)
        if (r.startsWith("ERR:")) error(r.removePrefix("ERR:"))
    }

    fun probeDump(sessionId: Long): Result<String> = runCatching {
        asked("cbProbeDump")
        val r = cbProbeDump(sessionId)
        if (r.startsWith("ERR:")) error(r.removePrefix("ERR:"))
        r
    }
    /** Unified JSON API (spec 5.2): {"op":...} request -> {"ok","data"|"error"} reply. */
    fun call(sessionId: Long, request: JSONObject): Result<JSONObject> = runCatching {
        val text = request.toString()
        asked(text)
        val r = cbCall(sessionId, text)
        if (r.startsWith("ERR:")) error(r.removePrefix("ERR:"))
        val reply = JSONObject(r)
        if (!reply.optBoolean("ok", false)) {
            val e = reply.optJSONObject("error")
            error("code=${e?.optString("code") ?: "unknown"} msg=${e?.optString("msg") ?: r}")
        }
        reply.optJSONObject("data") ?: JSONObject()
    }

    /**
     * A new document for a screen of the app (`new_dxf`, `new_ifc`); returns its session. Asked without a session (0), and
     * not through [api] as an agent does: the files that agents keep open take no place from the person.
     */
    fun newForScreen(request: JSONObject): Result<Long> = call(0L, request).mapCatching { it.getLong("session") }

    /** Binary payload variant (PNG/GLB) — same envelope, data are raw bytes. */
    fun callBytes(sessionId: Long, request: JSONObject): Result<ByteArray> = runCatching {
        val text = request.toString()
        asked(text)
        cbCallBytes(sessionId, text)
    }

    /** Phase 5: the directory that `"file"` names of the API requests refer to. */
    fun apiSetDir(path: String): Result<Unit> = runCatching {
        asked("cbApiSetDir")
        val r = cbApiSetDir(path)
        if (r.startsWith("ERR:")) error(r.removePrefix("ERR:"))
    }

    /**
     * Phase 5: the global API entry for the Intent and HTTP transports (no session bookkeeping on this side).
     * Returns `"<HTTP status> <JSON envelope>"`, e.g. `200 {"data":{...},"ok":true}`.
     */
    fun api(request: String, allowPath: Boolean): String {
        asked(request)
        return cbApi(request, allowPath)
    }

    /** [api] for a token that only reads (C18.7): an op that changes something answers `403 forbidden`. */
    fun apiRead(request: String, allowPath: Boolean): String {
        asked(request)
        return cbApiRead(request, allowPath)
    }

    /** Phase 5: binary reply of `view` / `view_set` / `mesh_buffers` / `glb`, or an empty array on failure. */
    fun apiBytes(request: String, allowPath: Boolean): ByteArray {
        asked(request)
        return cbApiBytes(request, allowPath)
    }

    /** Parse a translation JSON file: [{"id", "<lang>", ...}] -> (id -> lang -> translated text). */
    fun parseTranslationJson(json: String): Map<String, Map<String, String>> {
        val out = linkedMapOf<String, MutableMap<String, String>>()
        val arr = JSONArray(json)
        for (i in 0 until arr.length()) {
            val o = arr.getJSONObject(i)
            val id = o.optString("id")
            if (id.isBlank()) continue
            val keys = o.keys()
            while (keys.hasNext()) {
                val key = keys.next()
                if (key == "id" || key == "text" || key == "type" || key == "layer") continue
                val v = o.optString(key)
                if (v.isNotBlank()) out.getOrPut(id) { linkedMapOf() }[key] = v
            }
        }
        return out
    }

    /** Serialize rows to a translation JSON file body ([lang] -> translated text). */
    fun buildTranslationJson(rows: List<TranslationRowJson>): String {
        val arr = JSONArray()
        rows.forEach { r ->
            val o = JSONObject()
                .put("id", r.id)
                .put("type", r.type)
                .put("text", r.text)
                .put("layer", r.layer)
            r.tr.forEach { (lang, value) -> o.put(lang, value) }
            arr.put(o)
        }
        return arr.toString(2)
    }

    data class TranslationRowJson(
        val id: String,
        val type: String,
        val text: String,
        val layer: String,
        val tr: Map<String, String>
    )
}