// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONObject

/**
 * The reply of the global API entry of the core (`CadBridge.api`) is `"<HTTP status> <JSON envelope>"`,
 * e.g. `200 {"data":{...},"ok":true}`: it is not JSON as a whole. This is the one place that reads it.
 */
object ApiReply {

    /** The `data` of a successful reply. A refused request fails with `code=<code> msg=<message>` (see `DrawingEditor.message`). */
    fun data(raw: String): JSONObject {
        val (status, body) = ApiRouter.splitStatus(raw)
        val reply = try {
            JSONObject(body)
        } catch (e: org.json.JSONException) {
            throw IllegalStateException("code=internal msg=bad reply of the core (status $status)")
        }
        if (!reply.optBoolean("ok", false)) {
            val e = reply.optJSONObject("error")
            throw IllegalStateException("code=${e?.optString("code") ?: "unknown"} msg=${e?.optString("msg") ?: body.take(200)}")
        }
        return reply.optJSONObject("data") ?: JSONObject()
    }

    /** The `session` of the reply of `new_dxf` / `open`. */
    fun session(raw: String): Long = data(raw).getLong("session")
}
