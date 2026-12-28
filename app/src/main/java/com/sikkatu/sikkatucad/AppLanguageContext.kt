// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import java.util.Locale

/**
 * Gives a screen the language the user picked (see [AppLanguage]).
 *
 * Every activity calls [wrap] from `attachBaseContext`. Before this, only the main screen did, and the 3D viewer, the
 * inbox and the API screen came out in the language of the system.
 */
object AppLanguageContext {
    private const val PREFS_NAME = "cad_prefs"
    private const val KEY_LANGUAGE = "app_language"

    /** "" = system default, "ru", "en", "zh", "es" (Spanish of Mexico), "th". */
    fun saved(context: Context): String =
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).getString(KEY_LANGUAGE, "").orEmpty()

    fun save(context: Context, code: String) {
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit().putString(KEY_LANGUAGE, code).apply()
    }

    fun wrap(context: Context): Context {
        val system: Locale = Resources.getSystem().configuration.locales[0]
        val locale = AppLanguage.localeFor(saved(context), system)
        Locale.setDefault(locale)
        AppLanguage.remember(locale)
        val config = Configuration(context.resources.configuration)
        config.setLocale(locale)
        return context.createConfigurationContext(config)
    }
}
