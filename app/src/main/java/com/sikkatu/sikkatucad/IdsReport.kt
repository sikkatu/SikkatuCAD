// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import com.sikkatu.sikkatucad.VersionChanges.Companion.classWord
import com.sikkatu.sikkatucad.VersionChanges.Companion.objects
import com.sikkatu.sikkatucad.VersionChanges.Companion.text
import org.json.JSONArray
import org.json.JSONObject

/**
 * The reply of `ids_check` as a person reads it: every requirement of the file in words, which elements lack what, and the
 * edit that gives it to them. Plain Kotlin apart from the string ids, so a JVM test runs it with any [Say].
 */
class IdsReport(reply: JSONObject, private val say: Say) {

    enum class Status(val key: String, val sign: String, @StringRes val word: Int) {
        FAIL("fail", "✖", R.string.ids_s_fail),
        INVALID("invalid", "⚠", R.string.ids_s_invalid),
        PASS("pass", "✔", R.string.ids_s_pass),
        NONE("not_applicable", "–", R.string.ids_s_none),
    }

    /** An element that fails; without a [guid] it is no element of the model (a material). */
    class Item(val guid: String?, val title: String)

    /**
     * What gives a group what is asked for: the [action] with [params] and one more, `value`. [values]: those that the file
     * allows, as they are written into the model; empty: any. [unit] is the sign of SI, [factor] turns it into the unit of
     * the model.
     */
    class Fix(val action: String, val params: JSONObject, val values: List<Any>, val kind: String, val name: String, val unit: String?, val factor: Double)

    /** The elements that fail for one reason. */
    class Group(val reason: String, val count: Int, val items: List<Item>, val fix: Fix?)

    class Requirement(val text: String, val failed: Int, val groups: List<Group>)

    class Spec(
        val index: Int,
        val name: String,
        val status: Status,
        /** Which elements it is about, in words. */
        val about: String,
        val applicable: Int,
        val failed: Int,
        /** What the file itself says to it. */
        val notes: List<String>,
        val problems: List<String>,
        val requirements: List<Requirement>,
        /** Elements that must not be there at all. */
        val unwanted: List<Item>,
    ) {
        val groups: List<Group> get() = requirements.flatMap { it.groups }

        /** All that fail, each once. */
        val guids: List<String> get() = (groups.flatMap { it.items } + unwanted).mapNotNull { it.guid }.distinct()
    }

    private val info = reply.optJSONObject("info") ?: JSONObject()
    val title: String = text(info, "title").orEmpty()

    /** Who wrote the file, when, for what. */
    val about: String = listOfNotNull(text(info, "version"), text(info, "author"), text(info, "date"), text(info, "purpose") ?: text(info, "description")).joinToString(" · ")
    val problems: List<String> = objects(reply.optJSONArray("problems")).map { problem(it) }
    val specs: List<Spec> = objects(reply.optJSONArray("specs")).map { spec(it) }

    fun count(status: Status): Int = specs.count { it.status == status }

    private fun spec(o: JSONObject): Spec {
        val status = Status.entries.firstOrNull { it.key == o.optString("status") } ?: Status.FAIL
        val notes = listOf("description", "requires_description", "instructions").mapNotNull { text(o, it)?.trim() }.distinct()
        return Spec(
            o.optInt("index"),
            text(o, "name") ?: "#${o.optInt("index") + 1}",
            status,
            objects(o.optJSONArray("applies")).joinToString("; ") { facet(it) },
            o.optInt("applicable"),
            o.optInt("failed"),
            notes,
            objects(o.optJSONArray("problems")).map { problem(it) },
            objects(o.optJSONArray("requirements")).map { requirement(it) },
            objects(o.optJSONArray("unwanted")).map { item(it) },
        )
    }

    private fun item(o: JSONObject): Item {
        val name = text(o, "name")?.let { ": $it" } ?: " #${o.optLong("id")}"
        return Item(text(o, "guid"), listOfNotNull(classWord(o.optString("entity"), say) + name, text(o, "storey")).joinToString(" · "))
    }

    private fun requirement(o: JSONObject): Requirement {
        val wants = o.optJSONObject("wants") ?: JSONObject()
        val words = facet(wants)
        val told = when (o.optString("cardinality")) {
            "optional" -> say(R.string.ids_optional, arrayOf(words))
            "prohibited" -> say(R.string.ids_prohibited, arrayOf(words))
            else -> words
        }
        val more = text(o, "instructions")?.trim()?.let { "\n$it" }.orEmpty()
        return Requirement(told + more, o.optInt("failed"), objects(o.optJSONArray("groups")).map { group(it) })
    }

    private fun group(o: JSONObject): Group {
        val fix = o.optJSONObject("fix")?.let { f ->
            val params = f.optJSONObject("params") ?: JSONObject()
            val unit = f.optJSONObject("unit")
            val values = f.optJSONArray("values") ?: JSONArray()
            Fix(f.optString("action"), params, List(values.length()) { values.get(it) }, f.optString("kind"), params.optString("name"), unit?.let { text(it, "si") }, unit?.optDouble("factor", 1.0) ?: 1.0)
        }
        return Group(reason(o), o.optInt("n"), objects(o.optJSONArray("items")).map { item(it) }, fix)
    }

    // ---- what is asked for

    /** `Pset_WallCommon · FireRating = REI 60`. */
    private fun facet(o: JSONObject): String {
        val value = o.optJSONObject("value")?.let { " " + wanted(it, text(o, "unit")) }.orEmpty()
        fun name(key: String) = o.optJSONObject(key)?.let { label(it) }.orEmpty()
        return when (o.optString("kind")) {
            "class" -> classes(o)
            "part_of" -> say(R.string.ids_part_of, arrayOf(classes(o) { WHOLES[it.uppercase()]?.let { w -> say.word(w) } ?: classWord(it, say) }))
            "attribute" -> say(R.string.ids_attribute, arrayOf(name("name"))) + value
            "property" -> "${name("set")} · ${name("name")}$value"
            "classification" -> say(R.string.ids_classification, arrayOf(name("system"))) + value
            "material" -> say.word(R.string.ids_material) + value
            else -> o.optString("kind")
        }
    }

    private fun classes(o: JSONObject, word: (String) -> String = { classWord(it, say) }): String {
        val names = o.optJSONArray("classes")
        // an exact name and its older variant are one word for a person
        val words = if (names == null) label(o.optJSONObject("class") ?: JSONObject()) else List(names.length()) { word(names.optString(it)) }.distinct().joinToString(", ")
        return words + o.optJSONObject("predefined")?.let { " (${label(it)})" }.orEmpty()
    }

    private fun list(a: JSONArray?): List<String> = List(a?.length() ?: 0) { a!!.optString(it) }

    /** A name that is asked for: one, a list, or a pattern as it is written. */
    private fun label(w: JSONObject): String = when {
        w.has("is") -> w.optString("is")
        w.has("one_of") -> list(w.optJSONArray("one_of")).joinToString(", ")
        w.has("pattern") -> list(w.optJSONArray("pattern")).joinToString(", ")
        else -> "*"
    }

    /** What a value has to be. */
    private fun wanted(w: JSONObject, unit: String?): String {
        val sign = unit?.let { " $it" }.orEmpty()
        val out = ArrayList<String>()
        if (w.has("is")) out += "= " + w.optString("is") + sign
        if (w.has("one_of")) out += say(R.string.ids_one_of, arrayOf(list(w.optJSONArray("one_of")).joinToString(", ") + sign))
        for ((key, s) in listOf("min" to "≥", "above" to ">", "max" to "≤", "below" to "<")) if (w.has(key)) out += "$s ${w.optString(key)}$sign"
        if (w.has("pattern")) out += say(R.string.ids_pattern, arrayOf(list(w.optJSONArray("pattern")).joinToString(", ")))
        for ((key, id) in listOf("length" to R.string.ids_length, "min_length" to R.string.ids_length_min, "max_length" to R.string.ids_length_max)) if (w.has(key)) out += say(id, arrayOf(w.optInt(key)))
        return out.joinToString(", ")
    }

    // ---- why it is not met

    private fun reason(o: JSONObject): String {
        val args = o.optJSONArray("args") ?: JSONArray()
        val found = text(o, "found")
        val id = REASONS[o.optString("reason")] ?: return o.optString("msg")
        val words = say(id, Array(2) { args.optString(it) })
        // the kind of a property is a word of the core, not of the model
        return if (found == null || o.optString("reason") in setOf("property_kind")) words else "$words: $found"
    }

    private fun problem(o: JSONObject): String {
        val args = o.optJSONArray("args") ?: JSONArray()
        val id = PROBLEMS[o.optString("code")] ?: return o.optString("msg")
        val words = say(id, Array(3) { args.optString(it) })
        val line = o.optInt("line")
        return if (line > 0) say(R.string.ids_line, arrayOf(words, line)) else words
    }

    // ---- the table

    /** Two sheets: every requirement with its numbers, and every element that fails with its reason. */
    fun sheets(title: String, file: String): List<Table.Sheet> {
        fun heads(vararg ids: Int): List<Table.Cell?> = ids.map { Table.Text(say.word(it), Table.Look.HEAD) }
        fun cell(text: String?, look: Table.Look = Table.Look.PLAIN) = text?.ifEmpty { null }?.let { Table.Text(it, look) }
        val top = listOf(listOf(Table.Text(title, Table.Look.TITLE)), listOf(Table.Text(listOf(this.title, about, file).filter { it.isNotEmpty() }.joinToString(" · "), Table.Look.NOTE)))
        val all = ArrayList<List<Table.Cell?>>(top)
        all += heads(R.string.ids_t_spec, R.string.ids_t_about, R.string.ids_t_requirement, R.string.ids_t_state, R.string.ids_t_elements, R.string.ids_t_failed)
        val bad = ArrayList<List<Table.Cell?>>(top)
        bad += heads(R.string.ids_t_spec, R.string.ids_t_requirement, R.string.takeoff_what, R.string.ids_t_reason, R.string.ui_guid)
        for (s in specs) {
            val section = Table.Look.SECTION
            all += listOf(cell(s.name, section), cell(s.about, section), cell(s.problems.joinToString("; "), section), cell(say.word(s.status.word), section), Table.Number(s.applicable.toDouble(), 0, section), Table.Number(s.failed.toDouble(), 0, section))
            for (r in s.requirements) {
                val state = if (s.status == Status.INVALID || s.status == Status.NONE) null else say.word(if (r.failed == 0) Status.PASS.word else Status.FAIL.word)
                all += listOf(null, null, cell(r.text.replace('\n', ' ')), cell(state), null, Table.Number(r.failed.toDouble(), 0))
                for (g in r.groups) for (i in g.items) bad += listOf(cell(s.name), cell(r.text.replace('\n', ' ')), cell(i.title), cell(g.reason), cell(i.guid))
            }
            for (i in s.unwanted) bad += listOf(cell(s.name), null, cell(i.title), cell(say.word(R.string.ids_unwanted)), cell(i.guid))
        }
        return listOf(
            Table.Sheet(say.word(R.string.ids_sheet_all), listOf(40, 40, 60, 18, 12, 14), all, 3, filter = true),
            Table.Sheet(say.word(R.string.ids_sheet_bad), listOf(40, 60, 44, 54, 26), bad, 3, filter = true),
        )
    }

    companion object {
        private val REASONS = mapOf(
            "class" to R.string.ids_r_class,
            "predefined" to R.string.ids_r_predefined,
            "attribute_unknown" to R.string.ids_r_attribute_unknown,
            "no_attribute" to R.string.ids_r_no_attribute,
            "empty_attribute" to R.string.ids_r_no_attribute,
            "attribute_value" to R.string.ids_r_attribute_value,
            "no_set" to R.string.ids_r_no_set,
            "no_property" to R.string.ids_r_no_property,
            "no_value" to R.string.ids_r_no_value,
            "empty_property" to R.string.ids_r_no_value,
            "property_kind" to R.string.ids_r_property_kind,
            "data_type" to R.string.ids_r_data_type,
            "property_value" to R.string.ids_r_property_value,
            "no_classification" to R.string.ids_r_no_classification,
            "classification_value" to R.string.ids_r_classification_value,
            "no_material" to R.string.ids_r_no_material,
            "material_value" to R.string.ids_r_material_value,
            "not_part_of" to R.string.ids_r_not_part_of,
            "prohibited" to R.string.ids_r_prohibited,
        )

        /** What an element is a part of, one of its kind: the words of the classes are those of many. */
        private val WHOLES = mapOf("IFCBUILDINGSTOREY" to R.string.ifc_f_storey) +
            listOf("IFCSYSTEM", "IFCDISTRIBUTIONSYSTEM", "IFCDISTRIBUTIONCIRCUIT", "IFCBUILTSYSTEM", "IFCBUILDINGSYSTEM").associateWith { R.string.ids_system }

        /** What is wrong in the file itself. */
        private val PROBLEMS = mapOf(
            "draft" to R.string.ids_p_draft,
            "namespace" to R.string.ids_p_namespace,
            "no_applicability" to R.string.ids_p_no_applicability,
            "prohibited_with_requirements" to R.string.ids_p_prohibited,
            "missing" to R.string.ids_p_missing,
            "facet" to R.string.ids_p_facet,
            "restriction" to R.string.ids_p_facet,
            "cardinality" to R.string.ids_p_facet,
            "relation" to R.string.ids_p_facet,
            "length" to R.string.ids_p_facet,
            "pattern" to R.string.ids_p_pattern,
            "pattern_anchor" to R.string.ids_p_pattern_anchor,
            "other_version" to R.string.ids_p_other_version,
            "unknown_class" to R.string.ids_p_unknown_class,
            "no_predefined" to R.string.ids_p_no_predefined,
            "class_never" to R.string.ids_p_class_never,
            "attribute_unknown" to R.string.ids_p_attribute_unknown,
            "value_of_object" to R.string.ids_p_value_of_object,
            "signs_of_number" to R.string.ids_p_signs_of_number,
            "value_format" to R.string.ids_p_value_format,
            "unknown_type" to R.string.ids_p_unknown_type,
        )
    }
}
