// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.content.SharedPreferences
import java.io.File

/** [ApiStore] over SharedPreferences. */
class PrefsApiStore(private val prefs: SharedPreferences) : ApiStore {
    override fun getString(key: String): String? = prefs.getString(key, null)
    override fun getBoolean(key: String, default: Boolean) = prefs.getBoolean(key, default)
    override fun getInt(key: String, default: Int) = prefs.getInt(key, default)
    override fun put(key: String, value: Any) {
        val e = prefs.edit()
        when (value) {
            is Boolean -> e.putBoolean(key, value)
            is Int -> e.putInt(key, value)
            is String -> e.putString(key, value)
            else -> error("unsupported value type for $key")
        }
        e.apply()
    }
}

/** The real backend: the JNI bridge (kept out of ApiRouter.kt so that file compiles on a plain JVM). */
object NativeApiBackend : ApiBackend {
    override fun call(request: String, allowPath: Boolean): String = CadBridge.api(request, allowPath)
    override fun callBytes(request: String, allowPath: Boolean): ByteArray = CadBridge.apiBytes(request, allowPath)
    override fun callRead(request: String, allowPath: Boolean): String = CadBridge.apiRead(request, allowPath)
}

/** What the service, the receiver and the settings screen share: settings, the API directory and the router. */
object ApiRuntime {
    const val ACTION_CALL = "com.sikkatu.sikkatucad.action.CALL"
    private const val PREFS = "api_prefs" // excluded from backups (res/xml/backup_rules.xml)

    @Volatile private var router: ApiRouter? = null

    fun settings(ctx: Context): ApiSettings =
        ApiSettings(PrefsApiStore(ctx.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)))

    /** The version name of the app (for the API and for the passport of an edit). */
    fun appVersion(ctx: Context): String =
        runCatching { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName }.getOrNull() ?: "?"

    /** Which version of each exchange file the person has opened (the marks of the Inbox); excluded from backups too. */
    fun seen(ctx: Context): InboxSeen =
        StoreSeen(PrefsApiStore(ctx.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)))

    /** `Android/data/<package>/files/api` (reachable with `adb push`), or the private files directory. */
    fun apiDir(ctx: Context): File {
        val base = ctx.applicationContext.getExternalFilesDir("api") ?: File(ctx.applicationContext.filesDir, "api")
        base.mkdirs()
        return base
    }

    @Synchronized
    fun router(ctx: Context): ApiRouter {
        router?.let { return it }
        val app = ctx.applicationContext
        val dir = apiDir(app)
        CadBridge.apiSetDir(dir.absolutePath)
        val build = AppBuild.of(app).code
        ExchangeBridge.tellBuild(build)
        val r = ApiRouter(
            NativeApiBackend, dir, appVersion(app), build,
            readToken = { settings(app).readToken },
            // 1.3.5 (Г2): replies of the Intent transport never go into the app's own data
            privateRoots = listOf(File(app.applicationInfo.dataDir)),
            openRoots = listOfNotNull(app.getExternalFilesDir(null)),
        ) { settings(app).token }
        r.sweep()
        router = r
        return r
    }

    /** At app start: bring the HTTP server back when the user left it switched on. */
    fun resumeIfEnabled(ctx: Context) {
        if (settings(ctx).httpEnabled && !ApiService.running) ApiService.start(ctx)
    }
}
