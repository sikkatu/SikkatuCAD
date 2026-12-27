// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import kotlin.math.abs
import org.json.JSONArray
import org.json.JSONObject

/**
 * The reply of `compare` as a person reads it: every edit with its name, what is different, and what followed from it.
 * Plain Kotlin apart from the string ids, so a JVM test runs it with any [Say].
 */
class VersionChanges(reply: JSONObject, private val say: Say) {

    enum class Kind(val key: String, val sign: String, @StringRes val word: Int) {
        ADDED("added", "+", R.string.cmp_t_added),
        REMOVED("removed", "−", R.string.cmp_t_removed),
        CHANGED("changed", "≠", R.string.cmp_t_changed),
    }

    /**
     * An object of the two versions: its number (`GlobalId` or handle) in the newer one, for one that is gone in the older
     * one; [was] is the number it had, when that was another. [body]: it is somewhere else or has another shape.
     */
    class Thing(val kind: Kind, val key: String, val was: String, val room: Boolean, val body: Boolean)

    /** What is said of one object: [title] names it, [words] tell the difference, [number] is its `GlobalId` or handle. */
    class Said(val kind: Kind, val title: String, val words: List<String>, val number: String?)

    /**
     * One edit. [after] is what followed from it, in short; [others] tells it object by object. [things] are all objects of
     * it, the one that names it first. [box] is where it is: x, y, z of both corners for a model, x and y for a drawing.
     */
    class Change(val said: Said, val after: String?, val others: List<Said>, val things: List<Thing>, val box: DoubleArray?, val sheet: String?) {
        val kind: Kind get() = said.kind
    }

    val isModel: Boolean = reply.optString("format") == "ifc"
    private val units: String? = text(reply, "units")
    private val totals = reply.optJSONObject("totals") ?: JSONObject()
    val changes: List<Change> = objects(reply.optJSONArray("changes")).map { change(it) }

    fun count(kind: Kind): Int = totals.optInt(kind.key)

    /**
     * The list as a table: a line for each edit, numbered as it stands in the list, and under it one for every object that
     * followed from it. [versions] says what was compared with what.
     */
    fun sheets(title: String, versions: String): List<Table.Sheet> {
        val heads = listOf(R.string.cmp_t_edit, R.string.cmp_t_kind, R.string.takeoff_what, R.string.cmp_t_what, if (isModel) R.string.ui_guid else R.string.ui_handle)
        val table = ArrayList<List<Table.Cell?>>()
        table += listOf(Table.Text(title, Table.Look.TITLE))
        table += listOf(Table.Text(versions, Table.Look.NOTE))
        table += heads.map { Table.Text(say.word(it), Table.Look.HEAD) }
        for ((i, c) in changes.withIndex()) {
            val sheet = c.sheet?.let { " · " + say(R.string.cmp_sheet, arrayOf(it)) }.orEmpty()
            for ((said, look) in listOf(c.said to Table.Look.SECTION) + c.others.map { it to Table.Look.PLAIN }) {
                fun cell(text: String?) = text?.ifEmpty { null }?.let { Table.Text(it, look) }
                table += listOf(Table.Number(i + 1.0, 0, look), cell(say.word(said.kind.word)), cell(said.title + sheet), cell(said.words.joinToString("; ")), cell(said.number))
            }
        }
        return listOf(Table.Sheet(title, listOf(9, 13, 44, 64, 26), table, 3, filter = true))
    }

    private fun change(c: JSONObject): Change {
        val under = objects(c.optJSONArray("with"))
        // bars are told by the concrete that they lie in: so many before, so many now
        val all = (listOf(c) + under + objects(c.optJSONArray("bars"))).mapNotNull { thing(it) }
        val box = c.optJSONArray("box")?.let { b -> (0 until b.length()).flatMap { i -> numbers(b.optJSONArray(i)) }.toDoubleArray() }
        val after = under.takeIf { it.isNotEmpty() && c.has(if (isModel) "guid" else "h") }?.groupingBy { groupOf(it) }?.eachCount()
            ?.entries?.sortedByDescending { it.value }?.joinToString(", ") { (name, n) -> "$name $n" }
        return Change(said(c), after?.let { say(R.string.cmp_with, arrayOf(it)) }, under.map { said(it, text(c, "storey")) }, all, box, text(c, "layout"))
    }

    private fun thing(c: JSONObject): Thing? {
        val key = text(c, if (isModel) "guid" else "h") ?: return null
        val body = objects(c.optJSONArray("what")).any { it.optString("field") in BODY }
        return Thing(kindOf(c), key, text(c, if (isModel) "old_guid" else "old_h") ?: key, c.optString("class") == "IfcSpace", body)
    }

    private fun kindOf(c: JSONObject): Kind = Kind.entries.firstOrNull { it.key == c.optString("kind") } ?: Kind.CHANGED

    /** [beside]: the storey that is named already. */
    private fun said(c: JSONObject, beside: String? = null): Said =
        Said(kindOf(c), titleOf(c, beside), objects(c.optJSONArray("what")).map { words(it, c) }, text(c, if (isModel) "guid" else "h") ?: text(c, "host"))

    // ---- names

    /** What many objects of a kind are called: "Walls", "Line". */
    private fun groupOf(c: JSONObject): String = if (isModel) classWord(c.optString("class"), say) else ObjectText.typeName(c.optString("type"), say)

    private fun titleOf(c: JSONObject, beside: String?): String {
        val name = text(c, "name")
        if (isModel) return listOfNotNull(classWord(c.optString("class"), say) + (name?.let { ": $it" } ?: ""), text(c, "storey")?.takeIf { it != beside }).joinToString(" · ")
        return when (val type = c.optString("type")) {
            "" -> say.word(R.string.cmp_place)
            "LAYER" -> say.word(R.string.ed_f_layer) + ": " + name.orEmpty()
            "LAYOUT" -> say(R.string.cmp_sheet, arrayOf(name.orEmpty()))
            "DRAWING" -> say.word(R.string.cmp_drawing)
            else -> {
                val own = text(c, "text")?.replace('\n', ' ')?.let { if (it.length > TITLE) it.take(TITLE) + "…" else it }?.let { "«$it»" }
                listOfNotNull(ObjectText.typeName(type, say), own ?: text(c, "block")).joinToString(" ") + " · " + text(c, "layer").orEmpty()
            }
        }
    }

    // ---- differences

    private fun words(w: JSONObject, of: JSONObject): String {
        val field = w.optString("field")
        val (old, new) = w.opt("old") to w.opt("new")
        fun pair(name: String, show: (Any?) -> String): String = "$name: ${show(old)} → ${show(new)}"
        return when (field) {
            "moved" -> {
                val by = numbers(w.optJSONArray("by"))
                val ways = by.mapIndexedNotNull { i, x -> if (x == 0.0) null else "${"XYZ"[i]} ${if (x < 0) "−" else "+"}${bare(abs(x))}" }
                say(R.string.cmp_moved, arrayOf(length(w.optDouble("distance")))) + ways.joinToString(", ", " (", ")")
            }
            "turned" -> say(R.string.cmp_turned, arrayOf(DrawingUnits.number(w.optDouble("degrees"), 2)))
            "shape" -> say.word(R.string.cmp_shape)
            "bars" -> "Ø${AppLanguage.formatNumber(w.optDouble("diameter") * 1000.0, 1, minDecimals = 0)}: ${w.optInt("old")} → ${w.optInt("new")}"
            "bars_changed" -> say(R.string.bars_c_changed, arrayOf(w.optInt("count")))
            "redrawn" -> say(R.string.cmp_redrawn, arrayOf(w.optInt("removed"), w.optInt("added")))
            "view" -> say.word(R.string.cmp_view)
            "length", "width", "thickness", "height", "radius" -> pair(say.word(SIZES.getValue(field))) { v -> (v as? Number)?.let { length(it.toDouble()) } ?: NOTHING }
            "attribute", "property", "quantity" -> {
                val name = text(w, "name").orEmpty()
                if (field == "quantity" && of.optString("class") == "IfcSpace" && name.contains("Area")) {
                    pair(say.word(R.string.q_area)) { v -> (v as? Number)?.let { DrawingUnits.area(it.toDouble(), "Meters", say) } ?: NOTHING }
                } else {
                    pair(name) { plain(it) }
                }
            }
            "color" -> pair(say.word(R.string.ed_prop_color)) { v -> (v as? Number)?.let { "#%06X".format(it.toInt() and 0xFFFFFF) } ?: ObjectText.color(v, say) }
            "linetype", "ltype" -> pair(say.word(R.string.ed_prop_linetype)) { v -> ObjectText.linetype(plain(v), say) }
            "lineweight" -> pair(say.word(R.string.ed_prop_lineweight)) { v ->
                (v as? Number)?.let { DrawingUnits.number(it.toDouble(), 2) + " " + say.word(R.string.scale_unit_mm) } ?: ObjectText.linetype(plain(v), say)
            }
            "scale" -> pair(say.word(R.string.dr_f_scale)) { v -> (v as? Number)?.let { DrawingEditor.scaleText(it.toDouble()) } ?: NOTHING }
            "text" -> pair(say.word(R.string.ed_f_text)) { v -> "«${plain(v).replace('\n', ' ')}»" }
            "units" -> pair(say.word(R.string.cmp_units)) { v -> DrawingUnits.sign(v as? String)?.let { say.word(it) } ?: NOTHING }
            else -> pair(FIELDS[field]?.let { say.word(it) } ?: field) { plain(it) }
        }
    }

    /** A length with its unit: millimetres for a model, what the drawing counts in for a drawing. */
    private fun length(v: Double): String = if (isModel) "${bare(v)} ${say.word(R.string.scale_unit_mm)}" else DrawingUnits.length(v, units, say)

    private fun bare(v: Double): String = if (isModel) DrawingUnits.number(v * 1000.0, 1) else DrawingUnits.number(v)

    private fun plain(v: Any?): String = when (v) {
        null, JSONObject.NULL -> NOTHING
        is JSONArray -> (0 until v.length()).joinToString(", ") { plain(v.opt(it)) }
        is Boolean -> say.word(if (v) R.string.cmp_yes else R.string.cmp_no)
        is Number -> DrawingUnits.number(v.toDouble(), 4)
        else -> v.toString().ifBlank { NOTHING }
    }

    companion object {
        private const val NOTHING = "—"

        /** So much of a text names its object. */
        private const val TITLE = 40

        /** The differences that a picture shows as another place or shape. */
        private val BODY = setOf("moved", "turned", "length", "width", "thickness", "height", "radius", "shape", "block")

        private val SIZES = mapOf(
            "length" to R.string.q_length,
            "width" to R.string.ed_f_width,
            "thickness" to R.string.q_thickness,
            "height" to R.string.ed_f_height,
            "radius" to R.string.ed_f_radius,
        )

        private val FIELDS: Map<String, Int> = mapOf(
            "class" to R.string.prop_class,
            "type" to R.string.prop_type,
            "material" to R.string.ifc_layer_material,
            "storey" to R.string.prop_storey,
            "layer" to R.string.ed_f_layer,
            "block" to R.string.dr_f_block,
            "linetype_scale" to R.string.cmp_linetype_scale,
            "off" to R.string.cmp_off,
            "frozen" to R.string.cmp_frozen,
        )

        @StringRes private val WALL = R.string.takeoff_k_wall
        private val CLASSES: Map<String, Int> = mapOf(
            "IfcWall" to WALL, "IfcCurtainWall" to WALL,
            "IfcSlab" to R.string.takeoff_k_slab, "IfcRoof" to R.string.takeoff_k_roof, "IfcCovering" to R.string.takeoff_k_covering,
            "IfcWindow" to R.string.takeoff_k_window, "IfcDoor" to R.string.takeoff_k_door,
            "IfcColumn" to R.string.takeoff_k_column, "IfcBeam" to R.string.takeoff_k_beam, "IfcMember" to R.string.takeoff_k_member,
            "IfcPlate" to R.string.takeoff_k_plate, "IfcPile" to R.string.takeoff_k_pile, "IfcFooting" to R.string.takeoff_k_footing,
            "IfcStair" to R.string.takeoff_k_stair, "IfcStairFlight" to R.string.takeoff_k_stair, "IfcRamp" to R.string.takeoff_k_stair,
            "IfcRailing" to R.string.takeoff_k_railing,
            "IfcReinforcingBar" to R.string.takeoff_k_rebar, "IfcReinforcingMesh" to R.string.takeoff_k_rebar,
            "IfcPipeSegment" to R.string.takeoff_k_pipe, "IfcDuctSegment" to R.string.takeoff_k_duct,
            "IfcCableCarrierSegment" to R.string.takeoff_k_cable, "IfcCableSegment" to R.string.takeoff_k_cable,
            "IfcFlowSegment" to R.string.takeoff_k_run, "IfcFlowFitting" to R.string.takeoff_k_fitting,
            "IfcPipeFitting" to R.string.takeoff_k_fitting, "IfcDuctFitting" to R.string.takeoff_k_fitting,
            "IfcFurnishingElement" to R.string.takeoff_k_furniture, "IfcFurniture" to R.string.takeoff_k_furniture,
            "IfcOpeningElement" to R.string.q_openings, "IfcSpace" to R.string.ifc_spaces, "IfcBuildingStorey" to R.string.ifc_f_storeys,
            "IfcVirtualElement" to R.string.pour_joints,
        )

        /** What elements of a class are called: "Walls"; a class without a word of its own keeps its name. */
        fun classWord(cls: String, say: Say): String = CLASSES[cls.removeSuffix("StandardCase")]?.let { say.word(it) } ?: cls.removePrefix("Ifc")

        fun text(o: JSONObject, key: String): String? = if (o.isNull(key)) null else o.optString(key).ifBlank { null }

        fun objects(a: JSONArray?): List<JSONObject> = (0 until (a?.length() ?: 0)).mapNotNull { a!!.optJSONObject(it) }

        fun strings(a: JSONArray?): List<String> = (0 until (a?.length() ?: 0)).map { a!!.optString(it) }

        private fun numbers(a: JSONArray?): List<Double> = (0 until (a?.length() ?: 0)).map { a!!.optDouble(it, 0.0) }
    }
}
