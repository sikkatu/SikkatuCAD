// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.net.Uri
import android.os.Bundle
import android.text.SpannableStringBuilder
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject

/**
 * Pipes, ducts and cable trays that run into beams, columns, walls and each other (`clash` of the core), in the open model
 * or between it and a second one: one entry for one run, with the way out of it. An entry can be put right at once, noted
 * beside the model, or accepted as it is meant.
 */
class ClashActivity : PictureListActivity() {

    override val screenTitle: Int get() = R.string.clash_title
    override val exportName: String get() = "clashes"

    private var found: ClashList? = null
    private var bodies: List<VersionPicture.Meshes> = emptyList()

    /** What the list shows: the kinds that are switched off, and whether what was accepted is seen. */
    private val hidden = HashSet<ClashList.Kind>()
    private var accepted = false

    /** Millimetres: what only touches so much is no finding; what is nearer than this is told too. */
    private var tolerance = 5.0
    private var clearance = 0.0

    /** The runs that were moved here and can go back: how many edits each of them took. */
    private val moved = ArrayDeque<Int>()
    private var shown: List<ClashList.Group> = emptyList()
    private var chosen: ClashList.Group? = null
    private val rows = HashMap<ClashList.Group, LinearLayout>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        savedInstanceState?.let {
            tolerance = it.getDouble(STATE_TOLERANCE, tolerance)
            clearance = it.getDouble(STATE_CLEARANCE, clearance)
        }
        otherOf(savedInstanceState)?.let { chosenFile(it.first, it.second) } ?: check()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putDouble(STATE_TOLERANCE, tolerance)
        outState.putDouble(STATE_CLEARANCE, clearance)
    }

    // ---------------------------------------------------------------- the second model

    override fun fits(name: String): Boolean = name.substringAfterLast('.', "").equals("ifc", ignoreCase = true)

    override fun chosenFile(uri: Uri, name: String) {
        if (!fits(name)) return note(getString(R.string.clash_wrong_kind))
        other = uri
        otherName = name
        clear()
        worker.execute {
            closeOther()
            val opened = runCatching { open(uri, name) }.onSuccess { otherSession = it }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                opened.onSuccess { check() }.onFailure {
                    other = null
                    showChoice(DrawingEditor.message(it))
                }
            }
        }
    }

    /** [why] stands in place of the picture. */
    private fun showChoice(why: String) {
        tell(why)
        column.removeAllViews()
        scroll.scrollTo(0, 0)
        column.addView(CadUi.pill(this, getString(R.string.clash_pick), CadUi.Look.PRIMARY, Glyph(R.drawable.ic_folder, R.string.clash_pick)) { pick.launch(arrayOf("*/*")) })
        if (found != null) column.addView(CadUi.pill(this, getString(R.string.clash_alone)) {
            other = null
            clear()
            worker.execute {
                closeOther()
                runOnUiThread { if (!isDestroyed) check() }
            }
        })
        val at = found
        offerFiles { found === at && column.childCount > 0 && chosen == null }
    }

    // ---------------------------------------------------------------- the check

    private fun clear() {
        tell(getString(R.string.clash_busy))
        column.removeAllViews()
        rows.clear()
        chosen = null
    }

    private fun request(op: String, more: JSONObject.() -> Unit = {}): JSONObject =
        CadBridge.call(mine, JSONObject().put("op", op).put("max_reply_bytes", 0).apply(more)).getOrThrow()

    /** [then] says what came of it. */
    private fun check(then: (ClashList) -> Unit = {}) {
        clear()
        heading.text = if (other == null) "${getString(screenTitle)} · $title" else "$title + $otherName"
        val second = other != null
        val (near, far) = tolerance / 1000.0 to clearance / 1000.0
        worker.execute {
            val got = runCatching {
                val list = ClashList(request("clash") {
                    put("tolerance", near)
                    put("clearance", far)
                    if (second) put("with", JSONObject().put("session", otherSession))
                }, say)
                list to if (list.groups.isEmpty()) emptyList() else listOfNotNull(meshes(mine), if (second) meshes(otherSession) else null)
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { (list, models) ->
                    found = list
                    bodies = models
                    when {
                        list.groups.isNotEmpty() -> {
                            showList()
                            paint(keepView = false)
                        }
                        "models_apart" in list.warnings -> showChoice(getString(R.string.clash_apart))
                        "no_runs" in list.warnings -> showChoice(getString(R.string.clash_no_runs))
                        "nothing_built" in list.warnings -> showChoice(getString(R.string.clash_nothing_built))
                        else -> {
                            showList()
                            tell(getString(R.string.clash_none))
                        }
                    }
                    then(list)
                }.onFailure { showChoice(DrawingEditor.message(it)) }
            }
        }
    }

    /** The runs of the list in red, what they run into in amber; with an entry open, only those of it. */
    private fun paint(keepView: Boolean) {
        val models = bodies
        val marks = HashMap<String, Int>()
        for (g in chosen?.let { listOf(it) } ?: shown) {
            g.hits.forEach { marks[it.with.guid] = VersionPicture.CHANGED }
        }
        for (g in chosen?.let { listOf(it) } ?: shown) {
            g.runs.forEach { marks[it.guid] = VersionPicture.REMOVED }
        }
        val at = chosen
        worker.execute {
            val made = runCatching { VersionPicture.marked(models, marks) }
            runOnUiThread {
                if (isDestroyed || bodies !== models || chosen !== at) return@runOnUiThread
                made.onSuccess {
                    tell(null)
                    show(it, keepView)
                    at?.let { g -> goTo(g.box, g.runs.map { r -> r.guid }) }
                }.onFailure { tell(DrawingEditor.message(it)) }
            }
        }
    }

    // ---------------------------------------------------------------- the list

    private fun showList() {
        val all = found ?: return
        column.removeAllViews()
        rows.clear()
        scroll.scrollTo(0, 0)
        val done = all.groups.count { it.accepted }
        shown = all.groups.filter { g -> (accepted || !g.accepted) && g.kinds.any { it !in hidden } }
        if (all.groups.isEmpty()) {
            column.addView(caption(getString(R.string.clash_none), 16f))
        } else {
            column.addView(caption(resources.getQuantityString(R.plurals.clash_found, all.total, all.total, all.groups.size), 16f))
            for (k in ClashList.Kind.entries) {
                val n = all.count(k)
                if (n > 0) column.addView(CadUi.pill(this, "${getString(k.word)}: $n", if (k in hidden) CadUi.Look.NORMAL else CadUi.Look.PRIMARY) {
                    if (!hidden.remove(k)) hidden += k
                    again()
                })
            }
            if (done > 0) column.addView(CadUi.pill(this, getString(R.string.clash_accepted_n, done), if (accepted) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) {
                accepted = !accepted
                again()
            })
        }
        column.newGroup()
        if (moved.isNotEmpty()) column.addView(CadUi.pill(this, getString(R.string.clash_undo), CadUi.Look.PRIMARY, Glyph(R.drawable.ic_undo, R.string.clash_undo)) { undo() })
        if (shown.isNotEmpty()) column.addView(saveButton("clashes") { all.sheets(getString(screenTitle), heading.text.toString(), shown) })
        column.addView(CadUi.pill(this, getString(if (other == null) R.string.clash_second else R.string.clash_other), glyph = Glyph(R.drawable.ic_folder, R.string.clash_second)) {
            chosen = null
            showChoice(getString(R.string.clash_choose, title))
        })
        column.addView(CadUi.pill(this, getString(R.string.clash_set), glyph = Glyph(R.drawable.ic_i_resize, R.string.clash_set)) { askLimits() })
        GrowingRows(column, shown.size) { i -> row(shown[i]) }
    }

    /** The list for other switches, over the same picture. */
    private fun again() {
        chosen = null
        showList()
        if (bodies.isNotEmpty()) paint(keepView = true)
    }

    private fun askLimits() {
        val form = EditForm(this, listOf(
            FormField("tolerance", getString(R.string.clash_f_tolerance), FormField.Kind.NUMBER, DrawingUnits.number(tolerance, 1)),
            FormField("clearance", getString(R.string.clash_f_clearance), FormField.Kind.NUMBER, DrawingUnits.number(clearance, 1)),
        ))
        FormDialog.show(this, getString(R.string.clash_set), form, getString(R.string.ed_apply), getString(R.string.s0134)) {
            form.collect().onSuccess {
                tolerance = it.optDouble("tolerance", tolerance).coerceIn(0.0, MOST)
                clearance = it.optDouble("clearance", clearance).coerceIn(0.0, MOST)
                check()
            }.onFailure { note(getString(R.string.ed_bad_number, it.message.orEmpty())) }
        }
    }

    private fun row(g: ClashList.Group): View = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        rows[g] = this
        fill(this, g)
    }

    /** The words of an entry; the one that is open tells every body and every way, and has the buttons. */
    private fun fill(into: LinearLayout, g: ClashList.Group) {
        val all = found ?: return
        val open = g === chosen
        val text = SpannableStringBuilder()
        colored(text, (if (g.accepted) "✔ " else "✖ ") + g.title, if (g.accepted) VersionPicture.ADDED else VersionPicture.REMOVED, bold = true)
        val told = g.hits.take(if (open) TOLD else 1)
        told.forEach { h -> text.append('\n').append(all.words(h)) }
        if (g.hits.size > told.size) text.append('\n').append(getString(R.string.cmp_more, g.hits.size - told.size))
        if (open) g.moves.map { all.words(it) }.distinct().forEach { text.append('\n').append(it) } else if (!g.accepted) text.append('\n').append(all.advice(g))
        if (open && g.moves.isNotEmpty() && g.best == null) text.append('\n').append(getString(R.string.clash_no_way))
        if (g.noted && !g.accepted) text.append('\n').append(getString(R.string.clash_noted))
        val words: TextView = CadUi.listRow(this, "") { choose(if (g === chosen) null else g) }
        words.maxLines = Int.MAX_VALUE
        words.ellipsize = null
        words.text = text
        words.isSelected = open
        into.removeAllViews()
        into.addView(words)
        if (!open) return
        val buttons = SideColumn(this).apply { orientation = LinearLayout.VERTICAL }
        into.addView(buttons)
        // the shortest way first; two that read alike are one
        val ways = if (g.runs.all { it.file == 0 }) g.moves.filter { it.stop == null }.distinctBy { it.sign to ClashList.mm(it.by) } else emptyList()
        for (m in ways) buttons.addView(CadUi.pill(this, getString(R.string.clash_do, "${m.sign} ${ClashList.mm(m.by)}"), if (m === g.best) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { move(g, m) })
        if (!g.accepted) buttons.addView(CadUi.pill(this, getString(R.string.clash_accept)) { say(g, accept = true) })
        if (!g.noted) buttons.addView(CadUi.pill(this, getString(R.string.clash_note)) { say(g, accept = false) })
        if (g.noted) buttons.addView(CadUi.pill(this, getString(R.string.clash_forget)) { forget(g) })
    }

    private fun choose(g: ClashList.Group?, go: Boolean = true) {
        val before = chosen
        chosen = g
        for (x in listOfNotNull(before, g)) rows[x]?.let { fill(it, x) }
        paint(keepView = true)
        if (!go && g != null) rows[g]?.let { r -> scroll.post { scroll.smoothScrollTo(0, r.top) } }
    }

    // ---------------------------------------------------------------- what is done with an entry

    /** The run goes where it is free, with all that is joined to it, and the model is checked again. */
    private fun move(g: ClashList.Group, m: ClashList.Move) {
        val before = found?.total ?: return
        tell(getString(R.string.clash_busy))
        worker.execute {
            val by = JSONObject()
            for ((i, k) in listOf("dx", "dy", "dz").withIndex()) by.put(k, m.way[i] * m.by)
            val editor = IfcEditor(mine)
            // what is joined through ports comes along by itself, and a file of another program may join nothing
            val left = LinkedHashSet(g.runs.map { it.guid })
            var steps = 0
            val done = runCatching {
                while (left.isNotEmpty()) {
                    val next = left.first()
                    val came = editor.edit(next, "move", by).getOrThrow().optJSONArray("changed") ?: JSONArray()
                    steps++
                    left -= next
                    for (i in 0 until came.length()) left -= came.optString(i)
                }
            }
            if (done.isFailure) repeat(steps) { editor.undo() }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                done.onSuccess {
                    moved += steps
                    check { note(getString(R.string.clash_after, before, it.total)) }
                }.onFailure {
                    tell(null)
                    note(DrawingEditor.message(it))
                }
            }
        }
    }

    private fun undo() {
        val before = found?.total ?: return
        val steps = moved.removeLastOrNull() ?: return
        clear()
        worker.execute {
            val editor = IfcEditor(mine)
            val done = runCatching { repeat(steps) { editor.undo().getOrThrow() } }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                done.onFailure { note(DrawingEditor.message(it)) }
                check { note(getString(R.string.clash_after, before, it.total)) }
            }
        }
    }

    /** A note beside the model (BCF) with the run and all that it runs into; an accepted one is closed at once. */
    private fun say(g: ClashList.Group, accept: Boolean) {
        val all = found ?: return
        val text = (g.hits.map { all.words(it) } + if (accept) emptyList() else listOf(all.advice(g))).joinToString("\n")
        val guids = JSONArray((g.runs.map { it.guid } + g.hits.flatMap { listOf(it.run.guid, it.with.guid) }).distinct())
        keep {
            val note = request("add_note") {
                put("title", "${getString(screenTitle)}: ${g.title}")
                put("text", text)
                put("guids", guids)
                put("camera", camera(g))
            }.optJSONObject("note")?.optString("guid")
            if (accept) request("resolve_note") { put("guid", note) }
        }
    }

    private fun forget(g: ClashList.Group) = keep { g.hits.mapNotNull { it.noted }.distinct().forEach { n -> request("delete_note") { put("guid", n) } } }

    /** Does [what] with the notes and reads the list again; the model is as it was, so the picture stays. */
    private fun keep(what: () -> Unit) {
        val second = other != null
        val (near, far) = tolerance / 1000.0 to clearance / 1000.0
        worker.execute {
            val done = runCatching {
                what()
                ClashList(request("clash") {
                    put("tolerance", near)
                    put("clearance", far)
                    if (second) put("with", JSONObject().put("session", otherSession))
                }, say)
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                done.onSuccess {
                    val at = scroll.scrollY
                    found = it
                    again()
                    scroll.post { scroll.scrollTo(0, at) }
                }.onFailure { note(DrawingEditor.message(it)) }
            }
        }
    }

    /** From the south-east and above, near enough to see the whole place. */
    private fun camera(g: ClashList.Group): JSONObject {
        val b = g.box
        val away = maxOf(3.0, Math.sqrt((0..2).sumOf { (b[it + 3] - b[it]) * (b[it + 3] - b[it]) }))
        val d = doubleArrayOf(-0.5774, 0.5774, -0.5774)
        fun three(v: (Int) -> Double) = JSONArray((0..2).map(v))
        return JSONObject().put("position", three { (b[it] + b[it + 3]) / 2 - d[it] * away * 1.2 }).put("direction", three { d[it] }).put("up", three { doubleArrayOf(-0.4082, 0.4082, 0.8165)[it] }).put("fov", 60.0)
    }

    override fun onPicked(id: Int) {
        val guid = mesh?.guidOf(id) ?: return
        val g = shown.firstOrNull { x -> x.runs.any { it.guid == guid } } ?: shown.firstOrNull { x -> x.hits.any { it.with.guid == guid } } ?: return
        if (g !== chosen) choose(g, go = false)
    }

    companion object {
        private const val STATE_TOLERANCE = "tolerance"
        private const val STATE_CLEARANCE = "clearance"

        /** Millimetres that a limit can be at the most, as in the core. */
        private const val MOST = 1000.0

        /** So many bodies of one run are told one by one. */
        private const val TOLD = 40

        fun start(from: Activity, session: Long, title: String, uri: Uri?) = PictureListActivity.start(from, ClashActivity::class.java, session, title, uri)
    }
}
