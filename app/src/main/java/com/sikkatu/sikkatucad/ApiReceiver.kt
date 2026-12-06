// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/**
 * The Intent transport of the local API: `com.sikkatu.sikkatucad.action.CALL` with the string extras `op` (the JSON
 * request), `token`, and optionally `reply_path` and `reply_png`. The reply is the broadcast result (result code =
 * HTTP-like status, result data = the JSON envelope) and, with `reply_path`, a file. Switched off by default.
 *
 *     am broadcast -n com.sikkatu.sikkatucad/.ApiReceiver -a com.sikkatu.sikkatucad.action.CALL \
 *         --es token TOKEN --es op '{"op":"health"}' --es reply_path reply.json
 */
class ApiReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ApiRuntime.ACTION_CALL) return
        val pending = goAsync()
        val app = context.applicationContext
        Thread({
            try {
                val settings = ApiRuntime.settings(app)
                val reply = ApiRuntime.router(app).handleIntent(
                    settings.intentEnabled,
                    intent.getStringExtra("op"),
                    intent.getStringExtra("token"),
                    intent.getStringExtra("reply_path"),
                    intent.getStringExtra("reply_png"),
                )
                pending.resultCode = reply.status
                pending.resultData = reply.text
            } catch (t: Throwable) {
                pending.resultCode = 500
                pending.resultData = ApiRouter.errorJson("internal", t.message ?: t.javaClass.simpleName)
            } finally {
                pending.finish()
            }
        }, "sikkatu-api-intent").start()
    }
}
