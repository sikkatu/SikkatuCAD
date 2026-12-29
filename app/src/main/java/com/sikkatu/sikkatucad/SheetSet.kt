// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject

/**
 * What a person has said for the sheets of a model (`sheet_set` of the core): the words of the title block, and what the set
 * is made of. One flat object that is kept beside the sheets. What nobody has said stays out of the title block.
 */
class SheetWish(private val said: JSONObject) {

    private fun text(key: String): String = said.optString(key).trim()

    val lang: String get() = text("lang").ifEmpty { "ru" }

    /**
     * The fields of the title block; [names] is what the model calls itself, [last] what was written the time before in another
     * model, [sections] the letters of the sheets when they are several sets: each has a mark of its own.
     */
    fun stampFields(say: Say, names: JSONObject, last: JSONObject, sections: List<String> = emptyList()): List<FormField> {
        fun known(key: String) = if (said.has(key)) text(key) else last.optString(key).ifEmpty { names.optString(key) }
        return STAMP.flatMap { (key, word) ->
            if (key == "mark" && sections.size > 1) sections.map { FormField(MARK_OF + it, say(R.string.sh_mark_of, arrayOf(it)), FormField.Kind.TEXT, text(MARK_OF + it)) }
            else listOf(FormField(key, say.word(word), FormField.Kind.TEXT, known(key).ifEmpty { if (key == "stage") WORKING else "" }))
        }
    }

    /** [ready]: there are sheets of another program in the set. */
    fun contentFields(say: Say, names: JSONObject, ready: Boolean = false): List<FormField> = listOfNotNull(
        FormField("plans", say.word(R.string.sh_plans), FormField.Kind.FLAG, said.optBoolean("plans", true).toString()),
        FormField("own_plans", say.word(R.string.sh_own_plans), FormField.Kind.FLAG, said.optBoolean("own_plans").toString()).takeIf { ready || said.optBoolean("own_plans") },
        // what SIKKATU has reckoned it draws itself
        FormField("schemes", say.word(R.string.sh_schemes), FormField.Kind.FLAG, said.optBoolean("schemes", true).toString()).takeIf { names.optBoolean("bars") && !names.optBoolean("sikkatu") },
        FormField("formwork", say.word(R.string.sh_formwork), FormField.Kind.FLAG, said.optBoolean("formwork", true).toString()).takeIf { names.optBoolean("bars") && !names.optBoolean("sikkatu") },
        FormField("steel", say.word(R.string.sh_steel), FormField.Kind.FLAG, said.optBoolean("steel", true).toString()).takeIf { names.optBoolean("bars") && !names.optBoolean("sikkatu") },
        FormField("nodes", say.word(R.string.sh_nodes), FormField.Kind.FLAG, said.optBoolean("nodes", true).toString()).takeIf { names.optBoolean("bars") && !names.optBoolean("sikkatu") },
        FormField("embeds", say.word(R.string.sh_embeds), FormField.Kind.FLAG, said.optBoolean("embeds", true).toString()).takeIf { names.optBoolean("embeds") },
        FormField("bars", say.word(R.string.sh_bars), FormField.Kind.FLAG, said.optBoolean("bars", true).toString()).takeIf { names.optBoolean("bars") },
        FormField("scale", say.word(R.string.sh_scale), FormField.Kind.CHOICE, text("scale"), listOf("") + SCALES, listOf(say.word(R.string.sh_auto)) + SCALES.map { "1:$it" }),
        FormField("paper", say.word(R.string.pl_paper), FormField.Kind.CHOICE, text("paper"), listOf("") + PAPERS, listOf(say.word(R.string.sh_auto)) + PAPERS),
        FormField("lang", say.word(R.string.ifc_f_sheet_lang), FormField.Kind.CHOICE, lang, LANGS.map { it.first }, LANGS.map { it.second }),
        FormField("height", say.word(R.string.plan_height), FormField.Kind.NUMBER, text("height").ifEmpty { "1.2" }),
        FormField("zero", say.word(R.string.sh_zero), FormField.Kind.NUMBER, text("zero").ifEmpty { names.optDouble("zero").takeIf { it.isFinite() }?.let { EditForm.fmt(it) }.orEmpty() }),
        FormField("notes", say.word(R.string.sh_notes), FormField.Kind.TEXT, said.optString("notes")),
        FormField("documents", say.word(R.string.sh_documents), FormField.Kind.FLAG, said.optBoolean("documents").toString()),
    )

    /** The same with the answers of a form; an answer that was taken back is gone. */
    fun with(form: JSONObject, fields: List<FormField>): SheetWish {
        val out = JSONObject(said.toString())
        for (f in fields) if (form.has(f.key)) out.put(f.key, form.get(f.key)) else out.remove(f.key)
        return SheetWish(out)
    }

    /** The set of the reinforcement alone. */
    fun reinforcement(): SheetWish = SheetWish(JSONObject(said.toString()).put("plans", false).apply { REINFORCEMENT.forEach { put(it, true) } })

    /** What the title block of the organisation asks for and the program does not know, by tag. */
    fun withFields(form: JSONObject): SheetWish = SheetWish(JSONObject(said.toString()).put("fields", form))

    fun json(): JSONObject = JSONObject(said.toString())

    /** The words that the next model begins with: those of the office and not those of the house. */
    fun forNext(): JSONObject = JSONObject().apply { for (key in OFFICE) if (said.has(key)) put(key, text(key)) }

    /** [names]: what the core has told of the model. */
    fun request(names: JSONObject = JSONObject()): JSONObject {
        val stamp = JSONObject()
        for (key in listOf("code", "mark", "organisation", "customer")) text(key).takeIf { it.isNotEmpty() }?.let { stamp.put(key, it) }
        val marks = JSONObject()
        for (key in said.keys()) if (key.startsWith(MARK_OF)) text(key).takeIf { it.isNotEmpty() }?.let { marks.put(key.removePrefix(MARK_OF), it) }
        if (marks.length() > 0) stamp.put("marks", marks)
        // for these the core has words of its own: that a person has left one empty is said too
        for (key in listOf("object", "building", "stage")) if (said.has(key)) stamp.put(key, text(key))
        val roles = ROLES.getValue(if (lang in ROLES) lang else "en")
        val people = JSONArray()
        PEOPLE.forEachIndexed { i, key -> text(key).takeIf { it.isNotEmpty() }?.let { people.put(JSONObject().put("role", roles[i]).put("name", it)) } }
        if (people.length() > 0) stamp.put("people", people)
        said.optJSONObject("fields")?.let { stamp.put("fields", it) }
        val out = JSONObject().put("lang", lang).put("stamp", stamp)
        val kinds = (listOf("plans") + REINFORCEMENT).filterNot { names.optBoolean("sikkatu") && it in setOf("schemes", "formwork", "steel", "nodes") }
        out.put("what", JSONArray(listOf("general") + kinds.filter { said.optBoolean(it, true) }))
        for (key in listOf("scale", "height", "zero")) text(key).replace(',', '.').toDoubleOrNull()?.let { out.put(key, it) }
        text("paper").takeIf { it.isNotEmpty() }?.let { out.put("paper", it) }
        said.optString("notes").lines().map { it.trim() }.filter { it.isNotEmpty() }.takeIf { it.isNotEmpty() }?.let { out.put("notes", JSONArray(it)) }
        if (said.optBoolean("documents")) out.put("documents", true)
        // said as well when it was taken back: the sheets remember what was asked for the time before
        if (said.has("own_plans")) out.put("own_plans", said.optBoolean("own_plans"))
        return out
    }

    companion object {
        /** The letter of working drawings in a title block of ГОСТ Р 21.101. */
        private const val WORKING = "Р"

        /** The answer that is the mark of the sheets with a letter. */
        private const val MARK_OF = "mark_"

        /** What a set of the reinforcement is made of. */
        private val REINFORCEMENT = listOf("schemes", "formwork", "steel", "nodes", "embeds", "bars")

        private val STAMP = listOf(
            "code" to R.string.sh_code, "mark" to R.string.sh_mark, "object" to R.string.sh_object, "building" to R.string.sh_building, "stage" to R.string.sh_stage,
            "organisation" to R.string.sh_organisation, "drawn" to R.string.sh_drawn, "checked" to R.string.sh_checked, "standards" to R.string.sh_standards,
            "chief" to R.string.sh_chief, "customer" to R.string.sh_customer,
        )
        private val OFFICE = listOf("stage", "organisation", "drawn", "checked", "standards", "chief", "lang", "fields")
        private val PEOPLE = listOf("drawn", "checked", "standards", "chief")

        /** What the people are called in the title block, in the language of the sheets. */
        private val ROLES = mapOf(
            "ru" to listOf("Разраб.", "Проверил", "Н. контр.", "ГИП"),
            "en" to listOf("Drawn by", "Checked by", "Std. check", "Chief eng."),
            "zh" to listOf("设计", "校对", "标准化", "审定"),
            "es" to listOf("Elaboró", "Revisó", "Normas", "Aprobó"),
            "th" to listOf("เขียนแบบ", "ตรวจ", "มาตรฐาน", "อนุมัติ"),
        )
        private val SCALES = listOf("20", "25", "50", "75", "100", "200")
        private val PAPERS = listOf("A3", "A2", "A1", "A0")
        private val LANGS = listOf("ru" to "Русский", "en" to "English", "zh" to "中文", "es" to "Español", "th" to "ไทย")
    }
}

/** A key that sorts names as people count: sheet 2 stands before sheet 10. */
fun inOrder(name: String): String = Regex("\\d+").replace(name.lowercase()) { it.value.padStart(9, '0') }

/**
 * The place of a drawing of a set by the name of its file: the sheets by their numbers (`1-2-КЖ-10`), then the drawings of
 * the products by their marks (`1-2-КЖ.И-МН2`).
 */
fun placeInSet(file: String): String {
    val name = file.substringBeforeLast('.')
    val number = name.takeLastWhile { it.isDigit() }
    val product = number.isNotEmpty() && name.dropLast(number.length).lastOrNull()?.isLetter() == true
    return if (product) "1" + inOrder(name) else "0" + number.padStart(9, '0') + name
}

/** The reply of `sheet_set` in the words of the screen. */
class SheetList(reply: JSONObject, private val say: Say) {

    /** [no]: its number, of the drawing of a product its mark; [set]: the set it is in, when there are several. */
    class Sheet(val set: String?, val no: String, val title: String, val file: String, val old: String?, val stale: Boolean, val state: String?, val byHand: String?, val problems: List<String>, val ready: Boolean,
        /** Of a ready sheet: the file that it was taken from, and the hash of that file. */
        val from: String? = null, val sha: String? = null)

    private val all = VersionChanges.objects(reply.optJSONArray("sheets"))

    /** The graphs of the title block that are empty on every sheet: they are told once. */
    private val missing: List<String> = all.map { emptyGraphs(it) }.reduceOrNull { a, b -> a.filter { it in b } }.orEmpty()
    val emptyEverywhere: String? = missing.takeIf { it.isNotEmpty() }?.let { g -> s(R.string.sh_p_graph, g.map { graph(it) }.distinct().joinToString()) }

    /** The letters of the sheets when they are several sets, and what each of these is called. */
    private val sets: List<JSONObject> = VersionChanges.objects(reply.optJSONArray("sets")).takeIf { it.size > 1 }.orEmpty()
    val sections: List<String> = sets.map { it.optString("letter") }

    val sheets: List<Sheet> = all.map { sheet(it) }
    val stale: Boolean get() = sheets.any { it.stale }
    val problems: Int get() = sheets.sumOf { it.problems.size }

    /** Whether every bar of the model is on a drawing. */
    val bars: String? = reply.optJSONObject("bars")?.let { b ->
        val (all, drawn) = b.optInt("total") to b.optInt("drawn")
        if (drawn == all) s(R.string.sh_bars_all, all) else s(R.string.sh_bars_some, drawn, all)
    }

    /** Sheets of the time before that the model has nothing for any more. */
    val gone: List<String> = VersionChanges.strings(reply.optJSONArray("gone"))

    /** The storeys whose plan another program has drawn: the files. */
    val readyPlans: List<String> = VersionChanges.objects(reply.optJSONArray("ready_plans")).map { it.optString("from").substringBeforeLast('.') }

    /** Of the sheets that lie beside the model, by file and hash, those that are not in the set as they are now. */
    fun missing(beside: List<JSONObject>): List<String> = beside.filter { b -> sheets.none { it.from == b.optString("file") && it.sha == b.optString("sha") } }.map { it.optString("file") }

    private fun s(id: Int, vararg a: Any): String = say(id, arrayOf(*a))

    private fun sheet(o: JSONObject): Sheet {
        val scale = o.optDouble("scale", 1.0)
        val title = listOfNotNull(o.optString("name"), o.optString("paper"), if (scale > 1.0) "1:" + AppLanguage.formatNumber(scale, 1, minDecimals = 0) else null).joinToString(" · ")
        val state = o.optString("state")
        val was = VersionChanges.strings(o.optJSONArray("words_before"))
        val now = VersionChanges.strings(o.optJSONArray("words_now"))
        val told = when (state) {
            "changed" -> if (was.isEmpty() && now.isEmpty()) s(R.string.sh_stale) else s(R.string.sh_stale_words, few(was), few(now))
            "new" -> s(R.string.sh_new)
            else -> null
        }
        val from = VersionChanges.text(o, "from")?.let { s(R.string.sh_ready_from, it) }
        val older = if (o.optBoolean("other_house")) s(R.string.sh_other_house) else outdated(VersionChanges.objects(o.optJSONArray("outdated")))
        val other = VersionChanges.strings(o.optJSONArray("other_words")).takeIf { it.isNotEmpty() }?.let { g -> s(R.string.sh_ready_other, g.map { graph(it) }.distinct().joinToString()) }
        val hand = o.optJSONObject("by_hand")
        val parts = listOf("added" to R.string.sh_hand_added, "changed" to R.string.sh_hand_changed, "deleted" to R.string.sh_hand_deleted).mapNotNull { (k, w) -> hand?.optInt(k)?.takeIf { it > 0 }?.let { s(w, it) } }
        val look = VersionChanges.objects(hand?.optJSONArray("doubtful")).map { s(R.string.sh_doubtful, it.optString("text")) }
        val lost = hand?.optInt("dropped") ?: 0
        val problems = VersionChanges.objects(o.optJSONArray("problems")).filterNot { it.optString("code") == "empty_graph" && it.optString("graph") in missing }.mapNotNull { problem(it) }.distinct()
        val set = sets.firstOrNull { it.optString("mark") == o.optString("set") }?.let { s(R.string.sh_set, it.optString("designation").ifEmpty { it.optString("mark") }) }
        return Sheet(
            set,
            if (o.optString("kind") == "product") o.optString("file").substringBeforeLast('.').substringAfterLast('-') else o.optInt("no").toString(), title, o.optString("file"), VersionChanges.text(o, "old"), state == "changed" || state == "new", told,
            if (parts.isEmpty()) from else s(R.string.sh_by_hand, parts.joinToString()), listOfNotNull(older, other) + look + (if (lost > 0) listOf(s(R.string.sh_dropped, lost)) else emptyList()) + problems, from != null,
            VersionChanges.text(o, "from"), VersionChanges.text(o, "sha"),
        )
    }

    /** What a ready sheet shows otherwise than the model has it now. */
    private fun outdated(list: List<JSONObject>): String? {
        if (list.isEmpty()) return null
        val parts = listOf("moved" to R.string.sh_out_moved, "gone" to R.string.sh_out_gone, "new" to R.string.sh_out_new).mapNotNull { (how, word) ->
            val names = list.filter { it.optString("how") == how }.map { VersionChanges.text(it, "name") ?: "?" }.sortedBy { inOrder(it) }
            // several windows have one mark
            names.groupingBy { it }.eachCount().map { (n, k) -> if (k > 1) "$n ×$k" else n }.takeIf { it.isNotEmpty() }?.let { s(word, few(it)) }
        }
        return s(R.string.sh_outdated, parts.joinToString(" "))
    }

    private fun emptyGraphs(o: JSONObject): List<String> = VersionChanges.objects(o.optJSONArray("problems")).filter { it.optString("code") == "empty_graph" }.map { it.optString("graph") }

    private fun graph(number: String): String = GRAPHS[number]?.let { say.word(it) } ?: number

    /** The first of many words, for a line. */
    private fun few(list: List<String>): String = if (list.isEmpty()) "–" else list.take(FEW).joinToString() + if (list.size > FEW) " …" else ""

    private fun problem(o: JSONObject): String? {
        val text = o.optString("text")
        fun graph() = graph(o.optString("graph"))
        return when (o.optString("code")) {
            "word_on_word" -> s(R.string.sh_p_words, text, o.optString("other"))
            "word_outside" -> s(R.string.sh_p_outside, text)
            "empty_view" -> s(R.string.sh_p_empty)
            "room_no_name" -> if (text.isEmpty() || text == "null") s(R.string.sh_p_room) else s(R.string.sh_p_room_name, text)
            "room_no_area" -> s(R.string.sh_p_room_area)
            "opening_no_mark" -> s(R.string.sh_p_mark)
            "opening_no_size" -> s(R.string.sh_p_size, text)
            "no_such_sheet" -> s(R.string.sh_p_reference, o.optString("sheet"))
            "empty_graph" -> s(R.string.sh_p_graph, graph())
            "graph_too_long" -> s(R.string.sh_p_long, graph())
            "no_title_block" -> s(R.string.sh_p_block)
            "no_frame" -> s(R.string.sh_p_frame)
            "other_block" -> s(R.string.sh_p_other)
            else -> null
        }
    }

    companion object {
        private const val FEW = 6
        private val GRAPHS = mapOf(
            "1" to R.string.sh_code, "2" to R.string.sh_object, "3" to R.string.sh_building, "4" to R.string.sh_g_name, "5" to R.string.sh_g_name, "6" to R.string.sh_stage,
            "7" to R.string.sh_g_number, "9" to R.string.sh_organisation, "11.1" to R.string.sh_drawn, "24" to R.string.sh_g_mass, "25" to R.string.sh_scale, "27" to R.string.sh_customer,
        )
    }
}
