// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import org.json.JSONObject

/** The values of an object (`get` of the core) as the words of a CAD program, not as JSON; [Say] gives the words. */
object ObjectText {

    /** The type of an object of a drawing (`LWPOLYLINE`) or of a drawing tool in words. */
    fun typeName(type: String, say: Say): String = when (type) {
        "LINE" -> say.word(R.string.ed_type_LINE)
        "CIRCLE" -> say.word(R.string.ed_type_CIRCLE)
        "ARC" -> say.word(R.string.ed_type_ARC)
        "LWPOLYLINE" -> say.word(R.string.ed_type_LWPOLYLINE)
        "RECT" -> say.word(R.string.ed_type_RECT)
        "POLYGON" -> say.word(R.string.ed_type_POLYGON)
        "ELLIPSE" -> say.word(R.string.ed_type_ELLIPSE)
        "TEXT" -> say.word(R.string.ed_type_TEXT)
        "MTEXT" -> say.word(R.string.ed_type_MTEXT)
        "POINT" -> say.word(R.string.ed_type_POINT)
        "DIMENSION" -> say.word(R.string.ed_type_DIMENSION)
        "CIRCLE2P" -> say.word(R.string.ed_type_CIRCLE2P)
        "CIRCLE3P" -> say.word(R.string.ed_type_CIRCLE3P)
        "ARC3P" -> say.word(R.string.ed_type_ARC3P)
        "LEADER" -> say.word(R.string.ed_type_LEADER)
        "BLOCK", "INSERT" -> say.word(R.string.ed_type_BLOCK)
        "SMARTPEN" -> say.word(R.string.ed_type_SMARTPEN)
        "POLYLINE", "POLYLINE2D", "POLYLINE3D" -> say.word(R.string.ed_type_LWPOLYLINE)
        "SPLINE" -> say.word(R.string.ed_type_SPLINE)
        "HATCH" -> say.word(R.string.ed_type_HATCH)
        "SOLID" -> say.word(R.string.ed_type_SOLID)
        "3DFACE" -> say.word(R.string.ed_type_3DFACE)
        "3DSOLID", "BODY" -> say.word(R.string.ed_type_3DSOLID)
        "ATTRIB", "ATTDEF" -> say.word(R.string.ed_type_ATTRIB)
        "TABLE" -> say.word(R.string.ed_type_TABLE)
        "MLEADER" -> say.word(R.string.ed_type_LEADER)
        "IMAGE" -> say.word(R.string.ed_type_IMAGE)
        "WIPEOUT" -> say.word(R.string.ed_type_WIPEOUT)
        "TOLERANCE" -> say.word(R.string.ed_type_TOLERANCE)
        "XLINE", "RAY" -> say.word(R.string.ed_type_XLINE)
        "VIEWPORT" -> say.word(R.string.ed_type_VIEWPORT)
        "MLINE" -> say.word(R.string.ed_type_MLINE)
        "MESH", "POLYFACEMESH", "POLYGONMESH" -> say.word(R.string.ed_type_MESH)
        "REGION" -> say.word(R.string.ed_type_REGION)
        "HELIX" -> say.word(R.string.ed_type_HELIX)
        "SHAPE" -> say.word(R.string.ed_type_SHAPE)
        "LIGHT" -> say.word(R.string.ed_type_LIGHT)
        "SURFACE" -> say.word(R.string.ed_type_SURFACE)
        "UNDERLAY" -> say.word(R.string.ed_type_UNDERLAY)
        "SECTIONSYMBOL" -> say.word(R.string.ed_type_SECTIONSYMBOL)
        "VIEWBORDER" -> say.word(R.string.ed_type_VIEWBORDER)
        "OLE2FRAME" -> say.word(R.string.ed_type_OLE2FRAME)
        "UNKNOWN", "EXTENDED" -> say.word(R.string.ed_type_UNKNOWN)
        "XREF" -> say.word(R.string.ed_type_XREF)
        else -> type
    }

    /** `{"aci":252}` -> `ACI 252`; 256 is by layer, 0 by block, 257 none; `{"rgb":[255,0,0]}` -> `RGB 255, 0, 0`. */
    fun color(value: Any?, say: Say): String {
        val o = value as? JSONObject ?: return "-"
        val rgb = o.optJSONArray("rgb")
        if (rgb != null && rgb.length() >= 3) return "RGB ${rgb.optInt(0)}, ${rgb.optInt(1)}, ${rgb.optInt(2)}"
        if (!o.has("aci")) return "-"
        return when (val aci = o.optInt("aci", 256)) {
            256 -> say.word(R.string.pick_by_layer)
            0 -> say.word(R.string.pick_by_block)
            257 -> say.word(R.string.list_none)
            else -> "ACI $aci"
        }
    }

    /** DXF lineweight in 1/100 mm: 13 -> `0.13 mm`; -1 by layer, -2 by block, -3 the default one. */
    fun lineweight(value: Int, say: Say): String = when (value) {
        -1 -> say.word(R.string.pick_by_layer)
        -2 -> say.word(R.string.pick_by_block)
        -3 -> say.word(R.string.list_default)
        else -> AppLanguage.formatNumber(value / 100.0, 2) + " " + say.word(R.string.scale_unit_mm)
    }

    /** The name of a linetype as the drawing spells it; the two that every drawing has are said in words. */
    fun linetype(name: String, say: Say): String = when {
        name.equals("ByLayer", ignoreCase = true) -> say.word(R.string.pick_by_layer)
        name.equals("ByBlock", ignoreCase = true) -> say.word(R.string.pick_by_block)
        else -> name
    }

    /** The GlobalId of an IFC object, or null when the object has none (JSON `null` is not the text "null"). */
    fun guid(info: JSONObject): String? {
        if (info.isNull("g")) return null
        return info.optString("g").takeIf { it.isNotBlank() }
    }

    /**
     * The numbers of `measure` as (key, text) rows, in the order a person reads them; the keys are `length`, `perimeter`,
     * `area`, `area_if_closed` and `sector_area` (the caller puts the words to them). Empty when there is nothing.
     */
    fun measureRows(reply: JSONObject, say: Say): List<Pair<String, String>> {
        val units = if (reply.isNull("units")) null else reply.optString("units")
        val rows = ArrayList<Pair<String, String>>()
        for (key in listOf("length", "perimeter", "area", "area_if_closed", "sector_area")) {
            if (!reply.has(key) || reply.isNull(key)) continue
            val v = reply.optDouble(key, Double.NaN)
            if (v.isNaN()) continue
            rows += key to if (key.contains("area")) DrawingUnits.area(v, units, say) else DrawingUnits.length(v, units, say)
        }
        return rows
    }
}
