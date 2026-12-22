// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File

/** The strings of one language ([folder]: `values`, `values-ru` ...) for tests of the plain Kotlin that takes a [Say]. */
class Words(folder: String) {
    private val texts: Map<String, String> = listOf("src/main/res", "app/src/main/res").map { File(it, folder) }.first { it.isDirectory }
        .listFiles { f -> f.name.startsWith("strings") }!!
        .flatMap { Regex("""<string name="([^"]+)"[^>]*>([^<]*)</string>""").findAll(it.readText()).toList() }
        .associate { it.groupValues[1] to it.groupValues[2].replace("\\'", "'").replace("\\\"", "\"").replace("&amp;", "&") }

    private val names: Map<Int, String> = R.string::class.java.fields.associate { it.getInt(null) to it.name }

    val say: Say = { id, args -> texts.getValue(names.getValue(id)).format(*args) }
}
