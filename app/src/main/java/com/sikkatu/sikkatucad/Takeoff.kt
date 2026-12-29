// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import java.text.DecimalFormat
import java.text.DecimalFormatSymbols
import org.json.JSONArray
import org.json.JSONObject

/**
 * The bill of quantities: the reply of `takeoff` (asked with `elements` and `waste`) as lines for the screen and as the
 * sheets of a table. Plain Kotlin apart from the string ids, so a JVM test runs it with any [Say].
 *
 * [system] gives the words for a kind of system (`SEWAGE`).
 */
class Takeoff(private val reply: JSONObject, private val say: Say, private val system: (String) -> String) {

    /** A line of the list: the heading of a kind or a row of it, what has to be [bought] of it, and the elements it counts. */
    class Line(val text: String, val bought: String?, val heading: Boolean, val guids: List<String>)

    private class Quantity(val key: String, @StringRes val name: Int, val unit: String, val decimals: Int)

    private val metre = say.word(R.string.scale_unit_m)
    private val mm = say.word(R.string.scale_unit_mm)
    private val quantities = listOf(
        Quantity("length", R.string.q_length, metre, 2),
        Quantity("area", R.string.q_area, say(R.string.unit_squared, arrayOf(metre)), 2),
        Quantity("area_gross", R.string.takeoff_area_gross, say(R.string.unit_squared, arrayOf(metre)), 2),
        Quantity("area_plan", R.string.q_area_plan, say(R.string.unit_squared, arrayOf(metre)), 2),
        Quantity("perimeter", R.string.q_perimeter, metre, 2),
        Quantity("volume", R.string.q_volume, say(R.string.unit_cubed, arrayOf(metre)), 3),
        Quantity("mass", R.string.takeoff_mass, say.word(R.string.takeoff_unit_kg), 1),
    )

    private val rows: List<JSONObject> = objects(reply.optJSONArray("rows"))
    private val elements: List<JSONObject> = objects(reply.optJSONArray("elements"))
    private val guids: Map<Int, List<String>> = elements.groupBy({ it.optInt("row") }, { text(it, "guid").orEmpty() }).mapValues { (_, all) -> all.filter { it.isNotEmpty() } }

    val isEmpty: Boolean get() = rows.isEmpty()

    /** The kinds that are bought, by name, with their waste in percent. */
    val waste: List<Triple<String, String, Double>>
        get() = kinds.mapNotNull { (kind, _) -> total(kind).takeIf { has(it, "waste") }?.let { Triple(kind, kindName(kind), it.optDouble("waste")) } }

    /** The rows by kind, in the order of the reply. */
    private val kinds: List<Pair<String, List<IndexedValue<JSONObject>>>> = rows.withIndex().groupBy { it.value.optString("kind") }.toList()

    fun lines(): List<Line> {
        val out = ArrayList<Line>()
        for ((kind, own) in kinds) {
            out += Line("${kindName(kind)}: ${numbers(total(kind))}", bought(total(kind)), true, own.flatMap { guids[it.index].orEmpty() })
            // one row with nothing to tell it by is the heading said again
            if (own.size == 1 && what(own[0].value).isEmpty()) continue
            for ((i, row) in own) {
                val parts = what(row).ifEmpty { listOf(kindName(kind)) } + listOfNotNull(note(row))
                out += Line("${parts.joinToString(" · ")}: ${numbers(row)}", bought(row), false, guids[i].orEmpty())
            }
        }
        // how much steel a cubic metre of concrete holds
        val steel = reply.optJSONObject("steel") ?: return out
        val inside = steel.optJSONObject("in") ?: return out
        out += Line(say.word(R.string.takeoff_per_concrete), null, true, emptyList())
        for (kind in inside.keys()) {
            val of = inside.getJSONObject(kind)
            if (has(of, "per_m3")) out += Line("${kindName(kind)}: ${AppLanguage.formatNumber(of.optDouble("per_m3"), 1)} ${say.word(R.string.takeoff_unit_kg_m3)}", null, false, emptyList())
        }
        return out
    }

    private fun total(kind: String): JSONObject = reply.optJSONObject("totals")?.optJSONObject(kind) ?: JSONObject()

    /** What was measured by kinds with their sums, what has to be bought with the waste, and every element on a sheet of its own. */
    fun sheets(title: String, model: String): List<Table.Sheet> {
        val places = HashMap<Int, Int>()
        val bill = bill(title, model, places)
        return listOfNotNull(bill, purchase(places).takeIf { waste.isNotEmpty() }, steel(), listing())
    }

    /** The first rows of a sheet: its title, and what it is about. */
    private fun titled(title: String, about: String): List<List<Table.Cell?>> = listOf(listOf(Table.Text(title, Table.Look.TITLE)), listOf(Table.Text(about, Table.Look.NOTE)))

    /** [places] gets the line of the sheet that each row stands on. */
    private fun bill(title: String, model: String, places: MutableMap<Int, Int>): Table.Sheet {
        val used = quantities.filter { q -> rows.any { has(it, q.key) } }
        val heads = listOf(R.string.takeoff_what, R.string.ifc_layer_material, R.string.takeoff_size, R.string.takeoff_place).map { say.word(it) } +
            say.word(R.string.takeoff_count) + used.map { head(it) } + say.word(R.string.takeoff_note)
        val table = ArrayList<List<Table.Cell?>>()
        val storey = text(reply, "storey")?.let { "${say.word(R.string.ifc_f_storey)}: $it" }
        table += titled(title, listOfNotNull(model, storey).joinToString(" · "))
        table += heads.map { Table.Text(it, Table.Look.HEAD) }
        for ((kind, own) in kinds) {
            val total = total(kind)
            val section = Table.Look.SECTION
            val under = table.size + 2..table.size + 1 + own.size
            table += listOf<Table.Cell?>(Table.Text(kindName(kind), section), null, null, null, sum(4, under, total.optDouble("count"), 0)) +
                used.mapIndexed { i, q -> if (has(total, q.key)) sum(5 + i, under, total.optDouble(q.key), q.decimals) else null } + null
            for ((i, row) in own) {
                places[i] = table.size + 1
                table += listOf<Table.Cell?>(
                    Table.Text(name(row) ?: kindName(kind)),
                    material(row)?.let { Table.Text(it) },
                    size(row)?.let { Table.Text(it) },
                    place(row)?.let { Table.Text(it) },
                    Table.Number(row.optDouble("count"), 0),
                ) + used.map { number(row, it) } + note(row)?.let { Table.Text(it) }
            }
        }
        return Table.Sheet(title, listOf(38, 26, 16, 18, 10) + used.map { 13 } + 30, table, 3)
    }

    /** The sum of the rows of a kind, which stand under its line. */
    private fun sum(column: Int, rows: IntRange, value: Double, decimals: Int): Table.Cell {
        val c = Table.column(column)
        return Table.Number(value, decimals, Table.Look.SECTION) { "SUM(${it.range("$c${rows.first}", "$c${rows.last}")})" }
    }

    /**
     * What has to be bought: the numbers of the first sheet and the waste. The percent of a kind is a number to change, all
     * the rest are formulas; a row can have a percent of its own typed over its formula.
     */
    private fun purchase(places: Map<Int, Int>): Table.Sheet {
        val count = Quantity("count", R.string.takeoff_count, "", 0)
        val used = (listOf(count) + quantities).filter { q -> rows.any { has(it, "${q.key}_with_waste") } }
        // the columns of the first sheet: four of words, the count, the quantities
        val measured = quantities.filter { q -> rows.any { has(it, q.key) } }
        fun column(q: Quantity) = Table.column(if (q === count) 4 else 5 + measured.indexOf(q))
        val table = ArrayList<List<Table.Cell?>>()
        table += titled(say.word(R.string.takeoff_purchase), say.word(R.string.takeoff_waste_hint))
        table += (listOf(R.string.takeoff_what, R.string.ifc_layer_material, R.string.takeoff_size, R.string.takeoff_waste).map { say.word(it) } + used.map { if (it === count) say.word(it.name) else head(it) })
            .map { Table.Text(it, Table.Look.HEAD) }
        for ((kind, own) in kinds) {
            val total = total(kind)
            if (!has(total, "waste")) continue
            val top = table.size + 1
            table += listOf(Table.Text(kindName(kind), Table.Look.SECTION), null, null, Table.Number(total.optDouble("waste"), Table.AS_IT_IS, Table.Look.INPUT)) +
                used.mapIndexed { i, q -> if (has(total, "${q.key}_with_waste")) sum(4 + i, top + 1..top + own.size, total.optDouble("${q.key}_with_waste"), q.decimals) else null }
            for ((i, row) in own) {
                val here = table.size + 1
                table += listOf<Table.Cell?>(
                    Table.Text(name(row) ?: kindName(kind)),
                    material(row)?.let { Table.Text(it) },
                    size(row)?.let { Table.Text(it) },
                    Table.Number(row.optDouble("waste"), Table.AS_IT_IS) { it.cell("D$top") },
                ) + used.map { q ->
                    if (!has(row, "${q.key}_with_waste")) return@map null
                    Table.Number(row.optDouble("${q.key}_with_waste"), q.decimals) {
                        val more = "${it.cell(0, "${column(q)}${places[i]}")}*(1+${it.cell("D$here")}/100)"
                        // pieces are bought whole; the last binary digit of a product is no piece
                        if (q === count) "ROUNDUP(ROUND($more${it.comma}6)${it.comma}0)" else "ROUND($more${it.comma}3)"
                    }
                }
            }
        }
        return Table.Sheet(say.word(R.string.takeoff_purchase), listOf(38, 26, 16, 10) + used.map { 13 }, table, 3)
    }

    /** The steel by grade and diameter, and how much of it a cubic metre of concrete holds; `null` in a model without bars. */
    private fun steel(): Table.Sheet? {
        val steel = reply.optJSONObject("steel") ?: return null
        val table = ArrayList<List<Table.Cell?>>()
        table += titled(say.word(R.string.takeoff_steel), text(reply, "storey").orEmpty())
        val kg = say.word(R.string.takeoff_unit_kg)
        val heads = listOf(say.word(R.string.takeoff_steel_grade), say.word(R.string.takeoff_diameter), say.word(R.string.takeoff_bars), "${say.word(R.string.q_length)}, $metre", "${say.word(R.string.takeoff_mass)}, $kg")
        table += heads.map { Table.Text(it, Table.Look.HEAD) }
        val rows = objects(steel.optJSONArray("rows"))
        val under = table.size + 2..table.size + 1 + rows.size
        table += listOf(Table.Text(say.word(R.string.takeoff_k_rebar), Table.Look.SECTION), null, sum(2, under, rows.sumOf { it.optDouble("count") }, 0), null, sum(4, under, steel.optDouble("mass"), 1))
        for (row in rows) {
            table += listOf(text(row, "steel")?.let { Table.Text(it) }, Table.Number(row.optDouble("diameter") * 1000.0, Table.AS_IT_IS), Table.Number(row.optDouble("count"), 0),
                Table.Number(row.optDouble("length"), 2), Table.Number(row.optDouble("mass"), 1))
        }
        val inside = steel.optJSONObject("in")
        if (inside != null) {
            table += listOf<Table.Cell?>(null)
            table += listOf(say.word(R.string.takeoff_per_concrete), "", say.word(R.string.takeoff_concrete), "${say.word(R.string.takeoff_mass)}, $kg", say.word(R.string.takeoff_unit_kg_m3)).map { Table.Text(it, Table.Look.HEAD) }
            for (kind in inside.keys()) {
                val of = inside.getJSONObject(kind)
                val here = table.size + 1
                val each = if (has(of, "per_m3")) Table.Number(of.optDouble("per_m3"), 1) { "${it.cell("D$here")}/${it.cell("C$here")}" } else null
                table += listOf(Table.Text(kindName(kind)), null, Table.Number(of.optDouble("volume"), 3), Table.Number(of.optDouble("mass"), 1), each)
            }
        }
        return Table.Sheet(say.word(R.string.takeoff_steel), listOf(30, 14, 14, 14, 14), table, 3)
    }

    private fun listing(): Table.Sheet {
        val used = quantities.filter { q -> elements.any { has(it, q.key) } }
        val heads = listOf(R.string.takeoff_kind, R.string.takeoff_mark, R.string.takeoff_what, R.string.ifc_layer_material, R.string.takeoff_size, R.string.ifc_f_storey)
            .map { say.word(it) } + used.map { head(it) } + "GlobalId"
        val table = ArrayList<List<Table.Cell?>>()
        table += heads.map { Table.Text(it, Table.Look.HEAD) }
        for (e in elements) {
            val row = rows.getOrNull(e.optInt("row")) ?: continue
            table += listOf(
                kindName(row.optString("kind")), text(e, "name"), text(row, "type") ?: name(row), material(row), size(row), text(e, "storey"),
            ).map { t -> t?.let { Table.Text(it) } } + used.map { number(e, it) } + text(e, "guid")?.let { Table.Text(it) }
        }
        return Table.Sheet(say.word(R.string.takeoff_elements), listOf(20, 26, 34, 24, 16, 16) + used.map { 13 } + 26, table, 1, filter = true)
    }

    private fun head(q: Quantity) = "${say.word(q.name)}, ${q.unit}"

    private fun number(of: JSONObject, q: Quantity): Table.Cell? = if (has(of, q.key)) Table.Number(of.optDouble(q.key), q.decimals) else null

    /** What tells a row from the others of its kind. */
    private fun what(row: JSONObject): List<String> {
        val name = name(row)
        // the type of a wall is often its material and its thickness written out
        val material = material(row)?.takeIf { name == null || it !in name }
        return listOfNotNull(text(row, "mark"), name, material, size(row)?.let { "$it $mm" }, place(row))
    }

    /** What a thing is made of; of a bar it is its steel. */
    private fun material(row: JSONObject): String? = text(row, "material") ?: text(row, "steel")

    private fun name(row: JSONObject): String? = text(row, "of")?.let { kindName(it) } ?: text(row, "name") ?: text(row, "type") ?: text(row, "class")?.let { if (it == "IfcReinforcingMesh") say.word(R.string.takeoff_mesh) else it }

    /** The size in whole millimetres: a thickness, a section or the width and the height. */
    private fun size(row: JSONObject): String? {
        // 1200 and not 1,200: a size is read as one word
        val plain = DecimalFormat("0.#", DecimalFormatSymbols.getInstance(AppLanguage.currentLocale))
        fun mm(key: String): String? = if (has(row, key)) plain.format(row.optDouble(key) * 1000.0) else null
        val sides = listOfNotNull(mm("width"), mm("height"))
        val round = mm("diameter")?.let { "⌀$it" }
        // a mesh: the diameters and the steps along it and across it
        if (has(row, "step")) return "$round/⌀${mm("diameter_across")}, ${mm("step")} × ${mm("step_across")}"
        if (round != null && has(row, "bar_length")) return "$round × ${mm("bar_length")}"
        return round ?: sides.takeIf { it.size == 2 }?.joinToString(" × ") ?: mm("thickness")
    }

    /** Outside or inside, and the system of a run. */
    private fun place(row: JSONObject): String? = listOfNotNull(
        if (row.has("external")) say.word(if (row.optBoolean("external")) R.string.takeoff_external else R.string.takeoff_internal) else null,
        text(row, "system")?.let(system),
    ).takeIf { it.isNotEmpty() }?.joinToString(" · ")

    /** What the numbers of a row leave out. */
    private fun note(row: JSONObject): String? = listOf("unmeasured" to R.string.takeoff_unmeasured, "not_cut" to R.string.takeoff_not_cut, "differ" to R.string.takeoff_differ)
        .filter { row.optInt(it.first) > 0 }.joinToString("; ") { say(it.second, arrayOf(row.optInt(it.first))) }.ifEmpty { null }

    /** "with 5 % waste: 371.98 m²", or nothing where none is added. */
    private fun bought(of: JSONObject): String? {
        if (!has(of, "waste") || of.optDouble("waste") <= 0.0) return null
        val pieces = if (has(of, "count_with_waste")) listOf(say(R.string.takeoff_pieces, arrayOf(of.optInt("count_with_waste")))) else emptyList()
        val sums = quantities.filter { has(of, "${it.key}_with_waste") }.map { "${AppLanguage.formatNumber(of.optDouble("${it.key}_with_waste"), it.decimals)} ${it.unit}" }
        if (pieces.isEmpty() && sums.isEmpty()) return null
        return say(R.string.takeoff_with_waste, arrayOf(AppLanguage.formatNumber(of.optDouble("waste"), 2, minDecimals = 0), (pieces + sums).joinToString(", ")))
    }

    /** The count and the sums in words; the area with the openings left in is for the table. */
    private fun numbers(of: JSONObject): String {
        val sums = quantities.filter { it.key != "area_gross" && it.key != "area_plan" && it.key != "perimeter" && has(of, it.key) }
        return (listOf(say(R.string.takeoff_pieces, arrayOf(of.optInt("count")))) + sums.map { "${AppLanguage.formatNumber(of.optDouble(it.key), it.decimals)} ${it.unit}" })
            .joinToString(", ")
    }

    private fun kindName(kind: String): String = kind(kind, say)

    private fun has(of: JSONObject, key: String): Boolean = of.has(key) && !of.isNull(key) && of.optDouble(key).isFinite()

    private fun text(of: JSONObject, key: String): String? = if (of.isNull(key)) null else of.optString(key).trim().ifEmpty { null }

    companion object {
        private fun objects(all: JSONArray?): List<JSONObject> = List(all?.length() ?: 0) { all!!.getJSONObject(it) }

        /** The names of the kinds of elements. */
        fun kind(kind: String, say: Say): String = KINDS[kind]?.let { say.word(it) } ?: kind

        val KINDS: Map<String, Int> = mapOf(
            "wall" to R.string.takeoff_k_wall,
            "slab" to R.string.takeoff_k_slab,
            "roof" to R.string.takeoff_k_roof,
            "covering" to R.string.takeoff_k_covering,
            "window" to R.string.takeoff_k_window,
            "door" to R.string.takeoff_k_door,
            "column" to R.string.takeoff_k_column,
            "beam" to R.string.takeoff_k_beam,
            "member" to R.string.takeoff_k_member,
            "plate" to R.string.takeoff_k_plate,
            "pile" to R.string.takeoff_k_pile,
            "footing" to R.string.takeoff_k_footing,
            "stair" to R.string.takeoff_k_stair,
            "rebar" to R.string.takeoff_k_rebar,
            "formwork" to R.string.takeoff_k_formwork,
            "fixing" to R.string.takeoff_k_fixing,
            // of formwork: what the bill of the elements has among the slabs and the foundations
            "raft" to R.string.takeoff_k_raft,
            "grade" to R.string.takeoff_k_grade,
            "railing" to R.string.takeoff_k_railing,
            "pipe" to R.string.takeoff_k_pipe,
            "duct" to R.string.takeoff_k_duct,
            "cable" to R.string.takeoff_k_cable,
            "run" to R.string.takeoff_k_run,
            "fitting" to R.string.takeoff_k_fitting,
            "equipment" to R.string.takeoff_k_equipment,
            "furniture" to R.string.takeoff_k_furniture,
            "other" to R.string.takeoff_k_other,
            "space" to R.string.ifc_spaces,
        )
    }
}
