// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import com.sikkatu.sikkatucad.VersionChanges.Companion.objects
import com.sikkatu.sikkatucad.VersionChanges.Companion.text
import org.json.JSONArray
import org.json.JSONObject

/** What the screen of the results shows: goes to the core as the request, and is kept while the screen is away. */
data class ResultsLook(
    val mode: Mode = Mode.USED,
    val force: Force = Force.MOMENT,
    val moment: Moment = Moment.X,
    /** The mistake that the picture is of; `all`: the worst of each part. */
    val mistake: String = ANY,
    val kind: Kind = Kind.BEAM,
    /** Of the slabs at worst: where the top is stretched, not the bottom. */
    val top: Boolean = false,
    /** The id of the combination or of the load case that the house moves under; null: the heaviest of what acts long. */
    val shapeBy: String? = null,
    /** The same for the forces of the bars and the moments of the slabs; null: at worst for strength. */
    val forcesBy: String? = null,
    /** The key of a part of the house; null: all of it. */
    val part: String? = null,
    /** So many times larger the movements are drawn; null: as fits the house. */
    val times: Double? = null,
    /** So high is the largest diagram, metres. */
    val high: Double = HIGH,
    val walls: Boolean = false,
    override val labels: Boolean = true,
    /** Kilonewtons instead of tonnes. */
    val newtons: Boolean = false,
) : HouseLook {
    override val drawn get() = copy(labels = true)

    enum class Mode(val key: String, @StringRes val word: Int) {
        USED("used", R.string.results_m_used), SHAPE("shape", R.string.results_m_shape), BARS("bars", R.string.results_m_bars), SLABS("slabs", R.string.results_m_slabs), MISTAKES("mistakes", R.string.results_m_mistakes);

        /** What it shows acts under a combination of the loads. */
        val byForces: Boolean get() = this == SHAPE || this == BARS || this == SLABS
    }

    enum class Force(val key: String, @StringRes val word: Int) {
        MOMENT("moment", R.string.results_f_moment), SHEAR("shear", R.string.results_f_shear), AXIAL("axial", R.string.results_f_axial), TWIST("twist", R.string.results_f_twist)
    }

    enum class Moment(val key: String, @StringRes val word: Int) {
        X("moment_x", R.string.results_f_x), Y("moment_y", R.string.results_f_y), XY("moment_xy", R.string.results_f_twist)
    }

    enum class Kind(val key: String, @StringRes val word: Int) {
        ALL("all", R.string.results_k_all), BEAM("beam", R.string.loads_k_beam), COLUMN("column", R.string.loads_k_column)
    }

    /** The combination or the load case of the picture. */
    val by: String? get() = if (mode == Mode.SHAPE) shapeBy else forcesBy

    fun by(id: String?): ResultsLook = if (mode == Mode.SHAPE) copy(shapeBy = id) else copy(forcesBy = id)

    /** The fields of `results` of the core, for the [cases] that the file has. */
    fun into(o: JSONObject, cases: List<HouseResults.Case>): JSONObject {
        o.put("mode", mode.key).put("walls", walls).put("unit", if (newtons) "kN" else "t")
        part?.let { o.put("storey", it) }
        if (mode == Mode.BARS) o.put("what", force.key).put("kind", kind.key).put("high", high)
        if (mode == Mode.SLABS) o.put("what", moment.key).put("side", if (top) "top" else "bottom")
        if (mode == Mode.MISTAKES) o.put("what", mistake)
        if (mode == Mode.SHAPE) times?.let { o.put("times", it) }
        if (mode.byForces) by?.let { id -> if (cases.any { it.id == id }) o.put("cases", JSONArray(listOf(id))) else o.put("combination", id) }
        return o
    }

    override fun encode(): String = JSONObject().put("mode", mode.key).put("force", force.key).put("moment", moment.key).put("mistake", mistake).put("kind", kind.key).put("top", top)
        .put("shape_by", shapeBy).put("forces_by", forcesBy).put("part", part).put("times", times).put("high", high)
        .put("walls", walls).put("labels", labels).put("newtons", newtons).toString()

    companion object {
        const val HIGH = 1.25
        const val ANY = "all"

        fun decode(text: String?): ResultsLook = runCatching {
            val o = JSONObject(text ?: return ResultsLook())
            ResultsLook(
                Mode.entries.first { it.key == o.getString("mode") }, Force.entries.first { it.key == o.getString("force") }, Moment.entries.first { it.key == o.getString("moment") }, o.optString("mistake", ANY),
                Kind.entries.first { it.key == o.getString("kind") }, o.optBoolean("top"), text(o, "shape_by"), text(o, "forces_by"), text(o, "part"),
                if (o.isNull("times")) null else o.getDouble("times"), o.optDouble("high", HIGH), o.optBoolean("walls"), o.optBoolean("labels", true), o.optBoolean("newtons"),
            )
        }.getOrDefault(ResultsLook())

        /**
         * What a program asks for with `show` (`{"mode": "bars", "what": "moment", "kind": "beam", "storey": "Level 2"}`), with
         * the names that [house] knows; what it does not know is left out.
         */
        fun asked(o: JSONObject, house: HouseResults): ResultsLook {
            val what = o.optString("what")
            val alone = o.optJSONArray("cases")?.takeIf { it.length() == 1 }?.optString(0)
            val by = (text(o, "combination") ?: alone)?.takeIf { id -> house.combinations.any { it.id == id } || house.cases.any { it.id == id } }
            val part = text(o, "storey")?.let { w -> house.parts.firstOrNull { it.key == w || it.name.equals(w, ignoreCase = true) } }
            return ResultsLook(
                Mode.entries.firstOrNull { it.key == o.optString("mode") } ?: Mode.USED, Force.entries.firstOrNull { it.key == what } ?: Force.MOMENT, Moment.entries.firstOrNull { it.key == what } ?: Moment.X, house.kinds.firstOrNull { it.first == what }?.first ?: ANY,
                Kind.entries.firstOrNull { it.key == o.optString("kind") } ?: Kind.ALL, o.optString("side") == "top", part = part?.key,
                times = if (o.isNull("times")) null else o.optDouble("times"), high = o.optDouble("high", HIGH), walls = o.optBoolean("walls"), newtons = o.optString("unit") == "kN",
            ).by(by)
        }
    }
}

private fun Say.tell(@StringRes id: Int, vararg args: Any): String = invoke(id, arrayOf(*args))

/** Moments and movements beside the forces of [LoadsWords], in the words of a builder or in those of an engineer. */
class ResultsWords(private val say: Say, private val newtons: Boolean) {
    private val forces = LoadsWords(say, newtons)

    fun force(kn: Double): String = forces.mass(kn)

    fun share(x: Double): String = forces.share(x)

    fun number(x: Double, decimals: Int): String = forces.number(x, decimals)

    fun bend(v: Double): String =
        if (newtons) say.tell(R.string.results_u_kn_m, number(v, if (Math.abs(v) < 10) 1 else 0)) else say.tell(R.string.results_u_t_m, number(v / LoadsWords.G, if (Math.abs(v) < LoadsWords.G) 2 else 1))

    fun strip(v: Double): String =
        if (newtons) say.tell(R.string.results_u_kn_m_m, number(v, 1)) else say.tell(R.string.results_u_kg_m_m, number(v / LoadsWords.G * 1000, 0))

    fun mm(v: Double): String = say.tell(R.string.results_u_mm, number(v, 1))

    /** The number of a check, in a unit that may be one of those to come. */
    fun amount(v: Double, unit: String): String = when (unit) {
        "kN" -> force(v)
        "mm" -> mm(v)
        "kN·m" -> bend(v)
        "kN·m/m" -> strip(v)
        else -> "${number(v, 2)} $unit".trim()
    }

    /** A force of a bar or a moment of a slab, by what it is. */
    fun of(what: String): (Double) -> String = when (what) {
        "moment", "twist" -> ::bend
        "shear", "axial" -> ::force
        else -> ::strip
    }
}

/** What the core says of the file of results beside a model (`results` without a mode): what there is, and what is wrong with it. */
class HouseResults(o: JSONObject) : HouseFile {
    class Case(val id: String, val name: String)

    /** A part of the house to look at alone; [name] is that of a storey. */
    class Place(val key: String, val name: String?, val bars: Int, val slabs: Int)

    /** A number of a part and its limit: [part] has its class, name and axes. */
    class Check(val part: JSONObject) {
        val guid: String = part.optString("guid")
        val what: String = part.optString("what")
        val name: String = part.optString("check")
        val value: Double = part.optDouble("value", 0.0)
        val limit: Double = part.optDouble("limit", 0.0)
        val unit: String = part.optString("unit")
        val share: Double = part.optDouble("share", 0.0)
        val combination: String? = text(part, "combination")
        val span: Double? = if (part.isNull("span_mm")) null else part.optDouble("span_mm")
    }

    /** What is left of a part after the worst mistake that may be made in it, with the sentence of the core. */
    class Mistake(val part: JSONObject) {
        val guid: String = part.optString("guid")
        val carries: Double = part.optDouble("carries", 0.0)
        val text: String = part.optString("text")
    }

    /** A sentence on what the calculation shows; [on]: the part that it is about, [bad]: something is not right there. */
    class Said(val text: String, val on: String?, val bad: Boolean)

    override val file: String = o.optString("file")

    /** `same`: the model is the one that these results are of; `changed`: it was edited since; `other`: it is another. */
    val model: String = o.optString("model")
    val missing: Int = o.optJSONArray("missing")?.length() ?: 0

    /** What the calculation shows, as the file has it: the most important first. */
    val summary: List<Said> = objects(o.optJSONArray("summary")).map { Said(it.optString("text"), text(it, "on"), it.optBoolean("bad")) }

    /** What these numbers do not say, as the file has it. */
    val notes: List<String> = o.optJSONArray("notes").let { a -> (0 until (a?.length() ?: 0)).map { a!!.optString(it) } }
    val cases: List<Case> = objects(o.optJSONArray("cases")).map { Case(it.optString("id"), it.optString("name")) }
    val combinations: List<Case> = objects(o.optJSONArray("combinations")).map { Case(it.optString("id"), text(it, "name") ?: it.optString("id")) }

    /** The combination that the house moves under when none is chosen. */
    val shapeBy: String? = text(o, "shape_by")

    /** The nearest to its limit first. */
    val checks: List<Check> = objects(o.optJSONArray("checks")).map { Check(it) }
    val elements: Int = o.optInt("elements")

    /** The most delicate part first; empty where the file does not say it. */
    val mistakes: List<Mistake> = objects(o.optJSONObject("design")?.optJSONArray("mistakes")).map { Mistake(it) }

    /** The mistakes that the file reckons with, each with its words. */
    val kinds: List<Pair<String, String>> = objects(o.optJSONObject("design")?.optJSONArray("kinds")).map { it.optString("what") to it.optString("name").replaceFirstChar { c -> c.uppercaseChar() } }

    /** What a picture can show of this file. */
    val modes: List<ResultsLook.Mode> get() = ResultsLook.Mode.entries.filter { it != ResultsLook.Mode.MISTAKES || mistakes.isNotEmpty() }
    val unchecked: Int = o.optInt("unchecked")
    val parts: List<Place> = objects(o.optJSONArray("parts")).map { Place(it.optString("key"), text(it, "name"), it.optInt("bars"), it.optInt("slabs")) }
    private val what: Set<String> = o.optJSONArray("what").let { a -> (0 until (a?.length() ?: 0)).map { a!!.optString(it) }.toSet() }
    val forces: List<ResultsLook.Force> = ResultsLook.Force.entries.filter { it.key in what }
    val moments: List<ResultsLook.Moment> = ResultsLook.Moment.entries.filter { it.key in what }

    /** The parts of the house that a picture of [mode] has something in. */
    fun parts(mode: ResultsLook.Mode): List<Place> = parts.filter {
        when (mode) {
            ResultsLook.Mode.BARS -> it.bars > 0
            ResultsLook.Mode.SLABS -> it.slabs > 0
            else -> true
        }
    }

    /**
     * What everybody wants to know first: how much of their limit the piles have used, then the sags, and what else there is.
     * [short]: without the sags, where the sentences of the file say them themselves.
     */
    fun heads(say: Say, words: ResultsWords, short: Boolean = false): List<String> {
        val most = checks.groupBy { it.what }.mapValues { (_, all) -> all.first() }
        val over = checks.count { it.what == "pile" && it.share > 1.0 }
        val piles = most["pile"]?.let { if (over > 0) say.tell(R.string.loads_piles_over, over, words.share(it.share)) else say.tell(R.string.results_piles, words.share(it.share)) }
        val rest = most.filterKeys { it != "pile" && it != "sag" }.values.map { say.tell(R.string.results_most, it.name, words.share(it.share)) }
        val sags = most["sag"]?.takeIf { !short }?.let { say.tell(R.string.results_sags, words.share(it.share)) }
        val none = if (unchecked > 0) say.tell(R.string.results_unchecked, unchecked, elements) else null
        return listOfNotNull(piles) + rest + listOfNotNull(sags, none)
    }

    fun warnings(say: Say): List<String> = listOfNotNull(
        when (model) {
            "other" -> say.word(R.string.results_is_other)
            "changed" -> say.word(R.string.results_is_changed)
            else -> null
        },
        if (missing > 0) say.tell(R.string.loads_absent, missing) else null,
    )

    fun combinationName(id: String?): String? = combinations.firstOrNull { it.id == id }?.name

    /** `at worst for strength`, the name of a combination, `only Imposed load`. */
    fun byName(id: String?, mode: ResultsLook.Mode, say: Say): String {
        val key = id ?: (if (mode == ResultsLook.Mode.SHAPE) shapeBy else null) ?: return say.word(R.string.results_worst)
        return combinations.firstOrNull { it.id == key }?.name ?: say.tell(R.string.results_only, cases.firstOrNull { it.id == key }?.name ?: key)
    }

    /**
     * The checks, the forces and what the piles carry as a table; [all] is what the core says with `all`. The numbers are
     * those of the file, in kilonewtons and metres: they go on into a calculation.
     */
    fun sheets(title: String, model: String, all: JSONObject, say: Say): List<Table.Sheet> {
        fun text(t: String?, l: Table.Look = Table.Look.PLAIN) = t?.ifEmpty { null }?.let { Table.Text(it, l) }
        fun head(vararg ids: Int): List<Table.Cell?> = ids.map { Table.Text(say.word(it), Table.Look.HEAD) }
        fun number(o: JSONObject, key: String, d: Int) = if (o.isNull(key)) null else Table.Number(o.getDouble(key), d)
        val top = listOf(listOf(text(title, Table.Look.TITLE)), listOf(text("$model · $file", Table.Look.NOTE)), listOf(text(notes.joinToString(" "), Table.Look.NOTE)))
        // the units in the letters of the language
        fun unit(u: String) = when (u) {
            "kN" -> say.word(R.string.loads_t_kn)
            "mm" -> say.tell(R.string.results_u_mm, "").trim()
            "kN·m" -> say.tell(R.string.results_u_kn_m, "").trim()
            "kN·m/m" -> say.tell(R.string.results_u_kn_m_m, "").trim()
            else -> u
        }
        val storeys = parts.associate { it.key to (it.name ?: say.word(if (it.key == "roof") R.string.loads_1_roof else R.string.loads_p_base)) }
        fun storey(o: JSONObject) = text(text(o, "storey")?.let { storeys[it] ?: if (it == "base") say.word(R.string.loads_p_base) else null })
        fun named(o: JSONObject): List<Table.Cell?> = listOf(text(HouseLoads.nameOf(o, say)), storey(o))
        val first = top + listOf(head(R.string.results_t_part, R.string.results_t_storey, R.string.results_t_check, R.string.results_t_value, R.string.results_t_limit, R.string.results_t_unit, R.string.loads_t_used, R.string.results_t_span, R.string.results_t_by, R.string.ui_guid)) +
            checks.map { c -> named(c.part) + listOf(text(c.name), Table.Number(c.value, 2), Table.Number(c.limit, 1), text(unit(c.unit)), Table.Number(Math.round(c.share * 1000) / 10.0, 0), c.span?.let { Table.Number(it / 1000, 2) }, text(combinationName(c.combination)), text(c.guid)) }
        val table = all.optJSONObject("table") ?: JSONObject()
        fun under(f: JSONObject, end: String) = objects(f.optJSONArray("peaks")).firstOrNull { (it.optDouble("value") < 0) == (end == "least") }?.let { p -> text(combinationName(p.optString("combination"))) }
        // a force has a row, for one part has many of them
        fun forces(key: String, list: String, of: (String) -> String) = objects(table.optJSONArray(key)).flatMap { p ->
            objects(p.optJSONArray(list)).map { f -> named(p) + listOf(text(forceName(f, say)), number(f, "least", 2), number(f, "most", 2), text(unit(of(f.optString("what")))), under(f, "least"), under(f, "most"), text(p.optString("guid"))) }
        }
        val names = head(R.string.results_t_part, R.string.results_t_storey, R.string.results_t_force, R.string.results_t_least, R.string.results_t_most, R.string.results_t_unit, R.string.results_t_least_by, R.string.results_t_most_by, R.string.ui_guid)
        val second = top + listOf(names) + forces("bars", "forces") { if (it == "moment" || it == "twist") "kN·m" else "kN" }
        val third = top + listOf(names) + forces("slabs", "moments") { "kN·m/m" }
        val piles = objects(table.optJSONArray("piles"))
        val kn = say.word(R.string.loads_t_kn)
        val fourth = top + listOf(head(R.string.loads_1_pile, R.string.loads_t_all_kn) + cases.map { text("${it.name}, $kn", Table.Look.HEAD) } + head(R.string.results_t_down, R.string.ui_guid)) +
            piles.map { p ->
                val by = HouseLoads.numbers(p.optJSONArray("kn"))
                listOf(text(HouseLoads.placeOf(p)), Table.Number(p.optDouble("all_kn", by.sum()), 1)) + by.map { Table.Number(it, 1) } + listOf(number(p, "down_mm", 1), text(p.optString("guid")))
            }
        return listOfNotNull(
            Table.Sheet(say.word(R.string.results_t_checks), listOf(30, 16, 26, 12, 12, 12, 12, 12, 40, 26), first, 4, filter = true),
            Table.Sheet(say.word(R.string.results_t_forces), listOf(30, 16, 34, 14, 14, 12, 40, 40, 26), second, 4, filter = true).takeIf { second.size > 4 },
            Table.Sheet(say.word(R.string.loads_k_slab), listOf(30, 16, 34, 14, 14, 12, 40, 40, 26), third, 4, filter = true).takeIf { third.size > 4 },
            Table.Sheet(say.word(R.string.loads_k_pile), listOf(16, 14) + cases.map { 22 } + listOf(12, 26), fourth, 4, filter = true).takeIf { piles.isNotEmpty() },
        )
    }

    companion object {
        /** A force by the word of the file; of a column that bends in two planes with the one that it is of. */
        fun forceName(f: JSONObject, say: Say): String = text(f, "axis")?.let { say.tell(R.string.results_axis, f.optString("name"), it.uppercase()) } ?: f.optString("name")

        /** `Sag: 9.7 mm, may be 28 mm over a span of 5.6 m. Used 35 %`. */
        fun checkLine(c: JSONObject, words: ResultsWords, say: Say): String {
            val unit = c.optString("unit")
            val (value, limit) = words.amount(c.optDouble("value", 0.0), unit) to words.amount(c.optDouble("limit", 0.0), unit)
            val share = words.share(c.optDouble("share", 0.0))
            return if (c.isNull("span_mm")) say.tell(R.string.results_check, c.optString("name"), value, limit, share)
            else say.tell(R.string.results_check_span, c.optString("name"), value, limit, words.number(c.getDouble("span_mm") / 1000, 1), share)
        }

        /**
         * The card of a part of the frame (`of` of the core): what has been checked, the place that was touched, and the whole
         * of it, for the picture of [look]. [loads]: what the file of the loads beside the model says; without the calculation
         * they share the weight out in a way of their own.
         */
        fun partCard(o: JSONObject, house: HouseResults, look: ResultsLook, loads: JSONObject?, words: ResultsWords, say: Say): Pair<String, List<String>> {
            val cases = house.cases
            val shown = when (look.mode) {
                ResultsLook.Mode.BARS -> look.force.key
                ResultsLook.Mode.SLABS -> look.moment.key
                else -> null
            }
            val checks = objects(o.optJSONArray("checks"))
            val lines = ArrayList<String>()
            if (checks.isEmpty()) lines += say.word(R.string.results_none)
            for (c in checks) {
                lines += checkLine(c, words, say)
                house.combinationName(text(c, "combination"))?.let { lines += "  " + say.tell(R.string.results_check_by, it) }
            }
            val mistakes = objects(o.optJSONArray("mistakes")).map { "  " + it.optString("text") }
            if (mistakes.isNotEmpty()) lines += listOf(say.word(R.string.results_mistakes_here)) + mistakes
            // the ends over the combinations, and before them what it is in the picture
            fun rows(a: JSONArray?) = objects(a).map { f ->
                val number = words.of(f.optString("what"))
                val most = number(f.optDouble("most", 0.0))
                // the unit stands once, behind the second number
                val least = number(f.optDouble("least", 0.0)).removeSuffix(" " + most.substringAfterLast(' '))
                val now = HouseLoads.numbers(f.optJSONArray("now")).map(number).distinct()
                val line = if (now.isEmpty()) say.tell(R.string.results_range, forceName(f, say), least, most) else say.tell(R.string.results_now, forceName(f, say), now.joinToString(" … "), least, most)
                // of the force that is on the picture: what its largest numbers stand under
                val under = objects(f.optJSONArray("peaks")).filter { f.optString("what") == shown }.map { p -> "\n      ${number(p.optDouble("value", 0.0))} — ${house.combinationName(p.optString("combination")) ?: p.optString("combination")}" }
                "  $line${under.joinToString("")}"
            }
            o.optJSONObject("here")?.let { h ->
                lines += if (h.isNull("mm")) say.word(R.string.results_here) else say.tell(R.string.results_here_at, words.number(h.getDouble("mm") / 1000, 1))
                if (look.mode == ResultsLook.Mode.SHAPE) HouseLoads.numbers(h.optJSONArray("moved_mm")).getOrNull(2)?.let { up -> lines += "  " + say.tell(R.string.results_down, words.mm(-up)) }
                if (!h.optBoolean("counts", true)) lines += "  " + say.word(R.string.results_aside)
                lines += rows(h.optJSONArray("forces")) + rows(h.optJSONArray("moments"))
            }
            val bar = rows(o.optJSONArray("forces"))
            if (bar.isNotEmpty()) lines += listOf(say.word(R.string.results_along)) + bar
            val slab = rows(o.optJSONArray("moments"))
            if (slab.isNotEmpty()) lines += listOf(say.word(R.string.results_over)) + slab
            if (bar.isNotEmpty() || slab.isNotEmpty()) lines += say.word(R.string.results_ends)
            if (!o.isNull("down_mm")) {
                lines += say.tell(R.string.results_answers, words.force(o.optDouble("kn", 0.0)))
                HouseLoads.numbers(o.optJSONArray("by_case")).forEachIndexed { i, kn -> cases.getOrNull(i)?.takeIf { Math.abs(kn) >= 0.05 }?.let { lines += "  ${it.name} — ${words.force(kn)}" } }
                lines += say.tell(R.string.results_sinks, words.mm(o.getDouble("down_mm")))
                if (loads != null && loads.isNull("run")) lines += say.word(R.string.results_loads_differ)
            }
            return HouseLoads.nameOf(o, say) to lines
        }
    }
}
