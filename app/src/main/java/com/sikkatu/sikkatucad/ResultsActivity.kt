// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.graphics.Color
import android.text.SpannableStringBuilder
import androidx.appcompat.app.AlertDialog
import org.json.JSONObject

/**
 * The results of the calculation of a house on its model, as SIKKATU writes them beside it (`model.results.json` beside
 * `model.ifc`): how much of its limit each part has used, how the house goes down and bends, the forces along its columns
 * and beams, and the moments of its slabs. What these numbers do not say stands with them, as the file has it.
 */
class ResultsActivity : HouseFileActivity<HouseResults, ResultsLook>() {

    override val screenTitle: Int get() = R.string.results_title
    override val op: String get() = "results"
    override val words = Words(R.string.results_busy, R.string.results_pick, R.string.results_wrong_kind, R.string.results_too_large, R.string.results_not_told)
    override var look = ResultsLook()

    /** The checks whose list is open in full. */
    private val open = HashSet<String>()

    override fun fileOf(o: JSONObject) = HouseResults(o)
    override fun decode(text: String?) = ResultsLook.decode(text)
    override fun asked(o: JSONObject, house: HouseResults) = ResultsLook.asked(o, house)

    override fun fitted(look: ResultsLook, house: HouseResults): ResultsLook {
        fun known(id: String?) = id?.takeIf { house.combinations.any { c -> c.id == it } || house.cases.any { c -> c.id == it } }
        return look.copy(
            mode = look.mode.takeIf { it in house.modes } ?: ResultsLook.Mode.USED,
            mistake = look.mistake.takeIf { w -> house.kinds.any { it.first == w } } ?: ResultsLook.ANY,
            force = look.force.takeIf { it in house.forces } ?: house.forces.firstOrNull() ?: look.force,
            moment = look.moment.takeIf { it in house.moments } ?: house.moments.firstOrNull() ?: look.moment,
            shapeBy = known(look.shapeBy), forcesBy = known(look.forcesBy),
            part = look.part?.takeIf { key -> house.parts(look.mode).any { it.key == key } },
        )
    }

    override fun into(o: JSONObject, look: ResultsLook, house: HouseResults) = look.into(o, house.cases)

    private fun words() = ResultsWords(say, look.newtons)

    override fun said(label: JSONObject): String {
        val words = words()
        return when {
            !label.isNull("moment") -> words.bend(Math.abs(label.getDouble("moment")))
            !label.isNull("force") -> words.force(Math.abs(label.getDouble("force")))
            !label.isNull("strip") -> words.strip(Math.abs(label.getDouble("strip")))
            !label.isNull("mm") -> words.mm(label.getDouble("mm"))
            !label.isNull("carries") -> words.number(label.getDouble("carries"), 2)
            else -> words.share(label.optDouble("share", 0.0))
        }
    }

    // ---------------------------------------------------------------- the list

    override fun fill(house: HouseResults) {
        val words = words()
        val heads = house.heads(say, words, short = look.mode == ResultsLook.Mode.USED && house.summary.isNotEmpty())
        heads.firstOrNull()?.let { headline(it) }
        if (heads.size > 1) column.addView(caption(heads.drop(1).joinToString(" ")))
        warnings(house.warnings(say))
        // what the numbers do not say is said before any picture of them
        if (house.notes.isNotEmpty()) column.addView(caption("${getString(R.string.results_notes)}\n" + house.notes.joinToString("\n") { "•  $it" }))
        for (m in house.modes) column.addView(choice(getString(m.word), look.mode == m) { change(fitted(look.copy(mode = m), house)) })
        when (look.mode) {
            ResultsLook.Mode.USED -> {
                showSaid(house)
                column.addView(caption(getString(R.string.results_a_used)))
            }
            ResultsLook.Mode.MISTAKES -> Unit
            ResultsLook.Mode.SHAPE -> column.addView(caption(getString(if (look.by == null || look.by == house.shapeBy) R.string.results_a_shape else R.string.results_a_shape_by)))
            ResultsLook.Mode.BARS -> {
                column.addView(caption(getString(R.string.results_a_bars)))
                for (f in house.forces) column.addView(choice(getString(f.word), look.force == f) { change(look.copy(force = f)) })
                column.newGroup()
                for (k in ResultsLook.Kind.entries) column.addView(choice(getString(k.word), look.kind == k) { change(look.copy(kind = k)) })
            }
            ResultsLook.Mode.SLABS -> {
                column.addView(caption(getString(R.string.results_a_slabs)))
                for (m in house.moments) column.addView(choice(getString(m.word), look.moment == m) { change(look.copy(moment = m)) })
                if (look.by == null) {
                    column.newGroup()
                    column.addView(choice(getString(R.string.results_s_bottom), !look.top) { change(look.copy(top = false)) })
                    column.addView(choice(getString(R.string.results_s_top), look.top) { change(look.copy(top = true)) })
                }
            }
        }
        if (look.mode == ResultsLook.Mode.MISTAKES) {
            column.addView(caption(getString(R.string.results_a_mistakes)))
            for ((what, name) in listOf(ResultsLook.ANY to getString(R.string.results_x_all)) + house.kinds) column.addView(choice(name, look.mistake == what) { change(look.copy(mistake = what)) })
        }
        showScale(words)
        showDelicate(house, words)
        // no column may stand on this storey
        if (look.mode.byForces && shown?.takeIf { it.look.drawn == look.drawn }?.items?.isEmpty() == true) column.addView(caption(getString(R.string.results_nothing)))
        if (look.mode.byForces) {
            column.addView(row(getString(R.string.loads_combination, house.byName(look.by, look.mode, say))) { askCombination(house) }.apply { isSelected = look.by != null })
            val why = if (look.mode == ResultsLook.Mode.SHAPE) R.string.results_calm else R.string.results_worst_note
            if (look.by == null) column.addView(caption(getString(why)))
            if (look.mode != ResultsLook.Mode.SLABS) showSize(words)
        }
        val parts = house.parts(look.mode)
        if (parts.size > 1) {
            column.newGroup()
            column.addView(choice(getString(R.string.loads_whole), look.part == null) { change(look.copy(part = null)) })
            for (p in parts) column.addView(choice(p.name ?: getString(if (p.key == "roof") R.string.loads_1_roof else R.string.loads_p_base), look.part == p.key) { change(look.copy(part = p.key)) })
        }
        column.newGroup()
        column.addView(choice(getString(R.string.loads_walls), look.walls) { change(look.copy(walls = !look.walls)) })
        column.addView(choice(getString(R.string.loads_labels), look.labels) { change(look.copy(labels = !look.labels)) })
        column.addView(choice(getString(R.string.results_newtons), look.newtons) { change(look.copy(newtons = !look.newtons)) })
        column.newGroup()
        column.addView(saveTableButton(house))
        column.addView(CadUi.pill(this, getString(R.string.loads_other_file), glyph = Glyph(R.drawable.ic_folder, R.string.results_pick)) { showChoice(getString(R.string.results_pick)) })
        neighbourPill()?.let { column.addView(it) }
        showNearest(house, words)
    }

    /** The forces of all parts come from the core only when a table is made of them. */
    private fun saveTableButton(house: HouseResults) = saveButtonLater("results") { house.sheets(getString(screenTitle), title, request { put("all", true) }, say) }

    /** What the colours of the picture stand for. */
    private fun showScale(words: ResultsWords) {
        val at = shown?.takeIf { it.look.drawn == look.drawn } ?: return
        if (look.mode == ResultsLook.Mode.USED) return scale(steps(at.paint, "%") { words.number(it * 100, 0) })
        // the colours are those of the share of its strength that is left in use; a builder is told how many times the loads it carries
        if (look.mode == ResultsLook.Mode.MISTAKES) return scale(at.paint?.legend.orEmpty().filter { !it.none }.map { r ->
            fun loads(x: Double) = words.number(1 / x, 1)
            r.rgb to getString(R.string.results_carries, when {
                r.from == null -> "≥ ${loads(r.to ?: 1.0)}"
                r.to == null -> "< ${loads(r.from)}"
                else -> "${loads(r.to)} – ${loads(r.from)}"
            })
        })
        val said = at.meta.optJSONObject("scale") ?: return
        val colors = said.optJSONArray("colors")?.let { a -> (0 until a.length()).map { Color.parseColor(a.getString(it)) } }.orEmpty()
        if (look.mode == ResultsLook.Mode.BARS) {
            if (colors.size < 2) return
            val (above, below) = when (look.force) {
                ResultsLook.Force.AXIAL -> getString(R.string.results_l_pull) to getString(R.string.results_l_press)
                ResultsLook.Force.MOMENT -> if (look.kind == ResultsLook.Kind.COLUMN) "+" to "−" else getString(R.string.results_s_bottom) to getString(R.string.results_s_top)
                else -> "+" to "−"
            }
            return scale(listOf(colors[1] to above, colors[0] to below) + aside(at.meta, R.string.results_l_inside))
        }
        val (from, to) = said.optDouble("from", 0.0) to said.optDouble("to", 0.0)
        val tell: (Double) -> String = if (look.mode == ResultsLook.Mode.SHAPE) words::mm else words::strip
        // of a map with two sides every other colour: the ends say which side it is
        val step = if (from < 0) 2 else 1
        scale(colors.indices.step(step).map { i ->
            val x = from + (to - from) * i / (colors.size - 1)
            val end = if (from >= 0) "" else when (i) {
                0 -> ", " + getString(R.string.results_s_top)
                colors.size - 1 -> ", " + getString(R.string.results_s_bottom)
                else -> ""
            }
            colors[i] to tell(Math.abs(x)) + end
        } + aside(at.meta, R.string.results_l_over))
    }

    /** The colour of what lies on the supports: its numbers do not count. */
    private fun aside(meta: JSONObject, word: Int): List<Pair<Int?, String>> = listOfNotNull(meta.optString("aside").takeIf { it.startsWith("#") }?.let { Color.parseColor(it) to getString(word) })

    /** What the calculation shows, in the sentences of the file. One of a part leads to it. */
    private fun showSaid(house: HouseResults) {
        if (house.summary.isEmpty()) return
        column.addView(caption(getString(R.string.results_said)))
        for (s in house.summary) {
            val text = SpannableStringBuilder()
            if (s.bad) colored(text, "⚠ ${s.text}", VersionPicture.CHANGED) else text.append(s.text)
            val on = s.on?.takeIf { mesh?.idOf(it) != null }
            column.addView(if (on == null) caption(text) else row(text) { open(on, go = true) })
        }
    }

    /** How much larger the movements are drawn, or how high the diagrams. */
    private fun showSize(words: ResultsWords) {
        val shape = look.mode == ResultsLook.Mode.SHAPE
        val now = if (shape) look.times ?: shown?.takeIf { it.look.drawn == look.drawn }?.meta?.optDouble("times") ?: return else look.high
        column.newGroup()
        column.addView(caption(if (shape) getString(R.string.results_times, words.number(now, 0)) else getString(R.string.results_high, words.number(now, 2))))
        for ((word, by) in listOf(R.string.results_less to 0.5, R.string.results_more to 2.0)) {
            val to = now * by
            val fits = if (shape) to in 1.0..1000.0 else to in 0.1..10.0
            column.addView(CadUi.pill(this, getString(word)) { if (fits) change(if (shape) look.copy(times = to) else look.copy(high = to)) }.apply { isEnabled = fits })
        }
    }

    private fun askCombination(house: HouseResults) {
        val keys = listOf(null) + house.combinations.map { it.id } + house.cases.map { it.id }
        // the one that stands when none is chosen is first, by the word for it
        val names = keys.map { if (it == null && look.mode == ResultsLook.Mode.SHAPE) getString(R.string.results_calm_choice) else house.byName(it, look.mode, say) }
        AlertDialog.Builder(this)
            .setTitle(R.string.loads_c_choose)
            .setSingleChoiceItems(CadUi.dialogChoices(this, names), keys.indexOf(look.by)) { d, i ->
                d.dismiss()
                change(look.by(keys[i]))
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** What is nearest to its limit, by the kinds of checks: piles and floors do not stand in one line. A touch goes to the part. */
    private fun showNearest(house: HouseResults, words: ResultsWords) {
        if (look.mode != ResultsLook.Mode.USED) return
        for ((what, all) in house.checks.groupBy { it.what }) {
            column.addView(caption(getString(R.string.results_nearest, all.first().name)))
            for (c in if (what in open) all else all.take(FIRST)) {
                column.addView(row("${HouseLoads.nameOf(c.part, say)}  ·  ${words.share(c.share)}\n${getString(R.string.results_of, words.amount(c.value, c.unit), words.amount(c.limit, c.unit))}") { open(c.guid, go = true) })
            }
            if (what !in open && all.size > FIRST) column.addView(CadUi.pill(this, getString(R.string.loads_more, all.size - FIRST)) {
                open += what
                showList()
            })
        }
    }

    /** The parts that a mistake leaves the least of: there the work is looked at twice. A touch goes to the part. */
    private fun showDelicate(house: HouseResults, words: ResultsWords) {
        if (look.mode != ResultsLook.Mode.MISTAKES) return
        column.addView(caption(getString(R.string.results_delicate)))
        for (m in if (DELICATE in open) house.mistakes else house.mistakes.take(PLACES)) {
            column.addView(row("${HouseLoads.nameOf(m.part, say)}  ·  ${getString(R.string.results_carries, words.number(m.carries, 2))}\n${m.text}") { open(m.guid, go = true) })
        }
        if (DELICATE !in open && house.mistakes.size > PLACES) column.addView(CadUi.pill(this, getString(R.string.loads_more, house.mistakes.size - PLACES)) {
            open += DELICATE
            showList()
        })
    }

    // ---------------------------------------------------------------- a touch

    override fun touched(thing: JSONObject) = open(thing.optString("guid"), go = false) {
        for (k in listOf("at", "cell")) if (!thing.isNull(k)) put(k, thing.getInt(k))
    }

    override fun partCard(o: JSONObject) = HouseResults.partCard(o, checkNotNull(house), look, neighbour, words(), say)

    private companion object {
        /** So many of each kind of checks are listed until more are asked for. */
        const val FIRST = 4

        /** The key of the list of the delicate places among those that are open in full, and how many of them are listed first. */
        const val DELICATE = "mistakes"
        const val PLACES = 8
    }
}
