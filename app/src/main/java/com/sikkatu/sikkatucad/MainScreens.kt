// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Intent

/**
 * There is one main screen, at the bottom of the task of the app, and the other screens are above it.
 *
 * Whoever leaves the app and comes back by its icon finds the screen that was there: a note half written, a PDF, the model.
 * A file that another app opens goes to that main screen ([OpenActivity]), and what is above it is closed, as it shows
 * another file. Android may still start a second main screen (its icon, when the first one was started for a file; an app
 * that names MainActivity itself): that one passes on what it was started for, and goes ([passOn]).
 */
object MainScreens {
    private const val EXTRA_PASSED = "main.passed"
    private const val GRANTS = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
        Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or Intent.FLAG_GRANT_PREFIX_URI_PERMISSION

    /** [intent] goes to the one main screen: what is above it is closed. */
    fun toTheOne(intent: Intent): Intent = intent.addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)

    /** The icon of the app was touched, on the home screen or in the bar of a tablet. */
    fun isIcon(intent: Intent?): Boolean = intent?.data == null && intent?.action == Intent.ACTION_MAIN && intent.hasCategory(Intent.CATEGORY_LAUNCHER)

    /** True: [screen], a new main screen, is not the one; what it was started for goes to the one, and it is finished. */
    fun passOn(screen: Activity): Boolean {
        val intent = screen.intent ?: return false
        if (screen.isTaskRoot || intent.getBooleanExtra(EXTRA_PASSED, false)) return false
        // first of all it is no main screen any more: what is sent would come back to it
        screen.finish()
        screen.overridePendingTransition(0, 0)
        // after a touch of the icon the screens under it are seen again, as they were
        if (!isIcon(intent)) send(screen, intent)
        return true
    }

    /** The file of [intent] goes from [from] to the one main screen; whatever else another app has put into it does not. */
    fun send(from: Activity, intent: Intent) {
        val on = Intent(from, MainActivity::class.java).setAction(intent.action).setDataAndType(intent.data, intent.type).putExtra(EXTRA_PASSED, true)
        fun start(grants: Int) = from.startActivity(toTheOne(on.setFlags(grants or Intent.FLAG_ACTIVITY_NEW_TASK)))
        // an app may give more than it lets pass on: to read the file is enough
        runCatching { start(intent.flags and GRANTS) }.recoverCatching { start(Intent.FLAG_GRANT_READ_URI_PERMISSION) }.recoverCatching { start(0) }
    }
}
