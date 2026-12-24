// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import java.io.IOException

/**
 * Foreground service (type dataSync) that keeps the local HTTP API alive while the screen is off. It exists
 * only while the user has switched the HTTP server on; the notification has a Stop button.
 */
class ApiService : Service() {
    companion object {
        private const val CHANNEL = "api_server"
        private const val NOTIFICATION_ID = 4217
        private const val ACTION_STOP = "com.sikkatu.sikkatucad.action.STOP_API"

        @Volatile var running = false
            private set
        /** Why the last start failed (port busy, ...); shown by the settings screen. */
        @Volatile var lastError: String? = null

        fun start(ctx: Context) {
            ContextCompat.startForegroundService(ctx.applicationContext, Intent(ctx.applicationContext, ApiService::class.java))
        }

        fun stop(ctx: Context) {
            ctx.applicationContext.stopService(Intent(ctx.applicationContext, ApiService::class.java))
        }
    }

    private var server: LocalApiServer? = null
    private var wake: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            ApiRuntime.settings(this).httpEnabled = false
            stopSelf()
            return START_NOT_STICKY
        }
        val settings = ApiRuntime.settings(this)
        ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(settings.port), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        if (server == null) {
            val s = LocalApiServer(ApiRuntime.router(this), settings.port)
            try {
                s.start()
            } catch (e: IOException) {
                lastError = "port ${settings.port}: ${e.message}"
                settings.httpEnabled = false
                stopSelf()
                return START_NOT_STICKY
            }
            server = s
            running = true
            lastError = null
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            wake = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "SikkatuCAD:api").apply {
                setReferenceCounted(false)
                acquire()
            }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        server?.stop()
        server = null
        running = false
        wake?.let { if (it.isHeld) it.release() }
        wake = null
        super.onDestroy()
    }

    private fun notification(port: Int): android.app.Notification {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(NotificationChannel(CHANNEL, getString(R.string.api_channel), NotificationManager.IMPORTANCE_LOW))
        }
        // above the main screen, which "Back" and the icon of the app lead to
        val home = Intent(this, MainActivity::class.java).setAction(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val open = PendingIntent.getActivities(this, 0, arrayOf(home, Intent(this, ApiActivity::class.java)), PendingIntent.FLAG_IMMUTABLE)
        val stop = PendingIntent.getService(
            this, 1, Intent(this, ApiService::class.java).setAction(ACTION_STOP), PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_upload)
            .setContentTitle(getString(R.string.api_notification_title))
            .setContentText(getString(R.string.api_notification_text, port))
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(0, getString(R.string.api_stop), stop)
            .build()
    }
}
