// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The side panel showed `{"aci":252}` and `null` as they come from the core (T15 acceptance screenshot). */
class ObjectTextTest {

    private fun color(json: String) = ObjectText.color(JSONObject(json).opt("c"))

    @Test
    fun indexColours() {
        assertEquals("ACI 252", color("""{"c":{"aci":252}}"""))
        assertEquals("ByLayer", color("""{"c":{"aci":256}}"""))
        assertEquals("ByBlock", color("""{"c":{"aci":0}}"""))
        assertEquals("None", color("""{"c":{"aci":257}}"""))
    }

    @Test
    fun trueColour() {
        assertEquals("RGB 255, 128, 0", color("""{"c":{"rgb":[255,128,0]}}"""))
    }

    @Test
    fun noColourIsADash() {
        assertEquals("-", ObjectText.color(null))
        assertEquals("-", color("""{"c":{}}"""))
        assertEquals("-", color("""{"c":"x"}"""))
    }

    @Test
    fun lineweights() {
        assertEquals("0.13 mm", ObjectText.lineweight(13))
        assertEquals("0.00 mm", ObjectText.lineweight(0))
        assertEquals("ByLayer", ObjectText.lineweight(-1))
        assertEquals("ByBlock", ObjectText.lineweight(-2))
        assertEquals("Default", ObjectText.lineweight(-3))
    }

    @Test
    fun aJsonNullGuidIsNoGuid() {
        assertNull(ObjectText.guid(JSONObject("""{"g":null}""")))
        assertNull(ObjectText.guid(JSONObject("""{}""")))
        assertNull(ObjectText.guid(JSONObject("""{"g":" "}""")))
        assertEquals("3Fj9", ObjectText.guid(JSONObject("""{"g":"3Fj9"}""")))
    }

    @Test
    fun measureRowsShowLengthsAndAreasInTheUnitOfTheDrawing() {
        val rect = JSONObject("""{"handle":"2A","type":"LWPOLYLINE","units":"Millimeters","perimeter":300.0,"area":5000.0,"closed":true}""")
        assertEquals(listOf("perimeter" to "300 mm", "area" to "5000 mm²"), ObjectText.measureRows(rect))
        val line = JSONObject("""{"units":"Meters","length":5.12345}""")
        assertEquals(listOf("length" to "5.123 m"), ObjectText.measureRows(line))
        val open = JSONObject("""{"units":"Unspecified","length":20.0,"area_if_closed":50.0}""")
        assertEquals(listOf("length" to "20", "area_if_closed" to "50"), ObjectText.measureRows(open))
        assertEquals(emptyList<Pair<String, String>>(), ObjectText.measureRows(JSONObject("""{"units":"Meters"}""")))
        assertEquals("0.001 km²", ObjectText.measureValue(0.0010004, "Kilometers", area = true))
    }
}
