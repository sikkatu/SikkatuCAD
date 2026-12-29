// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONObject

/**
 * The schedule of the reinforcement (`rebar_schedule`): as lines on the screen, and as the sheets of a table. The columns are
 * those of ГОСТ 21.501-2018 (forms 5 and 6) and ГОСТ Р 21.101-2026 (form 7); every sum of a sheet is a formula.
 */
class SteelSchedule(private val reply: JSONObject, private val say: Say) {
    class Line(val text: String, val heading: Boolean, val guids: List<String> = emptyList())

    private val positions = objects(reply, "positions")
    private val elements = objects(reply, "elements")
    private val cutting = objects(reply, "cutting")
    private val buy: JSONObject = reply.optJSONObject("buy") ?: JSONObject()
    private val kinds = objects(reply, "steel")

    val isEmpty: Boolean get() = kinds.isEmpty()

    /** All positions have their numbers in the model. */
    val numbered: Boolean = reply.optBoolean("numbered")
    /** The lengths of the bars that are sold, in metres, the shorter first. */
    val stock: List<Double> = reply.optJSONArray("stock")?.let { a -> List(a.length()) { a.optDouble(it) } } ?: listOf(reply.optDouble("stock", 11.7))
    private fun sold(): String = stock.joinToString(" / ") { n(it, 2) }
    val spare: Double = reply.optDouble("spare", 5.0)

    private fun s(id: Int, vararg a: Any) = say(id, arrayOf(*a))
    private fun n(x: Double, digits: Int = 0) = AppLanguage.formatNumber(x, digits, minDecimals = 0)
    private fun objects(o: JSONObject, key: String): List<JSONObject> = VersionChanges.objects(o.optJSONArray(key))
    private fun text(o: JSONObject, key: String): String = VersionChanges.text(o, key).orEmpty()

    /** "Ø12 A500C". */
    private fun bar(o: JSONObject, steel: String = "steel") = listOf("Ø" + n(o.optDouble("diameter") * 1000.0, 1), text(o, steel)).filter { it.isNotEmpty() }.joinToString(" ")
    private fun form(p: JSONObject) = BarPosition.FORMS[text(p, "form")]?.let { s(it) }.orEmpty()
    private fun sides(p: JSONObject): List<Double> = p.optJSONArray("sides")?.let { a -> List(a.length()) { a.optDouble(it) } }.orEmpty()

    /** "К1, К2", and how many of them when they are many. */
    private fun names(e: JSONObject): String {
        val all = e.optJSONArray("names")?.let { a -> List(a.length()) { a.optString(it) } }.orEmpty()
        val some = when {
            all.isEmpty() -> VersionChanges.classWord(text(e, "class"), say)
            all.size > 3 -> "${all.first()} … ${all.last()}"
            else -> all.joinToString()
        }
        return some + if (e.optInt("count") > 1) " (${e.optInt("count")})" else ""
    }

    private fun strings(o: JSONObject, key: String): List<String> = o.optJSONArray(key)?.let { a -> List(a.length()) { a.optString(it) } }.orEmpty()

    fun lines(): List<Line> {
        val out = ArrayList<Line>()
        MissingBars.said(reply, say)?.let { out += Line("\u26A0 $it", false) }
        out += Line(s(R.string.st_all, n(positions.size.toDouble()), n(reply.optDouble("count")), n(reply.optDouble("mass"), 1)), true)
        for (p in positions) {
            val shape = sides(p).takeIf { it.size > 1 }?.joinToString(" × ") { n(it) }
            out += Line(
                listOfNotNull(text(p, "mark"), bar(p, "grade"), form(p).ifEmpty { null }, shape).joinToString(" · ") + "\n" +
                    s(R.string.st_position, n(p.optDouble("length") * 1000.0), n(p.optDouble("count")), n(p.optDouble("mass"), 1)),
                false, strings(p, "guids"),
            )
        }
        out += Line(s(R.string.st_elements), true)
        for (e in elements) out += Line("${names(e)}: ${s(R.string.st_kg, n(e.optDouble("mass"), 1))}", false, strings(e, "bars"))
        out += Line(s(R.string.st_cut, sold()), true)
        if (text(reply, "stock_from") == "results") out += Line(s(R.string.st_stock_from), false)
        for (k in cutting) {
            out += Line("${bar(k)}: ${s(R.string.st_cut_row, n(k.optDouble("bars")), n(k.optDouble("waste"), 1))}", false)
            for (p in objects(k, "too_long")) out += Line(s(R.string.st_too_long, text(p, "mark"), n(p.optDouble("count")), n(p.optDouble("length"))), false, positions.filter { it.optString("mark") == text(p, "mark") }.flatMap { strings(it, "guids") })
        }
        out += Line(s(R.string.st_buy, n(spare, 1)), true)
        for (b in objects(buy, "bars")) out += Line("${bar(b)}${if (stock.size > 1) ", ${n(b.optDouble("stock"), 2)} ${s(R.string.scale_unit_m)}" else ""}: ${s(R.string.st_buy_row, n(b.optDouble("count")), n(b.optDouble("length"), 1), n(b.optDouble("mass"), 1))}", false)
        val wire = buy.optJSONObject("wire") ?: JSONObject()
        if (wire.optInt("knots") > 0) out += Line(s(R.string.st_wire, n(wire.optDouble("mass"), 1), n(wire.optDouble("knots"))), false)
        if (buy.optInt("chairs") > 0) out += Line(s(R.string.st_chairs, n(buy.optDouble("chairs"))), false)
        if (buy.optInt("spacers") > 0) out += Line(s(R.string.st_spacers, n(buy.optDouble("spacers"))), false)
        return out
    }

    /** What is another than in the version that was saved. */
    fun changes(): List<Line> {
        val c = reply.optJSONObject("changes") ?: return emptyList()
        val out = ArrayList<Line>()
        for (p in objects(c, "positions")) {
            val (was, now) = p.optJSONObject("was") to p.optJSONObject("now")
            fun of(o: JSONObject) = "${bar(o)}, ${s(R.string.st_length, n(o.optDouble("length") * 1000.0))} × ${n(o.optDouble("count"))}"
            val word = when (text(p, "change")) { "added" -> R.string.st_ch_added; "removed" -> R.string.st_ch_removed; "shape" -> R.string.st_ch_shape; else -> R.string.st_ch_count }
            out += Line(s(R.string.bars_position_of, text(p, "mark")) + " · " + s(word) + "\n" + listOfNotNull(was?.let { of(it) }, now?.let { of(it) }).joinToString(" → "), false)
        }
        for (k in objects(c, "steel")) out += Line("${bar(k)}: ${s(R.string.st_kg, n(k.optDouble("was"), 1))} → ${s(R.string.st_kg, n(k.optDouble("now"), 1))}", true)
        return out
    }

    // ---- the table

    private fun titled(title: String, about: String): MutableList<List<Table.Cell?>> = arrayListOf(listOf(Table.Text(title, Table.Look.TITLE)), listOf(Table.Text(about, Table.Look.NOTE)))
    private fun head(vararg words: String): List<Table.Cell?> = words.map { Table.Text(it, Table.Look.HEAD) }
    private fun word(t: String): Table.Cell? = t.ifEmpty { null }?.let { Table.Text(it) }
    private fun sum(column: Int, rows: IntRange, value: Double, digits: Int): Table.Cell {
        val c = Table.column(column)
        return Table.Number(value, digits, Table.Look.SECTION) { "SUM(${it.range("$c${rows.first}", "$c${rows.last}")})" }
    }
    private val kg get() = s(R.string.takeoff_unit_kg)
    private val mm get() = s(R.string.scale_unit_mm)

    fun sheets(model: String): List<Table.Sheet> = listOf(details(model), steel(model), specification(model), cuts(), purchase())

    /** Form 5, with what a bender needs beside the sketch, which only the drawing has. */
    private fun details(model: String): Table.Sheet {
        val t = titled(s(R.string.st_details), model)
        t += head(s(R.string.st_h_pos), s(R.string.st_h_bar), s(R.string.st_h_form), "${s(R.string.st_h_sides)}, $mm", s(R.string.st_h_angles), "${s(R.string.q_length)}, $mm", s(R.string.takeoff_count), "${s(R.string.st_h_each)}, $kg", "${s(R.string.takeoff_mass)}, $kg")
        val first = t.size + 1
        for (p in positions) {
            val row = t.size + 1
            t += listOf(
                word(text(p, "mark")), word(bar(p, "grade")), word(form(p)), word(sides(p).joinToString(" × ") { n(it) }),
                word(p.optJSONArray("angles")?.let { a -> List(a.length()) { n(a.optDouble(it)) + "°" } }.orEmpty().joinToString()),
                Table.Number(Math.rint(p.optDouble("length") * 1000.0), 0), Table.Number(p.optDouble("count"), 0), Table.Number(p.optDouble("mass_each"), 3),
                // the steel of all of them by the length to cut: pi / 4 d2 l 7850
                Table.Number(p.optDouble("mass"), 1) { "ROUND(PI()/4*${Table.digits(p.optDouble("diameter"))}^2*${it.cell("F$row")}/1000*7850*${it.cell("G$row")}${it.comma}3)" },
            )
        }
        val rows = first..t.size
        t += listOf(Table.Text(s(R.string.st_h_all), Table.Look.SECTION), null, null, null, null, null, sum(6, rows, reply.optDouble("count"), 0), null, sum(8, rows, positions.sumOf { it.optDouble("mass") }, 1))
        return Table.Sheet(s(R.string.st_details), listOf(8, 14, 14, 30, 18, 12, 10, 12, 12), t, 3)
    }

    /** Form 6: the elements down, the diameters across; a line has the mass of one element and how many there are. */
    private fun steel(model: String): Table.Sheet {
        val t = titled("${s(R.string.st_steel)}, $kg", model)
        t += head(s(R.string.st_h_element), s(R.string.takeoff_count), *kinds.map { bar(it) }.toTypedArray(), s(R.string.st_h_one), s(R.string.st_h_all))
        val first = t.size + 1
        val last = 2 + kinds.size
        fun key(o: JSONObject) = text(o, "steel") to Math.rint(o.optDouble("diameter") * 1e4)
        for (e in elements) {
            val row = t.size + 1
            val by = objects(e, "by").associate { key(it) to it.optDouble("mass") }
            t += listOf<Table.Cell?>(word(names(e)), Table.Number(e.optDouble("count"), 0)) + kinds.map { k -> by[key(k)]?.let { Table.Number(it, 1) } } + listOf(
                Table.Number(e.optDouble("mass"), 1) { "SUM(${it.range("C$row", "${Table.column(last - 1)}$row")})" },
                Table.Number(e.optDouble("mass") * e.optDouble("count"), 1) { "${it.cell("B$row")}*${it.cell("${Table.column(last)}$row")}" },
            )
        }
        val rows = first..t.size
        if (elements.isNotEmpty()) {
            t += listOf<Table.Cell?>(Table.Text(s(R.string.st_h_all), Table.Look.SECTION), null) + kinds.mapIndexed { i, _ ->
                val c = Table.column(2 + i)
                val all = elements.sumOf { e -> e.optDouble("count") * (objects(e, "by").firstOrNull { key(it) == key(kinds[i]) }?.optDouble("mass") ?: 0.0) }
                Table.Number(all, 1, Table.Look.SECTION) { "SUMPRODUCT(${it.range("B${rows.first}", "B${rows.last}")}${it.comma}${it.range("$c${rows.first}", "$c${rows.last}")})" }
            } + listOf(null, sum(last + 1, rows, elements.sumOf { it.optDouble("mass") * it.optDouble("count") }, 1))
        }
        return Table.Sheet(s(R.string.st_steel), listOf(34, 8) + kinds.map { 13 } + listOf(12, 12), t, 3)
    }

    /** Form 7: the bars of each element. */
    private fun specification(model: String): Table.Sheet {
        val t = titled(s(R.string.st_spec), model)
        t += head(s(R.string.st_h_pos), s(R.string.st_h_standard), s(R.string.st_h_name), s(R.string.takeoff_count), "${s(R.string.st_h_each)}, $kg", s(R.string.takeoff_note))
        val standards = kinds.associate { text(it, "steel") to text(it, "standard") }
        for (e in elements) {
            t += listOf(Table.Text("", Table.Look.SECTION), null, Table.Text(names(e), Table.Look.SECTION), null, null, Table.Text(strings(e, "storeys").joinToString(), Table.Look.SECTION))
            for (b in objects(e, "positions")) {
                val p = positions.firstOrNull { it.optString("mark") == b.optString("mark") } ?: continue
                t += listOf(
                    word(text(p, "mark")), word(standards[text(p, "grade")].orEmpty()), word("${bar(p, "grade")}, L=${Math.rint(p.optDouble("length") * 1000.0).toLong()}"),
                    Table.Number(b.optDouble("count"), 0), Table.Number(p.optDouble("mass_each"), 2), null,
                )
            }
        }
        return Table.Sheet(s(R.string.st_spec), listOf(8, 24, 34, 8, 14, 26), t, 3)
    }

    private fun cuts(): Table.Sheet {
        val t = titled(s(R.string.st_cut, sold()), s(R.string.st_cut_hint))
        t += head(s(R.string.st_h_bar), s(R.string.st_h_times), "${s(R.string.q_length)}, ${s(R.string.scale_unit_m)}", s(R.string.st_h_how), "${s(R.string.st_h_rest)}, $mm")
        for (k in cutting) {
            t += listOf(Table.Text(bar(k), Table.Look.SECTION), Table.Number(k.optDouble("bars"), 0, Table.Look.SECTION), Table.Text("", Table.Look.SECTION), Table.Text(s(R.string.st_waste, n(k.optDouble("waste"), 1), n(k.optDouble("least"))), Table.Look.SECTION), null)
            for (p in objects(k, "plans")) {
                val pieces = objects(p, "pieces").joinToString(" + ") { x -> (if (x.optInt("count") > 1) "${x.optInt("count")} × " else "") + "${n(x.optDouble("length"))} (${s(R.string.st_h_pos)} ${text(x, "mark")})" }
                t += listOf(null, Table.Number(p.optDouble("times"), 0), Table.Number(p.optDouble("stock", stock.last()), 2), word(pieces), Table.Number(p.optDouble("rest"), 0))
            }
            for (p in objects(k, "too_long")) t += listOf(null, Table.Number(p.optDouble("count"), 0), null, word(s(R.string.st_too_long, text(p, "mark"), n(p.optDouble("count")), n(p.optDouble("length")))), null)
        }
        return Table.Sheet(s(R.string.st_h_cut), listOf(16, 12, 12, 70, 14), t, 3)
    }

    private fun purchase(): Table.Sheet {
        val t = titled(s(R.string.st_buy, n(spare, 1)), s(R.string.st_buy_hint))
        t += head(s(R.string.takeoff_what), s(R.string.st_h_standard), s(R.string.takeoff_count), "${s(R.string.q_length)}, ${s(R.string.scale_unit_m)}", "${s(R.string.takeoff_mass)}, $kg")
        val first = t.size + 1
        for (b in objects(buy, "bars")) {
            val row = t.size + 1
            t += listOf(
                word("${bar(b)}, L=${Math.rint(b.optDouble("stock", stock.last()) * 1000.0).toLong()}"), word(text(b, "standard")), Table.Number(b.optDouble("count"), 0),
                Table.Number(b.optDouble("length"), 1) { "${it.cell("C$row")}*${Table.digits(b.optDouble("stock", stock.last()))}" }, Table.Number(b.optDouble("mass"), 1),
            )
        }
        val rows = first..t.size
        val bars = objects(buy, "bars")
        if (bars.isNotEmpty()) t += listOf(Table.Text(s(R.string.st_h_all), Table.Look.SECTION), null, sum(2, rows, bars.sumOf { it.optDouble("count") }, 0), sum(3, rows, bars.sumOf { it.optDouble("length") }, 1), sum(4, rows, bars.sumOf { it.optDouble("mass") }, 1))
        val wire = buy.optJSONObject("wire") ?: JSONObject()
        t += listOf(word(s(R.string.st_b_wire)), null, null, Table.Number(wire.optDouble("length", 0.0), 1), Table.Number(wire.optDouble("mass", 0.0), 1))
        t += listOf(word(s(R.string.st_b_chairs)), null, Table.Number(buy.optDouble("chairs", 0.0), 0), null, null)
        t += listOf(word(s(R.string.st_b_spacers)), null, Table.Number(buy.optDouble("spacers", 0.0), 0), null, null)
        return Table.Sheet(s(R.string.st_h_buy), listOf(40, 22, 12, 14, 14), t, 3)
    }
}
