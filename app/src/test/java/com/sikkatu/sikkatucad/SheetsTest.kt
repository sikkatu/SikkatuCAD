// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Test

/** С30: the scale of a viewport as the list of sheets says it. */
class SheetsTest {
    @Test
    fun scalesReadAsOnADrawing() {
        assertEquals("1:50", DrawingEditor.scaleText(50.0))
        assertEquals("1:1", DrawingEditor.scaleText(1.0))
        assertEquals("1:12.5", DrawingEditor.scaleText(12.5))
        assertEquals("2:1", DrawingEditor.scaleText(0.5))
        assertEquals("?", DrawingEditor.scaleText(0.0))
    }
}
