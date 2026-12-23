// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import androidx.appcompat.app.AlertDialog

/** The app was taken away before the edits of a file were saved: does the person want them back? (See [Backups].) */
object CopyQuestion {
    fun ask(activity: Activity, copy: Backups.Copy, answer: (Boolean) -> Unit) {
        AlertDialog.Builder(activity)
            .setTitle(R.string.copy_title)
            .setMessage(activity.getString(R.string.copy_text, copy.name, AppLanguage.formatHistoryTime(copy.at)))
            .setPositiveButton(R.string.copy_take) { _, _ -> answer(true) }
            .setNegativeButton(R.string.copy_leave) { _, _ -> answer(false) }
            .setCancelable(false) // to go away without an answer would open the file without the edits
            .show()
    }
}
