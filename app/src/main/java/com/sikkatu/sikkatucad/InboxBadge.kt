// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Intent
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import java.util.concurrent.Executors

/**
 * The small button with the number of marked files (new, updated, asked to show) in the header of the main screen; it
 * opens the Inbox and is hidden while nothing is marked. The exchange folders are looked at every three seconds while
 * the screen is on.
 */
class InboxBadge(private val activity: Activity) {
    private val main = Handler(Looper.getMainLooper())
    private val io = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-inbox-badge").apply { isDaemon = true } }
    private var pill: Pill? = null
    private var shown = -1
    private var running = false

    private val tick = object : Runnable {
        override fun run() {
            if (!running) return
            val dir = ApiRuntime.apiDir(activity)
            val seen = ApiRuntime.seen(activity)
            io.execute {
                val n = ExchangeInbox.markedCount(ExchangeInbox.scan(dir, seen, ExchangeBridge.pendingFiles()))
                main.post { show(n) }
            }
            main.postDelayed(this, EVERY_MS)
        }
    }

    /** Put the button, hidden, into [bar] in front of [before]. */
    fun attach(bar: ViewGroup, before: View) {
        val p = CadUi.pill(
            activity, "0", CadUi.Look.NORMAL,
            Glyph(R.drawable.ic_folder, R.string.tip_inbox_new),
        ) { activity.startActivity(Intent(activity, InboxActivity::class.java)) }
        p.visibility = View.GONE
        p.layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
            .apply { marginEnd = CadUi.dp(activity, 8) }
        bar.addView(p, bar.indexOfChild(before))
        pill = p
    }

    /** The screen is on: look now and then every few seconds. */
    fun start() {
        running = true
        main.removeCallbacks(tick)
        main.post(tick)
    }

    fun stop() {
        running = false
        main.removeCallbacks(tick)
    }

    fun release() {
        stop()
        io.shutdown()
    }

    private fun show(n: Int) {
        if (activity.isDestroyed || n == shown) return
        shown = n
        pill?.text = n.toString()
        pill?.visibility = if (n > 0) View.VISIBLE else View.GONE
    }

    private companion object {
        const val EVERY_MS = 3000L
    }
}
