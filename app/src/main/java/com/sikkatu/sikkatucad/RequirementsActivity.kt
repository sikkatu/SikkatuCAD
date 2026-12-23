// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.net.Uri
import android.os.Bundle
import android.text.SpannableStringBuilder
import android.view.View
import android.widget.LinearLayout
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/**
 * The open model against a file of requirements (IDS of buildingSMART, `ids_check` of the core): what a client asks of a
 * model, requirement by requirement, and the elements that lack it. What is missing can be given to all of them at once.
 */
class RequirementsActivity : PictureListActivity() {

    override val screenTitle: Int get() = R.string.ids_title
    override val exportName: String get() = "requirements"

    /** The file as it was read, and whether it is the one that the app brings along. */
    private var file: String? = null
    private var basic = false
    private var found: IdsReport? = null
    private var body: VersionPicture.Meshes? = null

    /** The requirements that are met are seen as well. */
    private var everything = false
    private var open: Int? = null
    private val rows = HashMap<Int, LinearLayout>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val again = otherOf(savedInstanceState)
        when {
            again != null -> chosenFile(again.first, again.second)
            savedInstanceState?.getBoolean(STATE_BASIC) == true -> takeBasic()
            else -> showChoice(getString(R.string.ids_choose, title))
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(STATE_BASIC, basic)
    }

    // ---------------------------------------------------------------- the file

    override fun fits(name: String): Boolean = name.substringAfterLast('.', "").lowercase() in setOf("ids", "xml")

    private fun showChoice(why: String) {
        found = null
        file = null
        basic = false
        heading.text = "${getString(screenTitle)} · $title"
        tell(why)
        column.removeAllViews()
        rows.clear()
        scroll.scrollTo(0, 0)
        column.addView(CadUi.pill(this, getString(R.string.ids_pick), CadUi.Look.PRIMARY, Glyph(R.drawable.ic_folder, R.string.ids_pick)) { pick.launch(arrayOf("*/*")) })
        column.addView(CadUi.listRow(this, getString(R.string.ids_basic) + "\n" + getString(R.string.ids_basic_about)) { takeBasic() }.apply { maxLines = Int.MAX_VALUE })
        offerFiles { file == null }
    }

    private fun takeBasic() {
        other = null
        basic = true
        otherName = getString(R.string.ids_basic)
        file = BasicRequirements.text(say)
        check()
    }

    override fun chosenFile(uri: Uri, name: String) {
        if (!fits(name)) return note(getString(R.string.ids_wrong_kind))
        other = uri
        otherName = name
        basic = false
        tell(getString(R.string.ids_busy))
        column.removeAllViews()
        worker.execute {
            val got = runCatching {
                val input = SceneLoader.apiFileOf(this, uri)?.inputStream() ?: contentResolver.openInputStream(uri) ?: error("cannot read $uri")
                val bytes = input.use { it.readBytes() }.also { require(it.size <= MOST_BYTES) { getString(R.string.ids_too_large) } }
                // XML is in UTF-8, or in UTF-16 with a mark at its beginning
                val wide = bytes.size > 1 && (bytes[0].toInt() and 0xFF) + (bytes[1].toInt() and 0xFF) == 0xFF + 0xFE
                bytes.toString(if (wide) Charsets.UTF_16 else Charsets.UTF_8)
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess {
                    file = it
                    check()
                }.onFailure { failed(DrawingEditor.message(it)) }
            }
        }
    }

    private fun failed(why: String) {
        other = null
        showChoice(why)
    }

    // ---------------------------------------------------------------- the check

    private fun request(op: String, more: JSONObject.() -> Unit = {}): JSONObject =
        CadBridge.call(mine, JSONObject().put("op", op).put("max_reply_bytes", 0).apply(more)).getOrThrow()

    private fun check(then: (IdsReport) -> Unit = {}) {
        val words = file ?: return
        tell(getString(R.string.ids_busy))
        heading.text = "$title · $otherName"
        column.removeAllViews()
        rows.clear()
        worker.execute {
            val got = runCatching { IdsReport(request("ids_check") { put("text", words).put("limit", MOST_ITEMS) }, say) to meshes(mine) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { (report, model) ->
                    val first = found == null
                    found = report
                    body = model
                    if (open !in report.specs.indices) open = null
                    showList()
                    paint(null, keepView = !first)
                    then(report)
                }.onFailure { failed(DrawingEditor.message(it)) }
            }
        }
    }

    /** What fails in red: all of it, or the elements of [items]; with [items] the picture goes to them. */
    private fun paint(items: List<String>?, keepView: Boolean) {
        val model = body ?: return
        val report = found ?: return
        val red = items ?: (open?.let { report.specs[it].guids } ?: report.specs.flatMap { it.guids })
        val marks = red.associateWith { VersionPicture.REMOVED }
        worker.execute {
            val made = runCatching { VersionPicture.marked(listOf(model), marks) }
            runOnUiThread {
                if (isDestroyed || body !== model) return@runOnUiThread
                made.onSuccess {
                    tell(null)
                    show(it, keepView)
                    if (items != null) boxOf(it, items)?.let { b -> goTo(b, items.take(1)) }
                }.onFailure { tell(DrawingEditor.message(it)) }
            }
        }
    }

    /** Around the elements [guids], in the world. */
    private fun boxOf(model: MeshModel, guids: List<String>): DoubleArray? {
        val all = guids.mapNotNull { g -> model.idOf(g)?.let { model.element(it) } }
        if (all.isEmpty()) return null
        return DoubleArray(6) { i -> model.centre[i % 3] + if (i < 3) all.minOf { it.lo[i] } else all.maxOf { it.hi[i - 3] } }
    }

    // ---------------------------------------------------------------- the list

    private fun colorOf(s: IdsReport.Status): Int? = when (s) {
        IdsReport.Status.FAIL -> VersionPicture.REMOVED
        IdsReport.Status.INVALID -> VersionPicture.CHANGED
        IdsReport.Status.PASS -> VersionPicture.ADDED
        IdsReport.Status.NONE -> null
    }

    private fun showList() {
        val report = found ?: return
        column.removeAllViews()
        rows.clear()
        scroll.scrollTo(0, 0)
        column.addView(caption(report.title.ifEmpty { otherName }, 16f))
        if (report.about.isNotEmpty()) column.addView(caption(report.about))
        val legend = SpannableStringBuilder()
        for (s in IdsReport.Status.entries) {
            val n = report.count(s)
            if (n == 0) continue
            if (legend.isNotEmpty()) legend.append("   ")
            val text = "${s.sign} ${getString(s.word)}: $n"
            colorOf(s)?.let { colored(legend, text, it) } ?: legend.append(text)
        }
        column.addView(caption(legend))
        for (p in report.problems) column.addView(caption("⚠ $p"))
        column.newGroup()
        val met = report.count(IdsReport.Status.PASS) + report.count(IdsReport.Status.NONE)
        if (met in 1 until report.specs.size) column.addView(CadUi.pill(this, getString(R.string.ids_all), if (everything) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) {
            everything = !everything
            showList()
        })
        column.addView(saveButton("requirements") { report.sheets(getString(screenTitle), title) })
        if (report.specs.any { it.guids.isNotEmpty() }) column.addView(CadUi.pill(this, getString(R.string.ids_notes)) { addNotes() })
        if (basic) column.addView(CadUi.pill(this, getString(R.string.ids_share)) { share() })
        column.addView(CadUi.pill(this, getString(R.string.ids_other), glyph = Glyph(R.drawable.ic_folder, R.string.ids_pick)) {
            other = null
            showChoice(getString(R.string.ids_choose, title))
        })
        // with nothing left to put right, what is met is all there is to see
        val shown = report.specs.indices.filter { everything || met == report.specs.size || report.specs[it].status == IdsReport.Status.FAIL || report.specs[it].status == IdsReport.Status.INVALID }
        GrowingRows(column, shown.size) { k ->
            LinearLayout(this).apply {
                orientation = LinearLayout.VERTICAL
                rows[shown[k]] = this
                fill(this, shown[k])
            }
        }
    }

    /** A requirement of the file; the one that is open tells what is asked for, who lacks it, and has the repairs. */
    private fun fill(into: LinearLayout, i: Int) {
        val s = found?.specs?.get(i) ?: return
        val isOpen = i == open
        val text = SpannableStringBuilder()
        val name = "${s.status.sign} ${s.name}"
        colorOf(s.status)?.let { colored(text, name, it, bold = true) } ?: text.append(name)
        if (s.status != IdsReport.Status.INVALID) text.append('\n').append(
            if (s.applicable == 0) getString(R.string.ids_nothing, s.about) else getString(R.string.ids_numbers, s.about, s.applicable, s.failed),
        )
        s.problems.forEach { text.append("\n⚠ ").append(it) }
        if (isOpen) s.notes.forEach { text.append('\n').append(it) }
        val words = CadUi.listRow(this, "") { choose(if (isOpen) null else i) }
        words.maxLines = Int.MAX_VALUE
        words.ellipsize = null
        words.text = text
        words.isSelected = isOpen
        into.removeAllViews()
        into.addView(words)
        if (!isOpen) return
        val more = SideColumn(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(10), 0, 0, dp(6))
        }
        into.addView(more)
        for (r in s.requirements) {
            more.addView(caption((if (s.status == IdsReport.Status.INVALID || s.applicable == 0) "" else if (r.failed == 0) "✔ " else "✖ ") + r.text))
            for (g in r.groups) more.addView(groupRow(g))
        }
        if (s.unwanted.isNotEmpty()) more.addView(itemsRow(getString(R.string.ids_unwanted), s.unwanted.size, s.unwanted))
    }

    private fun groupRow(g: IdsReport.Group): View = SideColumn(this).apply {
        orientation = LinearLayout.VERTICAL
        addView(itemsRow(g.reason, g.count, g.items))
        val fix = g.fix
        if (fix != null && g.items.any { it.guid != null }) addView(CadUi.pill(this@RequirementsActivity, getString(R.string.ids_fix, fix.name, g.count), CadUi.Look.PRIMARY) { askValue(g, fix) })
    }

    private fun itemsRow(reason: String, count: Int, items: List<IdsReport.Item>): View {
        val some = items.take(TOLD).joinToString("\n") { "· " + it.title }
        val rest = if (count > TOLD) "\n" + getString(R.string.cmp_more, count - TOLD) else ""
        return CadUi.listRow(this, resources.getQuantityString(R.plurals.ids_group, count, reason, count) + "\n" + some + rest) { paint(items.mapNotNull { it.guid }, keepView = true) }.apply {
            maxLines = Int.MAX_VALUE
            ellipsize = null
        }
    }

    private fun choose(i: Int?) {
        val before = open
        open = i
        for (x in listOfNotNull(before, i)) rows[x]?.let { fill(it, x) }
        paint(null, keepView = true)
    }

    // ---------------------------------------------------------------- what is done with it

    /** A value for all elements of a group: one of those that the file allows, or what the person writes. */
    private fun askValue(g: IdsReport.Group, fix: IdsReport.Fix) {
        val key = "value"
        fun shown(v: Any): String = when (v) {
            is Boolean -> getString(if (v) R.string.cmp_yes else R.string.cmp_no)
            is Number -> DrawingUnits.number(v.toDouble() / fix.factor, 6) + fix.unit?.let { " $it" }.orEmpty()
            else -> v.toString()
        }
        val choices: List<Any> = fix.values.ifEmpty { if (fix.kind == "boolean") listOf(true, false) else emptyList() }
        val label = fix.params.optString("pset").ifEmpty { null }?.let { "$it · ${fix.name}" } ?: fix.name
        val field = when {
            choices.isNotEmpty() -> FormField(key, label, FormField.Kind.CHOICE, "0", choices.indices.map { it.toString() }, choices.map { shown(it) })
            fix.kind == "number" -> FormField(key, label + fix.unit?.let { ", $it" }.orEmpty(), FormField.Kind.NUMBER, "")
            fix.kind == "integer" -> FormField(key, label, FormField.Kind.INT, "")
            else -> FormField(key, label, FormField.Kind.TEXT, "")
        }
        val form = EditForm(this, listOf(field))
        val guids = g.items.mapNotNull { it.guid }
        FormDialog.show(this, resources.getQuantityString(R.plurals.ids_fix_title, guids.size, guids.size), form, getString(R.string.ed_apply), getString(R.string.s0134), g.reason) {
            form.collect().onSuccess { answer ->
                val value: Any? = when {
                    choices.isNotEmpty() -> choices.getOrNull(answer.optString(key).toIntOrNull() ?: 0)
                    fix.kind == "number" -> if (answer.has(key)) answer.optDouble(key) * fix.factor else null
                    fix.kind == "integer" -> if (answer.has(key)) answer.optLong(key) else null
                    else -> answer.optString(key).trim().ifEmpty { null }
                }
                if (value == null) note(getString(R.string.ids_no_value)) else repair(guids, fix, value)
            }.onFailure { note(getString(R.string.ed_bad_number, it.message.orEmpty())) }
        }
    }

    /** One step of the history for each thousand of elements; those that refuse stay as they are and are counted. */
    private fun repair(guids: List<String>, fix: IdsReport.Fix, value: Any) {
        tell(getString(R.string.ids_busy))
        worker.execute {
            var made = 0
            var why: String? = null
            val done = runCatching {
                for (part in guids.chunked(MOST_EDITS)) {
                    val edits = JSONArray()
                    for (g in part) edits.put(JSONObject().put("target", g).put("action", fix.action).put("params", JSONObject(fix.params.toString()).put("value", value)))
                    val reply = request("edit_batch") { put("edits", edits).put("atomic", false).put("validate", false) }
                    val results = reply.optJSONArray("results") ?: JSONArray()
                    for (i in 0 until results.length()) {
                        val r = results.optJSONObject(i) ?: continue
                        if (r.optBoolean("ok")) made++ else if (why == null) why = r.optJSONObject("error")?.optString("msg")
                    }
                }
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                val refused = done.exceptionOrNull()?.let { DrawingEditor.message(it) } ?: why?.let { CoreMessages.finding(it, AppLanguage.current) }
                note(getString(R.string.ids_fixed, made, guids.size) + refused?.let { "\n$it" }.orEmpty())
                check()
            }
        }
    }

    /** Every group of elements as a note beside the model (BCF): the designer opens them in his own program. */
    private fun addNotes() {
        val words = file ?: return
        worker.execute {
            val got = runCatching { request("ids_check") { put("text", words).put("limit", MOST_ITEMS).put("as_notes", true) }.optInt("notes_added") }
            runOnUiThread { if (!isDestroyed) note(got.fold({ resources.getQuantityString(R.plurals.ids_noted, it, it) }, { DrawingEditor.message(it) })) }
        }
    }

    /** The file of the app's own goes to whoever makes the model. */
    private fun share() {
        val words = file ?: return
        saveFile("requirements.ids") { out: File -> out.writeText(words) }
    }

    override fun onPicked(id: Int) {
        val guid = mesh?.guidOf(id) ?: return
        val i = found?.specs?.indexOfFirst { guid in it.guids }?.takeIf { it >= 0 } ?: return
        if (i != open) {
            choose(i)
            rows[i]?.let { r -> scroll.post { scroll.smoothScrollTo(0, r.top) } }
        }
        gl?.setSelected(id)
    }

    companion object {
        private const val STATE_BASIC = "basic"

        /** A file of requirements is small; this one is something else. */
        private const val MOST_BYTES = 20_000_000

        /** So many elements of one group come with their names, and so many edits go in one step. */
        private const val MOST_ITEMS = 50_000
        private const val MOST_EDITS = 1000

        /** So many elements of a group are told one by one. */
        private const val TOLD = 5

        fun start(from: Activity, session: Long, title: String, uri: Uri?) = PictureListActivity.start(from, RequirementsActivity::class.java, session, title, uri)
    }
}
