// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.util.Locale

/**
 * The interface language of the app, as far as it is plain Kotlin (the Android part is [AppLanguageContext]).
 *
 * The user picks it once in Settings and every screen has to use it: the main screen, the 3D viewer, the inbox and
 * the API screen. [current] is what the messages of the core are translated into ([CoreMessages]); it is set each
 * time a screen is given its language, so it does not depend on what the system left in `Locale.getDefault()`.
 */
object AppLanguage {

    /** Language code of the screen that was set up last: "en", "ru", "zh" or whatever the system language is. */
    @Volatile
    var current: String = Locale.getDefault().language
        private set

    /** The locale for a saved choice: "en", "ru" or "zh"; anything else (the empty string) is the system language. */
    fun localeFor(code: String, system: Locale): Locale = when (code) {
        "ru" -> Locale("ru")
        "zh" -> Locale("zh")
        "en" -> Locale("en")
        else -> system
    }

    fun remember(locale: Locale) {
        current = locale.language
    }
}
