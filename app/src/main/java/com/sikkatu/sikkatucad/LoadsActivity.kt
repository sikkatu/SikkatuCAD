// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.text.SpannableStringBuilder
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject

/**
 * The loads of a house on its model, as SIKKATU writes them beside it (`model.loads.json` beside `model.ifc`): who carries
 * how much, what lies where, and the way of the weight down to the piles. A touch says what a number is made of. The model
 * and its file stay as they are; the core reckons and lays out everything (`loads`), here it is shown.
 */
class LoadsActivity : PictureListActivity() {

    override val screenTitle: Int get() = R.string.loads_title
    override val exportName: String get() = "loads"

    private var house: HouseLoads? = null
    private var look = LoadsLook()

    /** What a program asked to be shown, until the loads are read. */
    private var asked: JSONObject? = null

    /** The numbers of the elements of [mesh], as the core gave them with it. */
    private var ids: List<String> = emptyList()
    private lateinit var overlay: GlOverlayView

    /** What is on the picture now: the things of the layer, the colours, the names and numbers. */
    private class Shown(val look: LoadsLook, val items: List<JSONObject>, val paint: LookPaint?, val labels: List<JSONObject>, val sums: List<Double>)

    private var shown: Shown? = null
    private var card: Pair<String, List<String>>? = null

    /** Counts the pictures that were asked for: only the last one is of interest. */
    @Volatile private var turn = 0

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        look = LoadsLook.decode(savedInstanceState?.getString(STATE_LOOK))
        if (savedInstanceState == null) asked = intent.getStringExtra(EXTRA_ASKED)?.let { runCatching { JSONObject(it) }.getOrNull() }
        otherOf(savedInstanceState)?.let { chosenFile(it.first, it.second) } ?: load(null)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(STATE_LOOK, look.encode())
    }

    override fun pictures(): List<View> = super.pictures() + if (::overlay.isInitialized) listOf(overlay) else emptyList()

    // ---------------------------------------------------------------- the file

    override fun fits(name: String): Boolean = name.endsWith(".json", ignoreCase = true) && !NO_LOADS.containsMatchIn(name)

    override fun chosenFile(uri: Uri, name: String) {
        if (!name.endsWith(".json", ignoreCase = true)) return note(getString(R.string.loads_wrong_kind))
        other = uri
        otherName = name
        load(uri to name)
    }

    /** Reads the loads that lie beside the model, or those of [file], and the model itself when it is not there yet. */
    private fun load(file: Pair<Uri, String>?) {
        tell(getString(R.string.loads_busy))
        column.removeAllViews()
        heading.text = "${getString(screenTitle)} · $title"
        val needed = mesh == null
        worker.execute {
            val got = runCatching {
                val with = file?.let { (uri, name) ->
                    val input = SceneLoader.apiFileOf(this, uri)?.inputStream() ?: contentResolver.openInputStream(uri) ?: error("cannot read $uri")
                    val bytes = input.use { it.readBytes() }.also { require(it.size <= MOST_BYTES) { getString(R.string.loads_too_large) } }
                    JSONObject().put("text", bytes.toString(Charsets.UTF_8)).put("name", name)
                }
                val said = HouseLoads(request { with?.let { put("with", it) } })
                val body = if (needed) meshes(mine) else null
                Triple(said, body, body?.let { MeshModel.parse(it.bytes, it.ids) })
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { (said, body, model) ->
                    house = said
                    if (file != null) heading.text = "${getString(screenTitle)} · $title + ${said.file}"
                    asked?.let { look = LoadsLook.asked(it, said) }
                    asked = null
                    // another file has other cases, combinations and storeys
                    look = look.copy(
                        off = look.off.filter { id -> said.cases.any { it.id == id } }.toSet(),
                        combination = look.combination?.takeIf { id -> said.combinations.any { it.id == id } },
                        part = look.part?.takeIf { key -> said.parts.any { it.key == key } },
                        kind = look.kind.takeIf { it in said.kinds } ?: said.kinds.firstOrNull() ?: look.kind,
                    )
                    if (body != null && model != null) {
                        ids = body.ids
                        start(model)
                    }
                    paint()
                }.onFailure {
                    other = null
                    showChoice(DrawingEditor.message(it))
                }
            }
        }
    }

    private fun request(more: JSONObject.() -> Unit): JSONObject =
        CadBridge.call(mine, JSONObject().put("op", "loads").put("max_reply_bytes", 0).apply(more)).getOrThrow()

    /** There are no loads, or none that can be read: a file can be chosen. [why] stands in place of the picture. */
    private fun showChoice(why: String) {
        tell(why)
        column.removeAllViews()
        scroll.scrollTo(0, 0)
        column.addView(CadUi.pill(this, getString(R.string.loads_pick), CadUi.Look.PRIMARY, Glyph(R.drawable.ic_folder, R.string.loads_pick)) { pick.launch(arrayOf("*/*")) })
        if (shown != null) column.addView(CadUi.pill(this, getString(R.string.viewer_back), glyph = Glyph(R.drawable.ic_back, R.string.viewer_back)) {
            tell(null)
            showList()
        })
        val at = house
        offerFiles { house === at && busyWith == null }
    }

    /** The model is on the screen, with a place for the words over it. */
    private fun start(model: MeshModel) {
        show(model, keepView = false)
        if (::overlay.isInitialized) return
        overlay = GlOverlayView(this)
        picture.addView(overlay, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        gl?.onOverlay = { overlay.show(it) }
    }

    // ---------------------------------------------------------------- the picture

    /** The picture that is being made; null: none is. */
    private var busyWith: LoadsLook? = null

    /** The picture for [look]; the camera stays. */
    private fun paint() {
        val all = house ?: return
        val want = look
        val now = ++turn
        busyWith = want
        worker.execute {
            if (now != turn) return@execute
            val made = runCatching {
                val q = want.into(JSONObject().put("op", "loads"), all.cases).put("bundle", true)
                val bundle = CadBridge.callBytes(mine, q).getOrThrow()
                if (bundle.isEmpty()) {
                    CadBridge.call(mine, q).getOrThrow() // the reason of the failure
                    error("loads returned no picture")
                }
                val parts = ViewBundle.unpack(bundle)
                val meta = JSONObject(String(parts[0], Charsets.UTF_8))
                meta to SceneLayer.parse(parts[1])
            }
            runOnUiThread {
                if (isDestroyed || now != turn) return@runOnUiThread
                busyWith = null
                made.onSuccess { (meta, layer) -> show(want, meta, layer) }.onFailure {
                    // the picture before this one is still right for what it was asked for
                    val last = shown ?: return@onFailure showChoice(DrawingEditor.message(it))
                    look = last.look
                    note(DrawingEditor.message(it))
                    showList()
                }
            }
        }
    }

    private fun show(want: LoadsLook, meta: JSONObject, layer: SceneLayer) {
        val model = mesh ?: return
        val view = gl ?: return
        val said = meta.optJSONObject("paint")
        val paint = LookPaint.parse(said, ids)
        shown = Shown(want, VersionChanges.objects(meta.optJSONArray("items")), paint, VersionChanges.objects(meta.optJSONArray("labels")), HouseLoads.numbers(meta.optJSONArray("sums")))
        val asked = said?.optJSONArray("shown")?.let { a -> IntArray(a.length()) { a.optInt(it) } }
        view.setLook(LookTable(model, null, Look(), paint, asked))
        view.setLayer(layer, flows = want.mode == LoadsLook.Mode.WAY && !still())
        view.setSelected(0)
        labels()
        tell(null)
        showList()
    }

    /** The person switched off what moves on the screen. */
    private fun still(): Boolean = Settings.Global.getFloat(contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f

    /** The names and numbers over the picture, the heaviest first: where two would lie over each other, that one stays. */
    private fun labels() {
        val at = shown ?: return
        val c = mesh?.centre ?: return
        val words = LoadsWords(say, look.newtons)
        val items = if (!look.labels) emptyList() else at.labels.sortedByDescending { it.optDouble("weight", 0.0) }.mapNotNull { l ->
            val p = l.optJSONArray("at") ?: return@mapNotNull null
            OverlayItem.Label(DoubleArray(3) { p.optDouble(it) - c[it] }, said(l, words), OverlayStyle.NUMBER)
        }
        gl?.setMarks(items)
    }

    /** `3/B  37.3 t`, `Bedroom 1: 654 kg/m²`, `88 %`. */
    private fun said(l: JSONObject, words: LoadsWords): String {
        val number = when {
            !l.isNull("share") -> words.share(l.getDouble("share"))
            !l.isNull("kpa") -> words.press(l.getDouble("kpa"))
            !l.isNull("kn_m") -> words.run(l.getDouble("kn_m"))
            else -> words.mass(l.optDouble("kn", 0.0))
        }
        VersionChanges.text(l, "axes")?.let { return "$it  $number" }
        return VersionChanges.text(l, "name")?.let { "$it: $number" } ?: number
    }

    // ---------------------------------------------------------------- the list

    private fun change(to: LoadsLook) {
        if (to == look) return
        val picture = to.copy(labels = look.labels) != look
        look = to
        card = null
        if (picture) paint() else labels()
        showList()
    }

    private fun showList() {
        val all = house ?: return
        val words = LoadsWords(say, look.newtons)
        column.removeAllViews()
        card?.let { showCard(it) }
        column.addView(caption(getString(R.string.loads_weighs, words.mass(all.houseKn)), 20f).apply {
            setTypeface(typeface, Typeface.BOLD)
            CadUi.darkText(this)
        })
        column.addView(caption(all.heads(say, words).joinToString(" ")))
        val wrong = all.warnings(say)
        if (wrong.isNotEmpty()) column.addView(caption(SpannableStringBuilder().also { colored(it, wrong.joinToString("\n") { w -> "⚠ $w" }, VersionPicture.CHANGED) }))
        for (m in LoadsLook.Mode.entries) column.addView(choice(getString(m.word), look.mode == m) { change(look.copy(mode = m)) })
        when (look.mode) {
            LoadsLook.Mode.BEAR -> {
                column.addView(caption(getString(if (look.kind == LoadsLook.Kind.PILE) R.string.loads_a_piles else R.string.loads_a_bear)))
                for (k in all.kinds) column.addView(choice(getString(k.word), look.kind == k) { change(look.copy(kind = k)) })
                showScale(words)
            }
            LoadsLook.Mode.LOADS -> {
                column.addView(caption(getString(R.string.loads_a_loads)))
                column.addView(choice(getString(R.string.loads_whole), look.part == null) { change(look.copy(part = null)) })
                for (p in all.parts) column.addView(choice(nameOf(p), look.part == p.key) { change(look.copy(part = p.key)) })
            }
            LoadsLook.Mode.WAY -> column.addView(caption(getString(R.string.loads_a_way)))
        }
        showCases(all, words)
        column.addView(CadUi.pill(this, getString(R.string.loads_combination, all.combinationName(look.combination, say, words)), if (look.combination != null) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { askCombination(all, words) })
        column.newGroup()
        column.addView(choice(getString(R.string.loads_walls), look.walls) { change(look.copy(walls = !look.walls)) })
        column.addView(choice(getString(R.string.loads_labels), look.labels) { change(look.copy(labels = !look.labels)) })
        column.addView(choice(getString(R.string.loads_newtons), look.newtons) { change(look.copy(newtons = !look.newtons)) })
        column.newGroup()
        column.addView(saveButton("loads") { all.sheets(getString(screenTitle), title, look, say) })
        column.addView(CadUi.pill(this, getString(R.string.loads_other_file), glyph = Glyph(R.drawable.ic_folder, R.string.loads_pick)) { showChoice(getString(R.string.loads_pick)) })
        if (look.mode == LoadsLook.Mode.BEAR) showBearers(words)
    }

    private fun choice(label: String, on: Boolean, act: () -> Unit): Pill = CadUi.pill(this, label, if (on) CadUi.Look.PRIMARY else CadUi.Look.NORMAL, onClick = act).apply { isSelected = on }

    private fun nameOf(p: HouseLoads.Place): String = p.name ?: getString(if (p.key == "roof") R.string.loads_1_roof else R.string.loads_p_base)

    /** What the colours of the parts stand for. */
    private fun showScale(words: LoadsWords) {
        val at = shown?.takeIf { it.look.mode == look.mode && it.look.kind == look.kind } ?: return
        val shares = at.labels.any { !it.isNull("share") }
        fun number(x: Double) = if (shares) words.number(x * 100, 0) else words.number(x, 3)
        val text = SpannableStringBuilder()
        for (r in at.paint?.legend.orEmpty()) {
            if (r.none) continue
            if (text.isNotEmpty()) text.append('\n')
            colored(text, "■  ", r.rgb)
            text.append(when {
                r.from == null -> "≤ ${number(r.to ?: 0.0)}"
                r.to == null -> "> ${number(r.from)}"
                else -> "${number(r.from)} – ${number(r.to)}"
            })
            text.append(if (shares) " %" else " " + getString(if (at.look.newtons) R.string.loads_u_kn else R.string.loads_u_t, "").trim())
        }
        // on the ground of the picture, or the darkest colour would be lost in the panel
        if (text.isNotEmpty()) column.addView(caption(text, 14f).apply {
            setTextColor(getColor(R.color.textPrimary))
            setBackgroundColor(PAPER)
            setPadding(dp(12), dp(8), dp(12), dp(8))
        })
    }

    /** The load cases, with their colours where the picture has them, and what they weigh here; a touch switches one off. */
    private fun showCases(all: HouseLoads, words: LoadsWords) {
        column.addView(caption(getString(R.string.loads_cases)))
        val factors = all.factors(look)
        val sums = shown?.takeIf { it.look == look.copy(labels = it.look.labels) }?.sums
        for ((i, c) in all.cases.withIndex()) {
            val on = c.id !in look.off
            val text = SpannableStringBuilder()
            // where the colours of the picture stand for something else, a load case has none
            if (look.mode == LoadsLook.Mode.LOADS) colored(text, if (on) "■  " else "□  ", c.color) else text.append(if (on) "✔  " else "–  ")
            text.append(c.name)
            if (on) text.append("  ·  ${words.mass(sums?.getOrNull(i) ?: (c.kn * factors[i]))}")
            column.addView(CadUi.listRow(this, "") { change(look.copy(off = if (on) look.off + c.id else look.off - c.id)) }.apply {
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
        GrowingRows(column, rows.size) { i ->
            val l = rows[i]
            val name = VersionChanges.text(l, "axes") ?: VersionChanges.text(l, "id").orEmpty()
            val number = if (l.isNull("share")) words.mass(much(l)) else words.share(much(l))
            CadUi.listRow(this, "$name  ·  $number") { open(l.optString("guid"), go = true) }
        }
    }

    // ---------------------------------------------------------------- a touch

    override fun onPicked(id: Int) {
        val at = shown ?: return
        if (id and SceneLayer.PICKED != 0) {
            val thing = at.items.getOrNull((id and SceneLayer.PICKED.inv()) - 1) ?: return
            return if (thing.isNull("load")) open(thing.optString("guid"), go = false) else ask({ put("load", thing.getInt("load")) }) { HouseLoads.loadCard(it, LoadsWords(say, look.newtons), say) }
        }
        val guid = mesh?.guidOf(id)
        if (guid != null) return open(guid, go = false)
        gl?.setSelected(0)
        if (card == null) return
        card = null
        showList()
    }

    /** The card of the part [guid]; [go]: the camera goes there. */
    private fun open(guid: String, go: Boolean) {
        val model = mesh ?: return
        val id = model.idOf(guid)
        id?.let { gl?.setSelected(it) }
        if (go) id?.let { model.element(it) }?.let { e -> goTo(DoubleArray(6) { k -> (if (k < 3) e.lo[k] else e.hi[k - 3]) + model.centre[k % 3] }, listOf(guid)) }
        ask({ put("of", guid) }) { HouseLoads.partCard(it, LoadsWords(say, look.newtons), say) }
    }

    /** What the core says to a touch, for the cases and the combination that are on. */
    private fun ask(what: JSONObject.() -> Unit, words: (JSONObject) -> Pair<String, List<String>>) {
        val all = house ?: return
        val want = look
        worker.execute {
            val got = runCatching {
                words(request {
                    want.into(this, all.cases)
                    what()
                })
            }
            runOnUiThread {
                if (isDestroyed || look != want) return@runOnUiThread
                got.onSuccess {
                    card = it
                    showList()
                    scroll.scrollTo(0, 0)
                }.onFailure { note(getString(R.string.loads_not_told)) }
            }
        }
    }

    private fun showCard(said: Pair<String, List<String>>) {
        val text = SpannableStringBuilder()
        colored(text, said.first, getColor(R.color.accent), bold = true)
        for (line in said.second) text.append('\n').append(line)
        column.addView(CadUi.listRow(this, "") {
            card = null
            gl?.setSelected(0)
            showList()
        }.apply {
            maxLines = Int.MAX_VALUE
            ellipsize = null
            this.text = text
            isSelected = true
        })
    }

    companion object {
        private const val STATE_LOOK = "look"
        private const val EXTRA_ASKED = "com.sikkatu.sikkatucad.loads.ASKED"
        private const val MOST_BYTES = 64 shl 20

        /** Other files of an exchange folder: its title, the passports of edits, answers to a sheet. */
        private val NO_LOADS = Regex("""(^folder|\.edited(-\d+)?|\.answer)\.json$""", RegexOption.IGNORE_CASE)

        /** The background of the 3D view. */
        private const val PAPER = 0xFFEEF1F5.toInt()

        /** [asked]: what a program wants to be shown (`loads` of `show`). */
        fun start(from: Activity, session: Long, title: String, uri: Uri?, asked: String? = null) =
            PictureListActivity.start(from, LoadsActivity::class.java, session, title, uri) { putExtra(EXTRA_ASKED, asked) }

        /** The colours that a `show` asks for are those of the loads: what it says of them. */
        fun askedIn(look: String?): String? = look?.let { runCatching { JSONObject(it).optJSONObject("loads")?.toString() }.getOrNull() }
    }
}
