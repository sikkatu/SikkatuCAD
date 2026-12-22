// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.util.Locale
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test

/** The side panel showed `{"aci":252}` and `null` as they come from the core (T15 acceptance screenshot). */
class ObjectTextTest {
    private val before = AppLanguage.currentLocale
    private val say = Words("values").say

    @Before
    fun english() = AppLanguage.remember(Locale.ENGLISH)

    @After
    fun asBefore() = AppLanguage.remember(before)

    private fun color(json: String) = ObjectText.color(JSONObject(json).opt("c"), say)

    @Test
    fun indexColours() {
        assertEquals("ACI 252", color("""{"c":{"aci":252}}"""))
        assertEquals("By layer", color("""{"c":{"aci":256}}"""))
        assertEquals("By block", color("""{"c":{"aci":0}}"""))
        assertEquals("None", color("""{"c":{"aci":257}}"""))
    }

    @Test
    fun trueColour() {
        assertEquals("RGB 255, 128, 0", color("""{"c":{"rgb":[255,128,0]}}"""))
    }

    @Test
    fun noColourIsADash() {
        assertEquals("-", ObjectText.color(null, say))
        assertEquals("-", color("""{"c":{}}"""))
        assertEquals("-", color("""{"c":"x"}"""))
    }

    @Test
    fun lineweights() {
        assertEquals("0.13 mm", ObjectText.lineweight(13, say))
        assertEquals("0.00 mm", ObjectText.lineweight(0, say))
        assertEquals("By layer", ObjectText.lineweight(-1, say))
        assertEquals("By block", ObjectText.lineweight(-2, say))
        assertEquals("Default", ObjectText.lineweight(-3, say))
    }

    @Test
    fun linetypes() {
        assertEquals("By layer", ObjectText.linetype("ByLayer", say))
        assertEquals("By block", ObjectText.linetype("BYBLOCK", say))
        assertEquals("DASHED", ObjectText.linetype("DASHED", say))
    }

    @Test
    fun aJsonNullGuidIsNoGuid() {
        assertNull(ObjectText.guid(JSONObject("""{"g":null}""")))
        assertNull(ObjectText.guid(JSONObject("""{}""")))
        assertNull(ObjectText.guid(JSONObject("""{"g":" "}""")))
        assertEquals("3Fj9", ObjectText.guid(JSONObject("""{"g":"3Fj9"}""")))
    }

    @Test
    fun measureRowsShowLengthsInTheUnitOfTheDrawing() {
        val rect = JSONObject("""{"handle":"2A","type":"LWPOLYLINE","units":"Millimeters","perimeter":300.0,"area":5000.0,"closed":true}""")
        assertEquals(listOf("perimeter" to "300 mm", "area" to "5,000 mm²"), ObjectText.measureRows(rect, say))
        val line = JSONObject("""{"units":"Meters","length":5.12345}""")
        assertEquals(listOf("length" to "5.123 m"), ObjectText.measureRows(line, say))
        val open = JSONObject("""{"units":"Unspecified","length":20.0,"area_if_closed":50.0}""")
        assertEquals(listOf("length" to "20", "area_if_closed" to "50"), ObjectText.measureRows(open, say))
        assertEquals(emptyList<Pair<String, String>>(), ObjectText.measureRows(JSONObject("""{"units":"Meters"}"""), say))
    }

    private fun area(v: Double, units: String, say: Say = this.say) = DrawingUnits.area(v, units, say)

    /** The floor of a room was "60000000 mm²". */
    @Test
    fun theAreaOfARoomIsInSquareMetres() {
        assertEquals("60 m²", area(60_000_000.0, "Millimeters"))
        assertEquals("27.29 m²", area(27_286_600.0, "Millimeters"))
        assertEquals("27.29 m²", area(272_866.0, "Centimeters"))
        assertEquals("27.29 m²", area(27.2866, "Meters"))
        assertEquals("0.125 m²", area(125_000.0, "Millimeters"))
        // a small part stays in the units it is drawn in
        assertEquals("90,000 mm²", area(90_000.0, "Millimeters"))
        assertEquals("0.001 km²", area(0.0010004, "Kilometers"))
        assertEquals("1.25 ft²", area(180.0, "Inches"))
        assertEquals("100 in²", area(100.0, "Inches"))
        assertEquals("12.5 ft²", area(12.5, "Feet"))
        assertEquals("60000000", area(60_000_000.0, "Parsecs").replace(",", ""))
    }

    /** The spaces that a language puts between the thousands are of several kinds; here they are all the same. */
    private fun plain(text: String) = text.replace(Regex("[\\u00a0\\u202f]"), " ")

    @Test
    fun theUnitsAreInTheLanguageOfTheApp() {
        AppLanguage.remember(Locale("ru"))
        val ru = Words("values-ru").say
        assertEquals("27,29 м²", area(27_286_600.0, "Millimeters", ru))
        assertEquals("90 000 мм²", plain(area(90_000.0, "Millimeters", ru)))
        assertEquals("20 000 × 30 000 мм", plain(DrawingUnits.size(20_000.0, 30_000.0, "Millimeters", ru)))
        assertEquals("По слою", ObjectText.lineweight(-1, ru))
        assertEquals("0,13 мм", ObjectText.lineweight(13, ru))
        AppLanguage.remember(Locale("zh"))
        assertEquals("27.29 平方米", area(27_286_600.0, "Millimeters", Words("values-zh").say))
        AppLanguage.remember(AppLanguage.MEXICO)
        assertEquals("27.29 m²", area(27_286_600.0, "Millimeters", Words("values-es").say))
        assertEquals("1.25 pies²", area(180.0, "Inches", Words("values-es").say))
    }
}
