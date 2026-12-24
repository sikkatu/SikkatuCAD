// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.os.Bundle

/**
 * The door for the files of other apps. The main screen does not take them itself: when it was started for the very file
 * that is opened again, Android only brings the app to the front, whatever it shows by then.
 */
class OpenActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        intent?.let { MainScreens.send(this, it) }
        finish()
    }
}
