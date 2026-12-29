// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.os.Handler
import android.os.Looper
import android.text.InputType
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import org.json.JSONArray
import org.json.JSONObject

/**
 * The panel "Find element": the elements of the model by words, by storey and by kind, each a row. A touch of a row selects the
 * element and brings it near, so that a thing that is thin, hidden or buried in others need not be hit with a finger.
 */
class ElementFinder(private val screen: AppCompatActivity, private val sc: SideColumn, private val host: Host) {

    interface Host {
        val loaded: Viewer3dLoader.Loaded?

        /** Asks the core for the elements (`find`); [then] runs on the UI thread. */
        fun find(args: JSONObject, then: (Result<JSONObject>) -> Unit)

        /** How a storey or a kind is called on the screen. */
        fun nameOf(row: LookGroups.Row): String

        /** The element is selected and looked at. */
        fun show(guid: String)
    }

    private var text = ""
    private var storey: String? = null
    private var kind: String? = null
    private var asked = 0
    private val later = Handler(Looper.getMainLooper())
    private var results: LinearLayout? = null

    fun fill() {
        sc.removeAllViews()
        val g = host.loaded?.groups ?: return
        // what the model no longer has cannot be asked for
        if (g.storeys.none { it.key == storey }) storey = null
        if (g.kinds.none { it.key == kind }) kind = null
        sc.addView(EditText(screen).apply {
            hint = screen.getString(R.string.find_hint)
            inputType = InputType.TYPE_CLASS_TEXT
            isSingleLine = true
            CadUi.styleInput(this)
            setText(this@ElementFinder.text)
            addTextChangedListener(object : android.text.TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) = Unit
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit
                override fun afterTextChanged(s: android.text.Editable?) {
                    this@ElementFinder.text = s?.toString().orEmpty()
                    later.removeCallbacksAndMessages(null)
                    later.postDelayed({ ask() }, QUIET_MS)
                }
            })
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(4) }
        })
        sc.newGroup()
        val storeys = g.storeys.filter { it.count > 0 }
        if (storeys.size > 1) sc.addView(choice(R.string.find_storey, R.drawable.ic_i_storey, storeys, storey) { storey = it })
        val kinds = g.kinds.filter { it.count > 0 }
        if (kinds.size > 1) sc.addView(choice(R.string.find_kind, R.drawable.ic_layers, kinds, kind) { kind = it })
        results = LinearLayout(screen).apply { orientation = LinearLayout.VERTICAL }.also { sc.addView(it) }
        ask()
    }

    /** "Storey: all": a button that opens the list of what there is. */
    private fun choice(@StringRes label: Int, icon: Int, rows: List<LookGroups.Row>, now: String?, set: (String?) -> Unit): Pill {
        val all = screen.getString(R.string.find_all)
        val names = listOf(all) + rows.map { "${host.nameOf(it)} (${AppLanguage.formatNumber(it.count.toDouble(), 0)})" }
        val on = rows.firstOrNull { it.key == now }
        return CadUi.pill(screen, screen.getString(label, on?.let(host::nameOf) ?: all), if (on == null) CadUi.Look.NORMAL else CadUi.Look.PRIMARY, Glyph(icon, R.string.tip_find)) {
            AlertDialog.Builder(screen)
                .setTitle(screen.getString(label, "").trim(' ', ':', '：'))
                .setAdapter(CadUi.dialogItems(screen, names)) { _, i ->
                    set(rows.getOrNull(i - 1)?.key)
                    fill()
                }
                .setNegativeButton(R.string.s0134, null)
                .show()
        }
    }

    private fun ask() {
        val turn = ++asked
        val g = host.loaded?.groups ?: return
        val args = JSONObject().put("text", text).put("limit", MOST)
        storey?.let { args.put("storey", it) }
        kind?.let { args.put("kinds", JSONArray().put(it)) }
        val named = KindWords.of(text, g.kinds.map { it.key to host.nameOf(it) })
        if (named.isNotEmpty()) args.put("as_kinds", JSONObject(named.mapValues { JSONArray(it.value) }))
        host.find(args) { got -> if (turn == asked) got.onSuccess(::list).onFailure { say(it.message.orEmpty()) } }
    }

    private fun say(words: String) {
        val to = results ?: return
        to.removeAllViews()
        to.addView(note(words))
    }

    private fun list(reply: JSONObject) {
        val to = results ?: return
        val l = host.loaded ?: return
        val rows = reply.optJSONArray("items") ?: JSONArray()
        val total = AppLanguage.formatNumber(reply.optInt("total").toDouble(), 0)
        say(
            when {
                rows.length() == 0 -> screen.getString(R.string.find_none)
                reply.optInt("rows") > rows.length() -> screen.getString(R.string.find_first, total, rows.length())
                else -> screen.getString(R.string.find_count, total)
            }
        )
        val called = l.groups?.kinds.orEmpty().associate { it.key to host.nameOf(it) }
        for (i in 0 until rows.length()) {
            val r = rows.getJSONObject(i)
            val guid = r.optString("guid")
            to.addView(CadUi.listRow(screen, words(r, called, l)) { host.show(guid) }.apply { maxLines = 3 })
        }
    }

    /** What the row says: its name, its kind and storey, and how large it is and where, for twelve columns of one name are alike. */
    private fun words(r: JSONObject, kinds: Map<String, String>, l: Viewer3dLoader.Loaded): String {
        fun s(key: String) = if (r.isNull(key)) null else r.optString(key).ifBlank { null }
        val what = kinds[s("kind")] ?: s("class").orEmpty()
        val head = listOfNotNull(s("name") ?: what, s("tag"), s("type")).distinct().joinToString(" · ")
        val count = r.optInt("count", 1)
        val where = listOfNotNull(
            what.takeIf { s("name") != null }, s("in")?.let { screen.getString(R.string.find_in, it) }, s("storey"),
            if (count > 1) screen.getString(R.string.find_pieces, AppLanguage.formatNumber(count.toDouble(), 0)) else null,
        ).joinToString(" · ")
        val e = l.mesh.idOf(r.optString("guid"))?.let(l.mesh::element)
        val size = e?.takeIf { count == 1 }?.let {
            // without the sign of a zero that is a hair below it
            fun n(x: Double) = AppLanguage.formatNumber(Math.round(x * 100) / 100.0 + 0.0, 2)
            val sides = (0..2).map { k -> n((e.hi[k] - e.lo[k]).toDouble()) }.joinToString(" × ")
            val (x, y) = (0..1).map { k -> n(l.mesh.centre[k] + 0.5 * (e.lo[k] + e.hi[k])) }
            "$sides ${screen.getString(R.string.scale_unit_m)} · X $x · Y $y"
        }
        return listOfNotNull(head, where, size).filter { it.isNotEmpty() }.joinToString("\n")
    }

    private fun note(words: String) = TextView(screen).apply {
        text = words
        textSize = 13f
        CadUi.darkText(this, secondary = true)
        setPadding(dp(4), dp(8), 0, dp(6))
    }

    private fun dp(v: Int) = CadUi.dp(screen, v)

    private companion object {
        const val MOST = 100
        const val QUIET_MS = 250L
    }
}

/** What a word that is typed can mean besides a name: "column" is a kind of elements, in the language of the screen. */
object KindWords {
    /** Of these scripts a word is one or two letters long, and is not cut from its neighbours. */
    private val SHORT = setOf(Character.UnicodeScript.HAN, Character.UnicodeScript.THAI)

    /** Each word of [text] that names some of [kinds] (key and name), with their keys. "колонна" names "Колонны". */
    fun of(text: String, kinds: List<Pair<String, String>>): Map<String, List<String>> =
        words(text).associateWith { w -> kinds.filter { (_, name) -> words(name).any { alike(w, it) } }.map { it.first } }.filterValues { it.isNotEmpty() }

    private fun words(t: String) = t.lowercase().replace('ё', 'е').split(' ', ',', ':', '(', ')', '/').filter { it.isNotEmpty() }

    private fun alike(typed: String, name: String): Boolean {
        if (Character.UnicodeScript.of(typed[0].code) in SHORT) return typed in name || name in typed
        val same = typed.commonPrefixWith(name).length
        // the beginning of the word, or the word with another ending
        return same >= LEAST && (same == typed.length || same >= maxOf(typed.length, name.length) - ENDING)
    }

    private const val LEAST = 3
    private const val ENDING = 2
}
