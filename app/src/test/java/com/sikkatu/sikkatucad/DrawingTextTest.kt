// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** С22: a row of a drawing's text is as high as the file says, stretched to the core's width, a frame when tiny. */
class DrawingTextTest {
    @Test
    fun capitalsAreAsHighAsTheFileSaysAtAnyZoom() {
        // capitals of 0.711 em: a 250 mm text at 0.1 px/mm is 25 px high, its em 35.2 px
        assertEquals(25.0 / 0.711, DrawingText.textSize(25.0, 0.711).toDouble(), 1e-4)
        // no floor: at the view of the whole sheet a label is small, not 18 px like every other one
        assertEquals(4.0 / 0.711, DrawingText.textSize(4.0, 0.711).toDouble(), 1e-4)
        // a font that cannot be measured takes Roboto's ratio
        assertEquals(10.0 / DrawingText.DEFAULT_CAP_RATIO, DrawingText.textSize(10.0, Double.NaN).toDouble(), 1e-4)
    }

    @Test
    fun tinyRowsBecomeAFrameAndThenNothing() {
        assertEquals(DrawingText.Look.LETTERS, DrawingText.look(3.0))
        assertEquals(DrawingText.Look.FRAME, DrawingText.look(2.9))
        assertEquals(DrawingText.Look.FRAME, DrawingText.look(1.0))
        assertEquals(DrawingText.Look.NONE, DrawingText.look(0.9))
        assertEquals(DrawingText.Look.NONE, DrawingText.look(Double.NaN))
    }

    @Test
    fun aRowIsStretchedToTheWidthOfTheCore() {
        // the core laid the row out 110 px wide, the screen's font makes it 100 px: 10 % wider, so its middle is the core's
        assertEquals(1.1f, DrawingText.scaleX(110.0, 100.0), 1e-6f)
        // a row on its left baseline has no width of the core: the font as it comes
        assertEquals(1f, DrawingText.scaleX(null, 100.0), 0f)
        assertEquals(1f, DrawingText.scaleX(50.0, 0.0), 0f)
    }

    @Test
    fun theFrameOfARowIsItsWidthOrAnEstimate() {
        assertEquals(1234.0, DrawingText.frameWidth("abc", 100.0, 1234.0), 0.0)
        assertEquals(180.0, DrawingText.frameWidth("abc", 100.0, null), 1e-9)
    }

    @Test
    fun theSceneCarriesTheWidthOfARowOnlyWhenItHasOne() {
        val doc = SceneLoader.fromSceneJson(
            "t.dxf",
            JSONObject(
                """{"prims":[
                  {"k":"TEXT","p":[1,2,0],"s":"1","ht":250,"rot":0,"w":143.5,"l":"AXIS","h":"A1","ty":"MTEXT"},
                  {"k":"TEXT","p":[5,6,0],"s":"Note","ht":100,"rot":90,"l":"0","h":"A2","ty":"TEXT"}
                ],"layers":[]}"""
            )
        )
        val (a, b) = doc.entities.map { it as DxfText }
        assertEquals(143.5, a.width!!, 0.0)
        assertEquals(250.0, a.height, 0.0)
        assertNull(b.width)
        assertEquals(90.0, b.rotationDegrees, 0.0)
    }
}
