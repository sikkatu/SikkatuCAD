// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject

/**
 * The app's side of the exchange queue that lives in the Rust core: it tells the core when the screen is on and takes
 * the requests of `show`. These calls are for the app's own screens (the core refuses them on HTTP). Every function
 * blocks for a moment: call them from a worker thread. A failed call is an empty answer: the queue is a convenience.
 */
object ExchangeBridge {
    private fun run(request: JSONObject): JSONObject? =
        runCatching { ApiReply.data(CadBridge.api(request.toString(), true)) }.getOrNull()

    /** The screen of the app is on (true) or not (false): a `show` is handed to the screen at once, or it waits. */
    fun setForeground(on: Boolean) {
        run(JSONObject().put("op", "ui_state").put("foreground", on))
    }

    /** Which build of the app this is: `health` and the passport of an edit name it. */
    fun tellBuild(build: String) {
        run(JSONObject().put("op", "ui_state").put("build", build))
    }

    /** The requests that came while the screen was on. */
    fun take(): List<ShowRequest> =
        run(JSONObject().put("op", "show_take"))?.let { ShowRequest.list(it, "requests") } ?: emptyList()

    /** The request that waits for [file] (taken out of the queue), and the ones for the screen that came meanwhile. */
    fun takeFor(file: String): List<ShowRequest> =
        run(JSONObject().put("op", "show_take").put("file", file))?.let { ShowRequest.list(it, "requests") } ?: emptyList()

    /** The files that a program asked to show while the screen was off (nothing is taken out of the queue). */
    fun pendingFiles(): Set<String> =
        run(JSONObject().put("op", "show_pending"))?.let { ShowRequest.list(it, "pending").map { r -> r.file }.toSet() } ?: emptySet()
}
