// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.text.InputType
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import androidx.annotation.StringRes
import org.json.JSONArray
import org.json.JSONObject

/**
 * Finds words in the open drawing and puts others in their place. A place that is touched in the list comes to the middle of
 * the sheet; it can be changed alone or all of them at once, and an undo takes either back.
 */
class TextPanel(private val host: SheetHost) {
    private var text = ""
    private var other = ""
    private var case = false
    private var whole = false
    private var found: JSONObject? = null
    private var at = -1

    private fun say(@StringRes id: Int, vararg args: Any): String = host.screen.getString(id, *args)

    fun open() {
        val sc = host.panel(say(R.string.tool_text)) { search() }
        val find = input(R.string.tool_text_find, text) { text = it }
        find.imeOptions = EditorInfo.IME_ACTION_SEARCH
        find.setOnEditorActionListener { _, _, _ ->
            search()
            true
        }
        sc.addView(find)
        sc.addView(input(R.string.tool_text_replace, other) { other = it })
        sc.addView(check(R.string.tool_text_case, case) { case = it })
        sc.addView(check(R.string.tool_text_whole, whole) { whole = it })
        sc.newGroup()
        sc.addView(button(R.string.tool_text_go, CadUi.Look.PRIMARY) { search() })
        val hits = found?.optJSONArray("hits") ?: return
        val count = found?.optInt("count") ?: 0
        if (count > 0) {
            if (at in 0 until hits.length()) sc.addView(button(R.string.tool_text_here) { replace(hits.optJSONObject(at)?.optString("part")) })
            sc.addView(button(R.string.tool_text_all) { replace(null) })
        }
        val places = found?.optInt("places") ?: 0
        val elsewhere = found?.optInt("elsewhere") ?: 0
        val words = listOfNotNull(
            if (count == 0) say(R.string.tool_text_none) else say(R.string.tool_text_found, count, places),
            if (elsewhere > 0) say(R.string.tool_text_elsewhere, elsewhere) else null,
            if (found?.optBoolean("truncated") == true) say(R.string.tool_text_first, hits.length()) else null,
        )
        sc.addView(note(words.joinToString(" ")))
        GrowingRows(sc, hits.length()) { i -> row(hits.getJSONObject(i), i) }
    }

    private fun row(hit: JSONObject, i: Int): TextView {
        val words = hit.optString("text").replace('\n', ' ')
        val measured = if (hit.optBoolean("measured")) " · " + say(R.string.tool_text_measured) else ""
        return CadUi.listRow(host.screen, "$words\n${hit.optString("layer")}$measured") { go(hit, i) }.apply {
            isSelected = i == at
        }
    }

    /** The place comes to the middle of the sheet, with enough round it to know where it is. */
    private fun go(hit: JSONObject, i: Int) {
        at = if (hit.optBoolean("measured")) -1 else i
        val b = hit.optJSONArray("bbox")?.takeIf { it.length() >= 4 } ?: return
        val box = RectBounds(b.optDouble(0), b.optDouble(1), b.optDouble(2), b.optDouble(3))
        val room = maxOf(box.maxX - box.minX, box.maxY - box.minY) * 3
        open()
        host.showPlace(RectBounds(box.minX - room, box.minY - room, box.maxX + room, box.maxY + room))
        host.canvas.selectBox(hit.optString("h"), hit.optString("ty"), hit.optString("layer"), box.minX, box.minY, box.maxX, box.maxY)
    }

    private fun search() {
        // the keyboard would cover what is found
        host.canvas.let { (it.context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager)?.hideSoftInputFromWindow(it.windowToken, 0) }
        if (text.isBlank()) {
            found = null
            open()
            return
        }
        val away = host.canvas.layersAway
        val (t, c, w) = Triple(text, case, whole)
        host.work({ host.canvas.core?.findText(t, c, w, away)?.getOrThrow() ?: throw IllegalStateException() }) { r ->
            r.onSuccess {
                found = it
                at = -1
                open()
            }.onFailure { host.say(DrawingEditor.message(it)) }
        }
    }

    /** [part]: the one text to change; null: all of them. */
    private fun replace(part: String?) {
        val p = JSONObject().put("text", text).put("with", other).put("case", case).put("whole_word", whole)
        part?.let { p.put("only", JSONArray().put(it)) }
        // the panel searches again when the drawing has changed
        host.change(say(R.string.tool_text_replace_title), then = { reply ->
            val locked = reply.optInt("locked")
            host.say(say(R.string.tool_text_replaced, reply.optInt("replaced")) + if (locked > 0) " " + say(R.string.tool_locked, locked) else "")
        }, failed = { host.say(it) }) { it.editLayerTable("replace_text", p) }
    }

    private fun input(@StringRes hint: Int, first: String, typed: (String) -> Unit) = EditText(host.screen).apply {
        this.hint = say(hint)
        inputType = InputType.TYPE_CLASS_TEXT
        isSingleLine = true
        CadUi.styleInput(this)
        setText(first)
        addTextChangedListener(object : android.text.TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
            override fun afterTextChanged(s: android.text.Editable?) = typed(s?.toString().orEmpty())
        })
        layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
            bottomMargin = CadUi.dp(context, 8)
        }
    }

    private fun check(@StringRes label: Int, on: Boolean, set: (Boolean) -> Unit) = CheckBox(host.screen).apply {
        text = say(label)
        CadUi.darkCheck(this)
        isChecked = on
        setOnCheckedChangeListener { _, v -> set(v) }
    }

    private fun button(@StringRes label: Int, look: CadUi.Look = CadUi.Look.NORMAL, act: () -> Unit) =
        CadUi.pill(host.screen, say(label), look, ButtonGlyphs.of(label), act)

    private fun note(words: String) = TextView(host.screen).apply {
        text = words
        textSize = 13f
        CadUi.darkText(this, secondary = true)
        setPadding(CadUi.dp(context, 4), CadUi.dp(context, 6), 0, CadUi.dp(context, 8))
    }
}

/** How many of each block stand in the drawing; a touch chooses them all, and the count can be saved as a table. */
class BlocksPanel(private val host: SheetHost, private val choose: (String) -> Unit, private val save: (String, Table.Sheet) -> Unit) {
    private fun say(@StringRes id: Int, vararg args: Any): String = host.screen.getString(id, *args)

    fun open() = host.work({ host.canvas.core?.blockCounts()?.getOrThrow().orEmpty() }) { r ->
        r.onSuccess { show(it.filter { b -> b.count > 0 }.sortedWith(compareByDescending<DrawingEditor.BlockCount> { b -> b.count }.thenBy { b -> b.name.lowercase() })) }
            .onFailure { host.say(DrawingEditor.message(it)) }
    }

    private fun show(all: List<DrawingEditor.BlockCount>) {
        val sc = host.panel(say(R.string.tool_blocks)) { open() }
        val words = TextView(host.screen).apply {
            textSize = 13f
            CadUi.darkText(this, secondary = true)
            setPadding(CadUi.dp(context, 4), CadUi.dp(context, 4), 0, CadUi.dp(context, 8))
            text = if (all.isEmpty()) say(R.string.tool_blocks_none) else say(R.string.tool_blocks_total, all.sumOf { it.count }, all.size)
        }
        sc.addView(words)
        if (all.isEmpty()) return
        sc.addView(CadUi.pill(host.screen, say(R.string.takeoff_save), CadUi.Look.NORMAL, Glyph(R.drawable.ic_save, R.string.takeoff_save)) { save(say(R.string.tool_blocks), table(all)) })
        GrowingRows(sc, all.size) { i ->
            val b = all[i]
            val twice = if (b.twice > 0) " · " + say(R.string.tool_blocks_twice, b.twice) else ""
            CadUi.listRow(host.screen, "${b.name} · ${b.count}$twice") { choose(b.name) }
        }
    }

    private fun table(all: List<DrawingEditor.BlockCount>): Table.Sheet {
        val heads = listOf(R.string.dr_f_block, R.string.tool_blocks_count, R.string.tool_blocks_on_another).map { Table.Text(say(it), Table.Look.HEAD) }
        val rows = all.map { listOf(Table.Text(it.name), Table.Number(it.count.toDouble(), 0), Table.Number(it.twice.toDouble(), 0)) }
        val title = say(R.string.tool_blocks)
        return Table.Sheet(title, listOf(44, 14, 22), listOf(listOf(Table.Text(title, Table.Look.TITLE)), heads) + rows, 2, filter = true)
    }
}
