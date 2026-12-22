// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Test

class LayerVisibilityTest {
    private val layers = LayerVisibility().apply { reset(listOf("off")) }

    @Test
    fun aDrawingOpensAsItsFileSays() {
        assertEquals(setOf("off"), layers.hidden)
        layers.choose("walls", drawn = false)
        layers.reset(listOf("other"))
        assertEquals("nothing is left of the last drawing", setOf("other"), layers.hidden)
    }

    @Test
    fun anEditLeavesWhatThePersonChose() {
        layers.choose("walls", drawn = false) // hidden to see less
        layers.choose("off", drawn = true) // off in the file, looked at all the same
        layers.update(listOf("off")) // an edit that is not about layers
        assertEquals(setOf("walls"), layers.hidden)
        layers.update(listOf("off", "axes")) // an agent switched a layer off
        assertEquals(setOf("walls", "axes"), layers.hidden)
    }

    @Test
    fun aLayerThatTheEditItselfSwitchesFollowsTheEdit() {
        layers.choose("off", drawn = true)
        layers.update(emptyList()) // switched on in the drawing
        layers.update(listOf("off")) // and off again: newer than the choice
        assertEquals(setOf("off"), layers.hidden)
        layers.choose("walls", drawn = false)
        layers.update(listOf("off", "walls"))
        layers.update(listOf("off"))
        assertEquals("the layer was switched on in the drawing", setOf("off"), layers.hidden)
    }

    @Test
    fun allOnAndAllOff() {
        val all = listOf("0", "walls", "off")
        layers.chooseAll(all, drawn = false)
        assertEquals(all.toSet(), layers.hidden)
        layers.chooseAll(all, drawn = true)
        assertEquals(emptySet<String>(), layers.hidden)
        layers.update(listOf("off"))
        assertEquals("an edit does not take it back", emptySet<String>(), layers.hidden)
    }
}
