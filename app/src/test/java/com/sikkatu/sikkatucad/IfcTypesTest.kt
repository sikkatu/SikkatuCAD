// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.IfcEditor.TypeObject
import org.junit.Assert.assertEquals
import org.junit.Test

/** "Change type" offers the types that are made for the element, under names that a person can tell apart. */
class IfcTypesTest {
    private val all = listOf(
        TypeObject("a", "IfcWallType", "Brick 240", 1),
        TypeObject("b", "IfcDoorType", "Door", 2),
        TypeObject("c", "IfcDoorStyle", "Door", 3),
        TypeObject("d", "IfcDoorType", "Gate", 4),
        TypeObject("e", "IfcBeamType", "", 5),
        TypeObject("f", "IfcPipeSegmentType", "Pipe 50", 6),
    )

    private fun of(cls: String?) = IfcEditor.typesFor(cls, all).map { it.guid }

    @Test
    fun anElementGetsTheTypesOfItsClass() {
        assertEquals(listOf("a"), of("IfcWall"))
        assertEquals("a wall of IFC2X3", listOf("a"), of("IfcWallStandardCase"))
        assertEquals("styles are the types of older files", listOf("b", "c", "d"), of("IfcDoor"))
        assertEquals("the model has none for a window", emptyList<String>(), of("IfcWindow"))
    }

    @Test
    fun aPartOfAPipeInAnOlderFileGetsThemAll() {
        assertEquals(all.map { it.guid }, of("IfcFlowSegment"))
        assertEquals("the class is not known", all.map { it.guid }, of(null))
    }

    @Test
    fun namesThatRepeatHaveTheirNumbers() {
        val doors = listOf(TypeObject("b", "IfcDoorType", "Door", 2), TypeObject("c", "IfcDoorType", "Door", 3), TypeObject("d", "IfcDoorType", "Gate", 4))
        assertEquals(listOf("Door · #2", "Door · #3", "Gate"), IfcEditor.namesOf(doors))
        assertEquals("a type without a name", listOf("IfcBeamType"), IfcEditor.namesOf(listOf(all[4])))
        assertEquals("of several classes", listOf("Brick 240 · IfcWallType", "Pipe 50 · IfcPipeSegmentType"), IfcEditor.namesOf(listOf(all[0], all[5])))
    }
}
