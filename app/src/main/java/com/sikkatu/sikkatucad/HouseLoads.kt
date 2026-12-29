// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import com.sikkatu.sikkatucad.VersionChanges.Companion.objects
import com.sikkatu.sikkatucad.VersionChanges.Companion.text
import org.json.JSONArray
import org.json.JSONObject

/** What the screen of the loads shows: goes to the core as the request, and is kept while the screen is away. */
data class LoadsLook(
    val mode: Mode = Mode.BEAR,
    val kind: Kind = Kind.COLUMN,
    /** Load cases that are switched off, by id. Of cases that stand in for one another the first is named, and all of them are off. */
    val off: Set<String> = emptySet(),
    /** The load cases that act in place of another one: only one of such cases acts at a time, and it is the first when nothing is said. */
    val instead: Set<String> = emptySet(),
    /** The id of a combination; null: without factors. */
    val combination: String? = null,
    /** The key of a part of the house; null: all of it. */
    val part: String? = null,
    val walls: Boolean = true,
    override val labels: Boolean = true,
    /** Kilonewtons instead of tonnes. */
    val newtons: Boolean = false,
) : HouseLook {
    override val drawn get() = copy(labels = true)

    enum class Mode(val key: String, @StringRes val word: Int) {
        BEAR("bear", R.string.loads_m_bear), LOADS("loads", R.string.loads_m_loads), WAY("way", R.string.loads_m_way)
    }

    enum class Kind(val key: String, @StringRes val word: Int) {
        COLUMN("column", R.string.loads_k_column), BEAM("beam", R.string.loads_k_beam), SLAB("slab", R.string.loads_k_slab),
        FOOTING("footing", R.string.loads_k_footing), PILE("pile", R.string.loads_k_pile)
    }

    /** A touch of the load case [c] of a [house]: it goes off when it is [on]; else it comes on, in place of the one that it stands in for. */
    fun touch(c: HouseLoads.Case, on: Boolean, house: HouseLoads): LoadsLook {
        if (on) return copy(off = off + c.root)
        val others = house.cases.filter { it.root == c.root }.map { it.id }.toSet()
        return copy(off = off - c.root, instead = instead - others + listOfNotNull(c.id.takeIf { it != c.root }))
    }

    /** The fields of `loads` of the core, for the cases that the [house] has. */
    fun into(o: JSONObject, house: HouseLoads): JSONObject {
        o.put("mode", mode.key).put("kind", kind.key).put("walls", walls).put("unit", if (newtons) "kN" else "t")
        if (off.isNotEmpty() || (combination == null && instead.isNotEmpty())) o.put("cases", JSONArray(house.cases.filter { house.acts(it, this) }.map { it.id }))
        combination?.let { o.put("combination", it) }
        if (mode == Mode.LOADS) part?.let { o.put("storey", it) }
        return o
    }

    override fun encode(): String = JSONObject().put("mode", mode.key).put("kind", kind.key).put("off", JSONArray(off)).put("instead", JSONArray(instead)).put("combination", combination)
        .put("part", part).put("walls", walls).put("labels", labels).put("newtons", newtons).toString()

    companion object {
        fun decode(text: String?): LoadsLook = runCatching {
            val o = JSONObject(text ?: return LoadsLook())
            LoadsLook(
                Mode.entries.first { it.key == o.getString("mode") }, Kind.entries.first { it.key == o.getString("kind") },
                strings(o.optJSONArray("off")).toSet(), strings(o.optJSONArray("instead")).toSet(), text(o, "combination"), text(o, "part"), o.optBoolean("walls", true), o.optBoolean("labels", true), o.optBoolean("newtons"),
            )
        }.getOrDefault(LoadsLook())

        /**
         * What a program asks for with `show` (`{"mode": "loads", "storey": "Level 2", "combination": "cmb-8"}`), with the
         * names that [house] knows; what it does not know is left out.
         */
        fun asked(o: JSONObject, house: HouseLoads): LoadsLook {
            val on = o.optJSONArray("cases")?.let { strings(it).toSet() }
            val part = text(o, "storey")?.let { w -> house.parts.firstOrNull { it.key == w || it.name.equals(w, ignoreCase = true) } }
            return LoadsLook(
                Mode.entries.firstOrNull { it.key == o.optString("mode") } ?: Mode.BEAR,
                Kind.entries.firstOrNull { it.key == o.optString("kind") } ?: Kind.COLUMN,
                if (on == null) emptySet() else house.cases.map { it.root }.toSet() - house.cases.filter { it.id in on }.map { it.root }.toSet(),
                if (on == null) emptySet() else house.cases.filter { it.id in on && it.id != it.root }.map { it.id }.toSet(),
                text(o, "combination")?.takeIf { id -> house.combinations.any { it.id == id } },
                part?.key, o.optBoolean("walls", true), newtons = o.optString("unit") == "kN",
            )
        }

        private fun strings(a: JSONArray?): List<String> = (0 until (a?.length() ?: 0)).map { a!!.optString(it) }
    }
}

private fun Say.tell(@StringRes id: Int, vararg args: Any): String = invoke(id, arrayOf(*args))

/** Forces in the words of a builder (tonnes, kilogrammes on a square metre) or in those of an engineer (kN, kPa). */
class LoadsWords(private val say: Say, private val newtons: Boolean) {

    fun mass(kn: Double): String =
        if (newtons) say.tell(R.string.loads_u_kn, number(kn, if (Math.abs(kn) < 10) 1 else 0)) else say.tell(R.string.loads_u_t, number(kn / G, 1))

    fun press(kpa: Double): String =
        if (newtons) say.tell(R.string.loads_u_kpa, number(kpa, 2)) else say.tell(R.string.loads_u_kg_m2, number(kpa / G * 1000, 0))

    fun run(kn: Double): String =
        if (newtons) say.tell(R.string.loads_u_kn_m, number(kn, 1)) else say.tell(R.string.loads_u_kg_m, number(kn / G * 1000, 0))

    fun density(kn: Double): String =
        if (newtons) say.tell(R.string.loads_u_kn_m3, number(kn, 1)) else say.tell(R.string.loads_u_kg_m3, number(kn / G * 1000, 0))

    fun share(x: Double): String = "${number(x * 100, 0)} %"

    fun number(x: Double, decimals: Int): String = DrawingUnits.number(x, decimals)

    companion object {
        /** A tonne is a force to whoever builds. */
        const val G = 9.81
    }
}

/** What the core says of the file of loads beside a model (`loads` without a mode): what there is, and what is wrong with it. */
class HouseLoads(o: JSONObject) : HouseFile {
    class Value(val text: String, val source: String, val value: Double, val per: String)

    class Case(val id: String, val name: String, val kn: Double, val color: Int, val gamma: Double, val source: String, val values: List<Value>, val insteadOf: String?) {
        /** What the load cases have in common of which only one acts at a time: the first of them. */
        val root: String get() = insteadOf ?: id
    }

    class Combination(val id: String, val name: String?, val state: String, val duration: String, val factors: List<Double>, val kn: Double)

    /** A part of the house to look at alone; [name] is that of a storey. */
    class Place(val key: String, val name: String?)

    /** A column or a pile, and what goes through it by load cases. */
    class Bearer(val guid: String, val axes: String?, val name: String?, val kn: List<Double>, val allow: Double?, val most: Double?, plain: List<Double>) {
        /** Of everything that lies on the house at one time, without factors. */
        val all: Double = kn.zip(plain).sumOf { (k, f) -> k * f }

        /** Of what a pile may carry: at worst, when the file knows it. */
        val share: Double? get() = allow?.let { (most ?: all) / it }
    }

    override val file: String = o.optString("file")

    /** `same`: the model is the one that these loads are of; `changed`: it was edited since; `other`: it is another. */
    val model: String = o.optString("model")
    val houseKn: Double = o.optDouble("house_t", 0.0) * LoadsWords.G

    /** The piles are of the calculation of the whole frame, not shared out by levers. */
    val calculated: Boolean = !o.isNull("run")

    /** Null when the house has no piles in the file. */
    val whole: Boolean? = if (o.isNull("adds_up")) null else o.optBoolean("adds_up")
    val missing: Int = o.optJSONArray("missing")?.length() ?: 0
    val skipped: Int = o.optInt("skipped")
    val cases: List<Case> = objects(o.optJSONArray("cases")).map { c ->
        Case(
            c.optString("id"), c.optString("name"), c.optDouble("total_kn", 0.0), c.optString("color").removePrefix("#").toInt(16), c.optDouble("gamma_f", 1.0),
            c.optString("source"), values(c.optJSONArray("values")), text(c, "instead_of"),
        )
    }
    val combinations: List<Combination> = objects(o.optJSONArray("combinations")).map {
        Combination(it.optString("id"), text(it, "name"), it.optString("state"), it.optString("duration"), numbers(it.optJSONArray("factors")), it.optDouble("total_kn", 0.0))
    }
    val parts: List<Place> = objects(o.optJSONArray("parts")).map { Place(it.optString("key"), text(it, "name")) }
    val kinds: List<LoadsLook.Kind> = objects(o.optJSONArray("kinds")).mapNotNull { k -> LoadsLook.Kind.entries.firstOrNull { it.key == k.optString("kind") } }
    val columns: List<Bearer> = bearers(o.optJSONArray("columns"), factors(LoadsLook()))
    val piles: List<Bearer> = bearers(o.optJSONArray("piles"), factors(LoadsLook()))

    /** Whether the load case [c] is on. A combination knows itself which of the cases that stand in for one another acts. */
    fun acts(c: Case, look: LoadsLook): Boolean =
        c.root !in look.off && (look.combination != null || c.id == (cases.firstOrNull { it.root == c.root && it.id in look.instead }?.id ?: c.root))

    /** The factor of each case for what [look] shows: of its combination, 0 for one that is switched off. */
    fun factors(look: LoadsLook): List<Double> {
        val by = combinations.firstOrNull { it.id == look.combination }?.factors
        return cases.mapIndexed { i, c -> if (!acts(c, look)) 0.0 else by?.getOrNull(i) ?: 1.0 }
    }

    /** The load cases to choose among: under a combination, of those that stand in for one another only the one that it has. */
    fun offered(look: LoadsLook): List<Case> {
        val by = combinations.firstOrNull { it.id == look.combination }?.factors ?: return cases
        val has = cases.filterIndexed { i, _ -> by.getOrNull(i) != 0.0 }
        return cases.filter { c -> c in has || (c.insteadOf == null && has.none { it.root == c.id }) }
    }

    /** What everybody wants to know first: the weight, the column that carries the most, the piles. */
    fun heads(say: Say, words: LoadsWords): List<String> = listOfNotNull(
        columns.maxByOrNull { it.all }?.let { say.tell(R.string.loads_most, it.axes ?: it.name.orEmpty(), words.mass(it.all)) },
        piles.mapNotNull { it.share }.maxOrNull()?.let { most ->
            val over = piles.count { p -> p.share?.let { it > 1.0 } == true }
            if (over > 0) say.tell(R.string.loads_piles_over, over, words.share(most)) else say.tell(R.string.loads_piles, words.share(most))
        },
    )

    /** What one has to know before the numbers are believed. */
    fun warnings(say: Say): List<String> = listOfNotNull(
        when (model) {
            "other" -> say.word(R.string.loads_is_other)
            "changed" -> say.word(R.string.loads_is_changed)
            else -> null
        },
        if (missing > 0) say.tell(R.string.loads_absent, missing) else null,
        if (whole == false) say.word(R.string.loads_not_whole) else null,
        if (skipped > 0) say.tell(R.string.loads_skipped, skipped) else null,
    )

    fun combinationName(id: String?, say: Say, words: LoadsWords): String {
        val c = combinations.firstOrNull { it.id == id } ?: return say.word(R.string.loads_c_none)
        c.name?.let { return it }
        val state = when (c.state) {
            "ULS" -> say.word(R.string.loads_c_uls)
            "SLS" -> say.word(R.string.loads_c_sls)
            else -> c.state
        }
        val long = when (c.duration) {
            "full" -> say.word(R.string.loads_c_full)
            "long" -> say.word(R.string.loads_c_long)
            else -> c.duration
        }
        return "$state, $long · ${c.factors.joinToString(" · ") { words.number(it, 3) }} · ${words.mass(c.kn)}"
    }

    /** Columns, piles and load cases as a table, for the combination and the cases of [look]. */
    fun sheets(title: String, model: String, look: LoadsLook, say: Say): List<Table.Sheet> {
        val words = LoadsWords(say, look.newtons)
        val factors = factors(look)
        fun text(t: String?, l: Table.Look = Table.Look.PLAIN) = t?.ifEmpty { null }?.let { Table.Text(it, l) }
        fun head(vararg ids: Int): List<Table.Cell?> = ids.map { Table.Text(say.word(it), Table.Look.HEAD) }
        val top = listOf(
            listOf(text(title, Table.Look.TITLE)),
            listOf(text("$model · $file · ${say.tell(R.string.loads_combination, combinationName(look.combination, say, words))}", Table.Look.NOTE)),
        )
        val used = offered(look).filter { acts(it, look) }
        fun sum(b: Bearer) = b.kn.zip(factors).sumOf { (k, f) -> k * f }
        // products of two decimals: without what is left of them in the fifteenth digit
        fun number(x: Double, d: Int) = Table.Number(Math.round(x * 1e4) / 1e4, d)
        // what the cases add, one after the other, and all of it in tonnes
        fun parts(b: Bearer): List<Table.Cell?> = cases.indices.filter { cases[it] in used }.map { number(b.kn[it] * factors[it], 1) }
        val names = used.map { text("${it.name}, ${say.word(R.string.loads_t_kn)}", Table.Look.HEAD) }
        val first = top + listOf(head(R.string.loads_t_axes, R.string.loads_t_all_t, R.string.loads_t_all_kn) + names + head(R.string.ui_guid)) +
            columns.map { listOf(text(it.axes ?: it.name), number(sum(it) / LoadsWords.G, 1), number(sum(it), 1)) + parts(it) + text(it.guid) }
        val most = piles.any { it.most != null }
        val second = top + listOf(head(R.string.loads_1_pile, R.string.loads_t_used, R.string.loads_t_allow) + (if (most) head(R.string.loads_t_most_kn) else emptyList()) + head(R.string.loads_t_all_kn) + names + head(R.string.ui_guid)) +
            piles.map {
                // what a pile may carry is held against the loads without factors
                val plain = it.most?.takeIf { look.off.isEmpty() } ?: it.kn.filterIndexed { i, _ -> factors[i] != 0.0 }.sum()
                listOf(text(pileOf(it.name, it.axes)), it.allow?.let { a -> number(plain / a * 100, 0) }, it.allow?.let { a -> number(a, 1) }) + (if (most) listOf(it.most?.let { m -> number(m, 1) }) else emptyList()) + listOf(number(sum(it), 1)) + parts(it) + text(it.guid)
            }
        val section = Table.Look.SECTION
        val third = top + listOf(head(R.string.loads_cases, R.string.loads_t_t, R.string.loads_t_kn, R.string.loads_t_gamma, R.string.loads_t_made, R.string.loads_t_source)) +
            cases.flatMap { c ->
                listOf(listOf(text(c.name, section), Table.Number(c.kn / LoadsWords.G, 1, section), Table.Number(c.kn, 1, section), Table.Number(c.gamma, 2, section), null, text(c.source, section))) +
                    c.values.map { listOf(null, null, null, null, text("${it.text} — ${amount(it, words)}"), text(it.source)) }
            }
        return listOfNotNull(
            Table.Sheet(say.word(R.string.loads_k_column), listOf(14, 12, 12) + used.map { 22 } + 26, first, 3, filter = true).takeIf { columns.isNotEmpty() },
            Table.Sheet(say.word(R.string.loads_k_pile), listOf(16, 12, 16) + (if (most) listOf(18) else emptyList()) + 12 + used.map { 22 } + 26, second, 3, filter = true).takeIf { piles.isNotEmpty() },
            Table.Sheet(say.word(R.string.loads_cases), listOf(34, 10, 10, 20, 60, 80), third, 3),
        )
    }

    companion object {
        fun numbers(a: JSONArray?): List<Double> = (0 until (a?.length() ?: 0)).map { a!!.optDouble(it, 0.0) }

        fun values(a: JSONArray?): List<Value> = objects(a).map { Value(it.optString("text"), it.optString("source"), it.optDouble("value", 0.0), it.optString("per")) }

        fun amount(v: Value, words: LoadsWords): String = if (v.per == "volume") words.density(v.value) else words.press(v.value)

        private fun bearers(a: JSONArray?, plain: List<Double>): List<Bearer> = objects(a).map {
            Bearer(it.optString("guid"), text(it, "axes"), text(it, "name"), numbers(it.optJSONArray("kn")), if (it.isNull("allow_kn")) null else it.optDouble("allow_kn"), if (it.isNull("most_kn")) null else it.optDouble("most_kn"), plain)
        }

        /** Where a part is: a column `3/B`, a beam `2/A–B`; a pile by its number, for those of one cap are at the same place: `17 (3/B)`. */
        fun placeOf(o: JSONObject): String? = text(o, "axes").let { if (o.optString("class") == "IfcPile") pileOf(text(o, "name") ?: text(o, "id"), it) else it }

        private fun pileOf(name: String?, axes: String?): String? {
            val number = name?.takeLastWhile { it.isDigit() }?.ifEmpty { null } ?: name
            return if (number == null || axes == null) number ?: axes else "$number ($axes)"
        }

        /** What a part is called: `Column 3/B`, `Room Bedroom 1`; one the model does not have by its number. */
        fun nameOf(o: JSONObject, say: Say): String {
            val cls = o.optString("class").removeSuffix("StandardCase")
            val word = when (o.optString("role")) {
                "grade_beam" -> R.string.loads_1_grade_beam
                "cap" -> R.string.loads_1_cap
                "raft" -> R.string.loads_1_raft
                else -> ONE[cls]
            }
            // a tank or a piano: the word of the file for it
            text(o, "says")?.let { return it.replaceFirstChar { c -> c.uppercaseChar() } }
            val own = placeOf(o) ?: text(o, "name")
            // the names that SIKKATU gives are ids of its project: a room is better told by its name alone
            if (cls == "IfcSpace" && own != null) return own
            return listOfNotNull(word?.let { say.word(it) } ?: cls.removePrefix("Ifc").ifEmpty { null }, text(o, "mark"), own ?: text(o, "guid").takeIf { word == null && cls.isEmpty() }).joinToString(" ")
        }

        private val ONE = mapOf(
            "IfcColumn" to R.string.loads_1_column, "IfcBeam" to R.string.loads_1_beam, "IfcMember" to R.string.loads_1_beam, "IfcSlab" to R.string.loads_1_slab,
            "IfcPile" to R.string.loads_1_pile, "IfcFooting" to R.string.loads_k_footing, "IfcRoof" to R.string.loads_1_roof, "IfcStair" to R.string.loads_1_stair,
            "IfcStairFlight" to R.string.loads_1_stair, "IfcWall" to R.string.loads_1_wall, "IfcSpace" to R.string.loads_1_room,
        )

        /** The card of a load (`load` of the core): what it is, where from, how much and what it is made of. */
        fun loadCard(o: JSONObject, words: LoadsWords, say: Say): Pair<String, List<String>> {
            val much = when {
                !o.isNull("kpa") -> words.press(o.getDouble("kpa"))
                !o.isNull("kn_m") -> numbers(o.getJSONArray("kn_m")).map { words.run(it) }.distinct().joinToString(" – ")
                else -> null
            }
            val factor = o.optDouble("factor", 1.0)
            // the sum of the place that was touched, and what it consists of
            val line = o.isNull("kpa")
            fun amount(x: Double) = if (line) words.run(x) else words.press(x)
            val here = objects(o.optJSONArray("here")).map { "  ${it.optString("name")} — ${amount(it.optDouble("much", 0.0))}" }
            val together = if (here.isEmpty()) here else listOf(say.tell(R.string.loads_here, amount(o.optDouble("here_all", 0.0)))) + here
            val made = values(o.optJSONArray("values")).flatMap { listOf("${it.text} — ${amount(it, words)}", it.source) }.filter { it.isNotBlank() }
            return o.optString("name") to listOfNotNull(
                o.optJSONObject("from")?.let { say.tell(R.string.loads_from, nameOf(it, say)) },
                o.optJSONObject("on")?.let { say.tell(R.string.loads_on, nameOf(it, say)) },
                listOfNotNull(much, say.tell(R.string.loads_all, words.mass(o.optDouble("kn", 0.0)))).joinToString(", "),
                if (factor != 1.0) say.tell(R.string.loads_factor, words.number(factor, 3)) else null,
            ) + made + together
        }

        /**
         * The card of a part of the frame (`of` of the core): how much it carries, of what, and where it goes. [whole]: of all the
         * load cases. Of what is no part of it, a wall or a water tank: how much it puts on the frame, what that is made of, and who takes it.
         */
        fun partCard(o: JSONObject, whole: Boolean, words: LoadsWords, say: Say): Pair<String, List<String>> {
            val lines = ArrayList<String>()
            val gives = o.optBoolean("gives")
            lines += say.tell(if (gives) R.string.loads_gives else R.string.loads_carries, words.mass(o.optDouble("kn", 0.0)))
            if (gives) lines += values(o.optJSONArray("values")).map { it.text }.filter { it.isNotBlank() }.distinct().take(MOST)
            if (!o.isNull("allow_kn")) {
                val (allow, share) = words.mass(o.getDouble("allow_kn")) to words.share(o.optDouble("share", 0.0))
                // with load cases switched off nobody knows the worst
                lines += if (o.isNull("most_kn") || !whole) say.tell(R.string.loads_used, allow, share) else say.tell(R.string.loads_used_most, words.mass(o.getDouble("most_kn")), allow, share)
            }
            fun block(@StringRes head: Int, key: String, name: (JSONObject) -> String) {
                val all = objects(o.optJSONArray(key)).filter { Math.abs(it.optDouble("kn", 0.0)) >= 0.05 }
                if (all.isEmpty()) return
                lines += say.word(head)
                all.take(MOST).forEach { lines += "  ${name(it)} — ${words.mass(it.optDouble("kn", 0.0))}" }
                if (all.size > MOST) lines += "  " + say.tell(R.string.loads_more, all.size - MOST)
            }
            // of a wall there is nothing to say but that it is a wall
            if (!gives || (o.optJSONArray("lies")?.length() ?: 0) > 1) block(if (gives) R.string.loads_made_of else R.string.loads_lies, "lies") { it.optString("name") }
            block(R.string.loads_comes, "comes") { nameOf(it, say) }
            block(R.string.loads_goes, "goes") { nameOf(it, say) }
            return nameOf(o, say) to lines
        }

        /** So many parts of one kind are told on a card. */
        private const val MOST = 12
    }
}
