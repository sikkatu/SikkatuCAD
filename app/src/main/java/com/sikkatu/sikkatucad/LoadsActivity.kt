// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.text.SpannableStringBuilder
import androidx.appcompat.app.AlertDialog
import org.json.JSONObject

/**
 * The loads of a house on its model, as SIKKATU writes them beside it (`model.loads.json` beside `model.ifc`): who carries
 * how much, what lies where, and the way of the weight down to the piles. A touch says what a number is made of.
 */
class LoadsActivity : HouseFileActivity<HouseLoads, LoadsLook>() {

    override val screenTitle: Int get() = R.string.loads_title
    override val op: String get() = "loads"
    override val words = Words(R.string.loads_busy, R.string.loads_pick, R.string.loads_wrong_kind, R.string.loads_too_large, R.string.loads_not_told)
    override var look = LoadsLook()

    override fun fileOf(o: JSONObject) = HouseLoads(o)
    override fun decode(text: String?) = LoadsLook.decode(text)
    override fun asked(o: JSONObject, house: HouseLoads) = LoadsLook.asked(o, house)

    override fun fitted(look: LoadsLook, house: HouseLoads) = look.copy(
        off = look.off.filter { id -> house.cases.any { it.root == id } }.toSet(),
        instead = look.instead.filter { id -> house.cases.any { it.id == id && it.insteadOf != null } }.toSet(),
        combination = look.combination?.takeIf { id -> house.combinations.any { it.id == id } },
        part = look.part?.takeIf { key -> house.parts.any { it.key == key } },
        kind = look.kind.takeIf { it in house.kinds } ?: house.kinds.firstOrNull() ?: look.kind,
    )

    override fun into(o: JSONObject, look: LoadsLook, house: HouseLoads) = look.into(o, house)
    override fun flows(look: LoadsLook) = look.mode == LoadsLook.Mode.WAY

    /** `3/B  37.3 t`, `Bedroom 1: 654 kg/m²`, `88 %`. */
    override fun said(label: JSONObject): String {
        val words = LoadsWords(say, look.newtons)
        val number = when {
            !label.isNull("share") -> words.share(label.getDouble("share"))
            !label.isNull("kpa") -> words.press(label.getDouble("kpa"))
            !label.isNull("kn_m") -> words.run(label.getDouble("kn_m"))
            else -> words.mass(label.optDouble("kn", 0.0))
        }
        // the piles of one cap have the same axes: under each stands its number alone
        VersionChanges.text(label, "axes")?.let { return if (label.optString("class") == "IfcPile") number else "$it  $number" }
        return VersionChanges.text(label, "name")?.let { "$it: $number" } ?: number
    }

    // ---------------------------------------------------------------- the list

    override fun fill(house: HouseLoads) {
        val words = LoadsWords(say, look.newtons)
        headline(getString(R.string.loads_weighs, words.mass(house.houseKn)))
        column.addView(caption(house.heads(say, words).joinToString(" ")))
        warnings(house.warnings(say))
        for (m in LoadsLook.Mode.entries) column.addView(choice(getString(m.word), look.mode == m) { change(look.copy(mode = m)) })
        when (look.mode) {
            LoadsLook.Mode.BEAR -> {
                column.addView(caption(getString(if (look.kind == LoadsLook.Kind.PILE) R.string.loads_a_piles else R.string.loads_a_bear)))
                for (k in house.kinds) column.addView(choice(getString(k.word), look.kind == k) { change(look.copy(kind = k)) })
                showScale(words)
            }
            LoadsLook.Mode.LOADS -> {
                column.addView(caption(getString(R.string.loads_a_loads)))
                column.addView(choice(getString(R.string.loads_whole), look.part == null) { change(look.copy(part = null)) })
                for (p in house.parts) column.addView(choice(nameOf(p), look.part == p.key) { change(look.copy(part = p.key)) })
            }
            LoadsLook.Mode.WAY -> column.addView(caption(getString(R.string.loads_a_way)))
        }
        showCases(house, words)
        column.addView(row(getString(R.string.loads_combination, house.combinationName(look.combination, say, words))) { askCombination(house, words) }.apply { isSelected = look.combination != null })
        column.newGroup()
        column.addView(choice(getString(R.string.loads_walls), look.walls) { change(look.copy(walls = !look.walls)) })
        column.addView(choice(getString(R.string.loads_labels), look.labels) { change(look.copy(labels = !look.labels)) })
        column.addView(choice(getString(R.string.loads_newtons), look.newtons) { change(look.copy(newtons = !look.newtons)) })
        column.newGroup()
        column.addView(saveButton("loads") { house.sheets(getString(screenTitle), title, look, say) })
        column.addView(CadUi.pill(this, getString(R.string.loads_other_file), glyph = Glyph(R.drawable.ic_folder, R.string.loads_pick)) { showChoice(getString(R.string.loads_pick)) })
        neighbourPill()?.let { column.addView(it) }
        if (look.mode == LoadsLook.Mode.BEAR) showBearers(words)
    }

    private fun nameOf(p: HouseLoads.Place): String = p.name ?: getString(if (p.key == "roof") R.string.loads_1_roof else R.string.loads_p_base)

    /** What the colours of the parts stand for. */
    private fun showScale(words: LoadsWords) {
        val at = shown?.takeIf { it.look.mode == look.mode && it.look.kind == look.kind } ?: return
        val shares = at.labels.any { !it.isNull("share") }
        val unit = if (shares) "%" else getString(if (at.look.newtons) R.string.loads_u_kn else R.string.loads_u_t, "").trim()
        scale(steps(at.paint, unit) { if (shares) words.number(it * 100, 0) else words.number(it, 3) })
    }

    /** The load cases, with their colours where the picture has them, and what they weigh here; a touch switches one off. */
    private fun showCases(all: HouseLoads, words: LoadsWords) {
        column.addView(caption(getString(R.string.loads_cases)))
        val factors = all.factors(look)
        val sums = shown?.takeIf { it.look == look.copy(labels = it.look.labels) }?.let { HouseLoads.numbers(it.meta.optJSONArray("sums")) }
        for (c in all.offered(look)) {
            val i = all.cases.indexOf(c)
            val on = all.acts(c, look)
            val text = SpannableStringBuilder()
            // where the colours of the picture stand for something else, a load case has none
            if (look.mode == LoadsLook.Mode.LOADS) colored(text, if (on) "■  " else "□  ", c.color) else text.append(if (on) "✔  " else "–  ")
            text.append(c.name)
            if (on) text.append("  ·  ${words.mass(sums?.getOrNull(i) ?: (c.kn * factors[i]))}")
            column.addView(CadUi.listRow(this, "") { change(look.touch(c, on, all)) }.apply {
                this.text = text
                isSelected = on
                alpha = if (on) 1f else 0.6f
            })
        }
    }

    private fun askCombination(all: HouseLoads, words: LoadsWords) {
        val keys = listOf(null) + all.combinations.map { it.id }
        AlertDialog.Builder(this)
            .setTitle(R.string.loads_c_choose)
            .setSingleChoiceItems(CadUi.dialogChoices(this, keys.map { all.combinationName(it, say, words) }), keys.indexOf(look.combination)) { d, i ->
                d.dismiss()
                change(look.copy(combination = keys[i]))
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** The parts that are coloured, the most loaded first; a touch goes to one. */
    private fun showBearers(words: LoadsWords) {
        val at = shown?.takeIf { it.look.kind == look.kind && it.look.mode == look.mode } ?: return
        fun much(l: JSONObject) = if (l.isNull("share")) l.optDouble("kn", 0.0) else l.getDouble("share")
        val rows = at.labels.sortedByDescending { much(it) }
        column.addView(caption(getString(look.kind.word)))
        if (look.kind == LoadsLook.Kind.PILE && house?.calculated == true) column.addView(caption(getString(R.string.loads_by_run)))
        GrowingRows(column, rows.size) { i ->
            val l = rows[i]
            val name = HouseLoads.placeOf(l) ?: VersionChanges.text(l, "id").orEmpty()
            val number = if (l.isNull("share")) words.mass(much(l)) else words.share(much(l))
            CadUi.listRow(this, "$name  ·  $number") { open(l.optString("guid"), go = true) }
        }
    }

    // ---------------------------------------------------------------- a touch

    override fun touched(thing: JSONObject) =
        if (thing.isNull("load")) open(thing.optString("guid"), go = false)
        else ask({ put("load", thing.getInt("load")) }) { HouseLoads.loadCard(it, LoadsWords(say, look.newtons), say) }

    override fun partCard(o: JSONObject) = HouseLoads.partCard(o, look.off.isEmpty(), LoadsWords(say, look.newtons), say)
}
