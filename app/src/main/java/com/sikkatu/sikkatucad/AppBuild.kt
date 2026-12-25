// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.content.pm.ApplicationInfo

/**
 * Which build of the app this is. Between two releases many builds have the same [version]; [git] tells them apart: the
 * answer of `git describe --tags --long` when the app was built, `v1.5.0-2-gf3e3c2d`, empty without git or its history.
 */
class AppBuild(private val version: String, private val git: String, private val date: String, private val debug: Boolean) {

    /**
     * `v1.5.0` for the release, `v1.5.0 + 2 · f3e3c2d` two commits after it, `…, will be 1.5.1` once the next version has
     * its number; `1.5.0, build unknown` when git was not asked.
     */
    fun name(next: (String, String) -> String, unknown: (String) -> String): String {
        val (tag, after, commit) = DESCRIBE.matchEntire(git)?.destructured ?: return unknown(version)
        val here = if (after == "0" && tag == version) "v$tag" else "v$tag + $after · $commit"
        return if (tag == version) here else next(here, version)
    }

    /** The name for programs, in one language whatever the app speaks. */
    val code: String get() = name({ here, next -> "$here, will be $next" }, { "$it, build unknown" })

    /** One line for a person: the name, the date of the commit, and a word about a debug build. */
    fun line(say: Say): String = listOfNotNull(
        name({ here, next -> say(R.string.build_next, arrayOf(here, next)) }, { say(R.string.build_unknown, arrayOf(it)) }),
        date.ifBlank { null },
        if (debug) say.word(R.string.build_debug) else null,
    ).joinToString(" · ")

    companion object {
        private val DESCRIBE = Regex("""v(\d.*)-(\d+)-g([0-9a-f]+)""")

        fun of(ctx: Context) = AppBuild(
            ApiRuntime.appVersion(ctx), ctx.getString(R.string.build_git), ctx.getString(R.string.build_date),
            ctx.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0,
        )
    }
}
