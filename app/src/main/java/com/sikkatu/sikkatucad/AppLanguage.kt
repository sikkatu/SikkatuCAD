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

    /** Language code of the screen that was set up last: "en", "ru", "zh", "es", "th" or whatever the system language is. */
    @Volatile
    var current: String = Locale.getDefault().language
        private set

    /**
     * The locale for a saved choice: "en", "ru", "zh", "es" or "th"; anything else (the empty string) is the system language.
     * С31: Spanish is the Spanish of Mexico (`es-MX`), chosen or from the system in any region: its words are in
     * `values-es` (no region, so every Spanish device gets them) and its region writes numbers with a decimal point
     * (CLDR: 1,234.5), which `Locale("es")` alone would write with a comma.
     */
    fun localeFor(code: String, system: Locale): Locale = when (code) {
        "ru" -> Locale("ru")
        "zh" -> Locale("zh")
        "en" -> Locale("en")
        "es" -> MEXICO
        "th" -> Locale("th")
        else -> if (system.language == "es") MEXICO else system
    }

    /** The Spanish of the app (С31). */
    val MEXICO: Locale = Locale("es", "MX")

    fun remember(locale: Locale) {
        current = locale.language
        currentLocale = locale
    }

    /** The locale of the screen that was set up last (its region decides how numbers are written). */
    @Volatile
    var currentLocale: Locale = Locale.getDefault()
        private set

    /**
     * A number as the language of the app writes it (the decimal sign and the grouping of its locale), with [decimals]
     * digits after the sign; with a smaller [minDecimals] the zeros at the end are left out down to that many.
     */
    fun formatNumber(value: Double, decimals: Int, locale: Locale = currentLocale, minDecimals: Int = decimals): String {
        if (!value.isFinite()) return value.toString()
        val f = java.text.NumberFormat.getNumberInstance(locale)
        f.maximumFractionDigits = decimals
        f.minimumFractionDigits = minDecimals
        return f.format(value)
    }

    /**
     * A moment of the file history as the language of the app writes it. Spanish (es-MX, С31), Russian and Thai have the day
     * first and the full year (CLDR); English and Chinese keep the short month-day of earlier releases.
     */
    fun formatHistoryTime(ms: Long, locale: Locale = currentLocale, zone: java.util.TimeZone = java.util.TimeZone.getDefault()): String {
        val pattern = when (locale.language) {
            "es", "th" -> "dd/MM/yyyy HH:mm"
            "ru" -> "dd.MM.yyyy HH:mm"
            else -> "MM-dd HH:mm"
        }
        val f = java.text.SimpleDateFormat(pattern, locale)
        f.timeZone = zone
        return f.format(java.util.Date(ms))
    }

    /** "Язык интерфейса / Interface language"; the English alone when the interface is English. */
    fun withEnglish(local: String, english: String): String = if (local == english) english else "$local / $english"
}
