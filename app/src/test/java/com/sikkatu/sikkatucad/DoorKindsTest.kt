// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

/** C15.2: the kinds of door of the form are the rows of the core's table, in its order. */
class DoorKindsTest {
    @Test
    fun theFormOffersTheKindsOfTheCore() {
        val rust = listOf(File("../rust-bridge/src/ifc_doc/ifc_door.rs"), File("rust-bridge/src/ifc_doc/ifc_door.rs")).first { it.isFile }.readText()
        val table = Regex("""k\("([a-z_]+)", "([A-Z_]+)"""").findAll(rust).map { it.groupValues[1] }.toList()
        assertEquals(14, table.size)
        assertEquals(table, DoorKinds.KINDS.map { it.first })
    }
}
