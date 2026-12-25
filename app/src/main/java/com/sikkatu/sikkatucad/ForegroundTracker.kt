// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.app.Application
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import java.util.concurrent.Executors

/** A screen that holds edits not yet written anywhere: a `show` must not replace it behind the person's back. */
interface UnsavedEdits {
    fun hasUnsavedEdits(): Boolean
}

/**
 * Tells the core whether any screen of the app is on (`ui_state`), and, while one is, takes the requests of `show`
 * (ТЗ 2, С4.4) and opens them. Nothing here starts a screen from the background: with the app out of sight a
 * request waits in the core and the list of folders marks it.
 */
class ForegroundTracker private constructor(app: Application) : Application.ActivityLifecycleCallbacks {
    private val main = Handler(Looper.getMainLooper())
    private val io = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-exchange").apply { isDaemon = true } }
    private var started = 0
    private var resumed: Activity? = null
    private var waiting: ShowRequest? = null

    private val poll = object : Runnable {
        override fun run() {
            if (started <= 0) return
            waiting?.let { deliver(it) } // a request that waited for a screen, or for the edits to be dealt with
            io.execute {
                val last = ExchangeBridge.take().lastOrNull()
                if (last != null) main.post { deliver(last) }
            }
            main.postDelayed(this, POLL_MS)
        }
    }

    init {
        app.registerActivityLifecycleCallbacks(this)
        io.execute { ExchangeBridge.tellBuild(AppBuild.of(app).code) }
    }

    /**
     * The newest request wins. With no screen resumed at this moment, or with unsaved edits on the screen (the 3D viewer
     * would be closed under them), it waits and is tried again at the next look at the queue.
     */
    private fun deliver(req: ShowRequest) {
        val a = resumed
        if (a == null || (a is UnsavedEdits && a.hasUnsavedEdits())) {
            waiting = req
            return
        }
        waiting = null
        a.startActivity(intentFor(a, req))
    }

    override fun onActivityStarted(activity: Activity) {
        started++
        if (started == 1) {
            io.execute { ExchangeBridge.setForeground(true) }
            main.removeCallbacks(poll)
            main.post(poll)
        }
    }

    override fun onActivityStopped(activity: Activity) {
        started = (started - 1).coerceAtLeast(0)
        if (started == 0) {
            main.removeCallbacks(poll)
            io.execute { ExchangeBridge.setForeground(false) }
        }
    }

    override fun onActivityResumed(activity: Activity) {
        resumed = activity
        waiting?.let { deliver(it) }
    }

    override fun onActivityPaused(activity: Activity) {
        if (resumed === activity) resumed = null
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
    override fun onActivityDestroyed(activity: Activity) {}

    companion object {
        private const val POLL_MS = 800L

        @Volatile private var instance: ForegroundTracker? = null

        /** Once per process, from the first screen. */
        @Synchronized
        fun install(app: Application) {
            if (instance == null) instance = ForegroundTracker(app)
        }

        /** The intent that makes the one main screen open [req] ([MainScreens]). */
        fun intentFor(context: Context, req: ShowRequest): Intent =
            MainScreens.toTheOne(Intent(context, MainActivity::class.java))
                .putExtra(ShowRequest.EXTRA_FILE, req.file)
                .putExtra(ShowRequest.EXTRA_SELECT, req.select)
                .putStringArrayListExtra(ShowRequest.EXTRA_HIGHLIGHT, ArrayList(req.highlight))
                .putStringArrayListExtra(ShowRequest.EXTRA_ISOLATE, ArrayList(req.isolate))
                .putExtra(ShowRequest.EXTRA_LOOK, req.look)

        /** The request an intent carries (see [intentFor]), or null for another intent. */
        fun requestOf(intent: Intent?): ShowRequest? {
            val file = intent?.getStringExtra(ShowRequest.EXTRA_FILE) ?: return null
            return ShowRequest(
                file,
                intent.getStringExtra(ShowRequest.EXTRA_SELECT),
                intent.getStringArrayListExtra(ShowRequest.EXTRA_HIGHLIGHT) ?: emptyList(),
                intent.getStringArrayListExtra(ShowRequest.EXTRA_ISOLATE) ?: emptyList(),
                intent.getStringExtra(ShowRequest.EXTRA_LOOK),
            )
        }
    }
}
