// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.OutputStream

/** The elements whose bars are tied, in the order that the house is built (`site`), as lines for a person; plain Kotlin. */
class SiteList(private val reply: JSONObject, private val say: Say) {
    /** [guid]: the element that a touch opens. */
    class Line(val text: String, val heading: Boolean = false, val guid: String? = null)

    val elements: List<JSONObject> = VersionChanges.objects(reply.optJSONArray("elements"))

    /** The element that [guid] is a body of. */
    fun of(guid: String?): JSONObject? = guid?.let { g -> elements.firstOrNull { g in VersionChanges.strings(it.optJSONArray("guids")) } }

    fun lines(): List<Line> {
        val t = Tally(reply.optJSONObject("tally"))
        val out = arrayListOf(Line(say(R.string.site_total, arrayOf(n(elements.size), n(t.ok), n(t.wrong), n(t.left + t.old))), heading = true))
        // where a mistake costs most comes first
        for (e in elements) for (d in VersionChanges.objects(e.optJSONArray("danger"))) {
            out += Line("\u26A0 ${e.optString("title")}. ${d.optString("text")}", guid = first(e))
        }
        MissingBars.said(reply, say)?.let { out += Line("\u26A0 $it") }
        strength(reply, say)?.let { out += Line("\u26A0 $it") }
        reply.optJSONObject("loose")?.let { out += Line("\u26A0 " + say(R.string.site_loose, arrayOf(n(it.optInt("count"))))) }
        for (e in elements) out += Line(listOf(title(e), row(e)).joinToString("\n"), guid = first(e))
        return out
    }

    private fun row(e: JSONObject): String {
        val bars = say(R.string.site_row, arrayOf(n(e.optInt("bars")), AppLanguage.formatNumber(e.optDouble("mass", 0.0), 1)))
        // where a mistake leaves little it is worth a second look before anything is opened
        val least = e.optDouble("least").takeIf { it < DELICATE }?.let { say(R.string.site_least, arrayOf(AppLanguage.formatNumber(it, 2))) }
        return listOfNotNull(bars, least, Tally(e.optJSONObject("tally")).said(say)).joinToString("; ")
    }

    companion object {
        private const val NAMES = 3

        /** Under so many times the loads after a mistake an element is told in the list. */
        private const val DELICATE = 1.5

        private fun n(x: Int) = AppLanguage.formatNumber(x.toDouble(), 0)

        fun first(e: JSONObject): String? = VersionChanges.strings(e.optJSONArray("guids")).firstOrNull()

        /** "Slab S1 · slb-1, slb-2 · Floor 2": of a long list of names the first ones. */
        fun title(e: JSONObject): String {
            val names = VersionChanges.strings(e.optJSONArray("names"))
            val few = names.take(NAMES).joinToString(", ") + if (names.size > NAMES) "\u2026" else ""
            return listOf(e.optString("title"), few, VersionChanges.text(e, "storey").orEmpty()).filter { it.isNotEmpty() }.joinToString(" \u00B7 ")
        }

        /** What is wrong with the file of the calculation beside the model; null: nothing, or there is none. */
        fun strength(o: JSONObject, say: Say): String? = when (o.optString("strength")) {
            "changed" -> say.word(R.string.site_changed)
            "unread" -> say.word(R.string.site_unread)
            else -> null
        }
    }
}

/** How many checks of an element are right, wrong, answered for another state of the model, and not answered. */
class Tally(o: JSONObject?) {
    val all = o?.optInt("all") ?: 0
    val ok = o?.optInt("ok") ?: 0
    val wrong = o?.optInt("wrong") ?: 0
    val old = o?.optInt("old") ?: 0
    val left = o?.optInt("left") ?: 0

    /** Null while nobody has looked at anything. */
    fun said(say: Say): String? {
        fun n(x: Int) = AppLanguage.formatNumber(x.toDouble(), 0)
        if (left == all) return null
        if (ok == all) return say.word(R.string.site_all_right)
        return listOfNotNull(say(R.string.site_state, arrayOf(n(ok), n(wrong), n(left))), if (old > 0) say(R.string.site_old, arrayOf(n(old))) else null).joinToString("; ")
    }
}

/** An element with its steps and checks (`site` with a `guid`). */
class SiteElement(val o: JSONObject, private val say: Say) {
    val guid: String = SiteList.first(o).orEmpty()
    val title: String get() = o.optString("title")
    val concrete: List<String> = VersionChanges.strings(o.optJSONArray("guids"))
    val steps: List<JSONObject> = VersionChanges.objects(o.optJSONArray("steps"))
    val checks: List<JSONObject> = VersionChanges.objects(o.optJSONArray("checks"))
    val dangers: List<String> = VersionChanges.objects(o.optJSONArray("danger")).map { it.optString("text") } +
        listOfNotNull(VersionChanges.text(o.optJSONObject("same_mark") ?: JSONObject(), "text"), MissingBars.said(o, say), SiteList.strength(o, say))

    /** What each mistake in this element costs, the worst first. */
    val mistakes: List<String> = VersionChanges.objects(o.optJSONArray("mistakes")).map { it.optString("text") }
    val tally = Tally(o.optJSONObject("tally"))
    val box: List<DoubleArray>? = o.optJSONArray("box")?.let { b -> List(2) { i -> point(b.getJSONArray(i)) } }

    private fun point(a: JSONArray) = DoubleArray(3) { a.getDouble(it) }

    /** The bars that step [i] puts in, and those of the steps before it. */
    fun now(i: Int): List<String> = VersionChanges.strings(steps[i].optJSONArray("guids"))
    fun before(i: Int): List<String> = (0 until i).flatMap { now(it) }

    /** The end that the stirrups of a beam are measured from. */
    fun zero(i: Int): DoubleArray? = steps[i].optJSONArray("zero")?.let(::point)

    /** The colours of step [i]: its bars bright, those that lie there already grey, the concrete a shadow, nothing else. */
    fun colours(i: Int): JSONObject = JSONObject().put("color_by", "none").put("dim_others", false)
        .put("filter", JSONObject().put("isolate_guids", JSONArray(concrete + before(i) + now(i))).put("pale_guids", JSONArray(concrete)))
        .put("highlight", JSONArray().put(lit(before(i), LAID)).put(lit(now(i), NOW)))

    private fun lit(guids: List<String>, colour: String) = JSONObject().put("guids", JSONArray(guids)).put("color", colour)

    fun stepTitle(i: Int): String = say(R.string.site_step, arrayOf(title, i + 1, steps.size, steps[i].optString("title")))

    fun lines(i: Int): List<String> = VersionChanges.strings(steps[i].optJSONArray("lines"))

    /** What the card says of step [i]: what is done, and the first of what is taken. */
    fun hint(i: Int): String {
        val l = lines(i)
        return (listOf(steps[i].optString("text")) + l.take(MOST) + if (l.size > MOST) listOf("\u2026") else emptyList()).joinToString("\n")
    }

    /** A check as a line: what was answered, what is looked at and by which numbers. */
    fun line(c: JSONObject): String {
        val state = c.optJSONObject("answer")?.optString("state")
        val mark = when (state) { "ok" -> "\u2713 "; "wrong" -> "\u2717 "; "old" -> "\u26A0 "; else -> "\u25CB " }
        val head = listOfNotNull(c.optString("title"), if (c.optBoolean("twice")) say.word(R.string.site_twice) else null, if (state == "old") say.word(R.string.site_since) else null)
        return mark + head.joinToString(". ") + "\n" + VersionChanges.strings(c.optJSONArray("want")).joinToString("\n")
    }

    /** The first check that has no answer yet, or whose answer is of another state of the model. */
    fun next(): JSONObject? = checks.firstOrNull { it.optJSONObject("answer")?.optString("state").let { s -> s == null || s == "old" } }

    /** The note that the answer to a check is. */
    fun noteOf(what: String): String? = checks.firstOrNull { it.optString("what") == what }?.optJSONObject("answer")?.optString("note")

    companion object {
        /** So many lines of what is taken fit on the card. */
        const val MOST = 5
        const val NOW = "#d84315"
        const val LAID = "#78909c"
    }
}

/** The bars on the site: how an element is tied step by step, what is looked at before the concrete comes, and the report. */
class SiteScreen(private val host: ModelQuestions.Host, private val model: String, private val save: (extension: String, ending: String, write: (OutputStream) -> Unit) -> Unit) {
    private val screen get() = host.screen
    private val say: Say = { id, args -> screen.getString(id, *args) }

    /** [selected]: the element that is selected on the screen; its bars are asked for at once. */
    fun ask(selected: String? = null) {
        host.read("site", { put("lang", AppLanguage.current).put("max_reply_bytes", 0) }, busy = screen.getString(R.string.site_busy)) { r ->
            val list = SiteList(r, say)
            val own = list.of(selected)?.let { SiteList.first(it) }
            when {
                list.elements.isEmpty() -> host.say(listOfNotNull(screen.getString(R.string.site_none), MissingBars.said(r, say)).joinToString(". "))
                own != null -> open(own)
                else -> show(list)
            }
        }
    }

    private fun show(list: SiteList) {
        val lines = list.lines()
        AlertDialog.Builder(screen)
            .setTitle(R.string.site_title)
            .setAdapter(CadUi.dialogItems(screen, lines.map { CadUi.headed(it.text, it.heading) })) { _, i -> lines[i].guid?.let { open(it) } ?: show(list) }
            .setPositiveButton(R.string.site_report) { _, _ -> report(null, steps = false) }
            .setNeutralButton(R.string.site_steps_pdf) { _, _ -> report(null, steps = true) }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun open(guid: String) = host.read("site", { put("guid", guid).put("lang", AppLanguage.current).put("max_reply_bytes", 0) }) { menu(SiteElement(it, say)) }

    /** What there is to do with an element. */
    private fun menu(e: SiteElement) {
        val t = e.tally
        val rows = e.dangers.map { "\u26A0 $it" to { menu(e) } } + listOfNotNull(
            screen.getString(R.string.site_steps, e.steps.size) to { step(e, 0) },
            screen.getString(R.string.site_checks, t.left + t.old, t.all) to { checks(e) },
            if (e.mistakes.isEmpty()) null else screen.getString(R.string.results_mistakes_here).trimEnd(':', '：') to { mistakes(e) },
            screen.getString(R.string.site_show) to { host.showBars(e.before(e.steps.size), null, SiteList.title(e.o)) },
            screen.getString(R.string.site_report) to { report(e.guid, steps = false) },
            screen.getString(R.string.site_steps_pdf) to { report(e.guid, steps = true) },
        )
        choose(SiteList.title(e.o), rows).setNeutralButton(R.string.barc_back) { _, _ -> ask() }.show()
    }

    private fun mistakes(e: SiteElement) {
        choose(e.title, e.mistakes.map { it to { mistakes(e) } }).setNeutralButton(R.string.barc_back) { _, _ -> menu(e) }.show()
    }

    private fun choose(title: String, rows: List<Pair<String, () -> Unit>>) = AlertDialog.Builder(screen)
        .setTitle(title)
        .setAdapter(CadUi.dialogItems(screen, rows.map { it.first })) { _, i -> rows[i].second() }
        .setNegativeButton(R.string.s0134, null)

    /** Step [i]: its bars are bright on the model, the card says what is done and what is taken. */
    private fun step(e: SiteElement, i: Int): Unit = host.look(e.colours(i), e.box.takeIf { i == 0 }) {
        // the end that the stirrups of a beam are measured from has a post on it
        host.shape(e.zero(i)?.let { listOf(doubleArrayOf(it[0], it[1], it[2] + POST), it) }, THICK, THICK)
        val buttons = listOfNotNull(
            if (i > 0) LivePanel.Step(screen.getString(R.string.site_back), R.string.site_back) { step(e, i - 1) } else null,
            if (i + 1 < e.steps.size) LivePanel.Step(screen.getString(R.string.site_next), R.string.site_next, CadUi.Look.PRIMARY) { step(e, i + 1) } else null,
            if (e.lines(i).size > SiteElement.MOST) LivePanel.Step(screen.getString(R.string.site_take), R.string.site_take) { take(e, i) } else null,
        )
        host.card(e.stepTitle(i), e.hint(i), buttons, screen.getString(R.string.site_to_checks), onCancel = { host.look(null, null) }) {
            host.endCard()
            host.look(null, null)
            checks(e)
        }
    }

    private fun take(e: SiteElement, i: Int) {
        AlertDialog.Builder(screen)
            .setTitle(e.stepTitle(i))
            .setAdapter(CadUi.dialogItems(screen, e.lines(i)), null)
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun checks(e: SiteElement) {
        val rows = e.dangers.map { "\u26A0 $it" to { checks(e) } } + e.checks.map { c -> e.line(c) to { check(e, c) } }
        choose(e.title, rows)
            .setPositiveButton(R.string.site_report) { _, _ -> report(e.guid, steps = false) }
            .setNeutralButton(R.string.barc_back) { _, _ -> menu(e) }
            .show()
    }

    /** One thing to look at: the numbers of the model, how they are measured, and what was found. */
    private fun check(e: SiteElement, c: JSONObject) {
        val what = c.optString("what")
        val note = e.noteOf(what)
        val wanted = (VersionChanges.strings(c.optJSONArray("want")) + c.optString("how") + c.optString("by") + c.optJSONObject("price")?.optString("text").orEmpty()).filter { it.isNotEmpty() }.joinToString("\n")
        val rows = listOfNotNull<Pair<String, () -> Unit>>(
            wanted to { check(e, c) },
            "\u2713 " + screen.getString(R.string.site_right) to { answer(e, what, "ok") { next(it) } },
            "\u2717 " + screen.getString(R.string.site_wrong) to { answer(e, what, "wrong") { now -> checks(now); now.noteOf(what)?.let { host.openNote(it) } } },
            note?.let { screen.getString(R.string.site_note) to { host.openNote(it) } },
            note?.let { screen.getString(R.string.site_clear) to { answer(e, what, "none") { checks(it) } } },
        )
        choose(e.title + ". " + c.optString("title"), rows).setNeutralButton(R.string.barc_back) { _, _ -> checks(e) }.show()
    }

    /** After one that is right the next one that nobody has looked at; the list when there is none. */
    private fun next(e: SiteElement) = e.next()?.let { check(e, it) } ?: checks(e)

    private fun answer(e: SiteElement, what: String, says: String, then: (SiteElement) -> Unit) = host.read("site_answer", {
        put("guid", e.guid).put("check", what).put("answer", says).put("lang", AppLanguage.current).put("max_reply_bytes", 0)
        NoteAuthor.name(screen)?.takeIf { it.isNotBlank() }?.let { put("author", it) }
    }) { then(SiteElement(it, say)) }

    /** The report of an element, or of all of them, on its way to the file that the person chooses. */
    private fun report(guid: String?, steps: Boolean) {
        val made = File(screen.cacheDir, "site_report.pdf")
        host.read("site_report", {
            guid?.let { put("guids", JSONArray().put(it)) }
            put("steps", steps).put("checks", !steps).put("title", model).put("lang", AppLanguage.current).put("path", made.path)
        }, busy = screen.getString(R.string.site_busy_pdf)) { save("pdf", if (steps) "_steps.pdf" else "_checks.pdf") { out -> made.inputStream().use { it.copyTo(out) } } }
    }

    private companion object {
        /** The post over the end of a beam, metres. */
        const val POST = 0.4
        const val THICK = 0.03
    }
}
