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
import androidx.annotation.StringRes
import org.json.JSONObject

/** What the core says of a file beside a model. */
interface HouseFile {
    val file: String
}

/** What a screen of such a file shows: goes to the core as the request, and is kept while the screen is away. */
interface HouseLook {
    /** Names and numbers over the picture. */
    val labels: Boolean

    /** The same as far as the core makes the picture: the names come and go without it. */
    val drawn: HouseLook

    fun encode(): String
}

/**
 * What SIKKATU reckons of a house and writes beside its model, over that model: the loads ([LoadsActivity]) and the results
 * of the calculation ([ResultsActivity]). The model and its file stay as they are; the core reckons and lays out
 * everything, here it is shown: the colours, the layer over the model with its names and numbers, and the card of what was
 * touched.
 */
abstract class HouseFileActivity<H : HouseFile, L : HouseLook> : PictureListActivity() {

    protected class Words(@StringRes val busy: Int, @StringRes val pick: Int, @StringRes val wrongKind: Int, @StringRes val tooLarge: Int, @StringRes val notTold: Int)

    /** The operation of the core, by which the file ends too: `loads` of `house.loads.json`. */
    protected abstract val op: String
    protected abstract val words: Words
    protected abstract var look: L
    protected var house: H? = null
        private set

    /** What the core says of the other of the two, which lies beside the model too; null: it does not. */
    @Volatile protected var neighbour: JSONObject? = null
        private set

    protected abstract fun fileOf(o: JSONObject): H
    protected abstract fun decode(text: String?): L

    /** What a program asked to be shown, with the names that [house] knows. */
    protected abstract fun asked(o: JSONObject, house: H): L

    /** [look] without what [house] does not have: another file has other cases, combinations and storeys. */
    protected abstract fun fitted(look: L, house: H): L

    /** The fields of the operation for [look]. */
    protected abstract fun into(o: JSONObject, look: L, house: H): JSONObject

    /** What stands over the picture at a place, in the words of the screen. */
    protected abstract fun said(label: JSONObject): String

    /** Whether something of the picture moves by itself. */
    protected open fun flows(look: L): Boolean = false

    /** The panel beside the picture, under the card. */
    protected abstract fun fill(house: H)

    /** A thing of the layer was touched. */
    protected abstract fun touched(thing: JSONObject)

    /** The card of a part of the frame (`of` of the core). */
    protected abstract fun partCard(o: JSONObject): Pair<String, List<String>>

    private var wanted: JSONObject? = null

    /** The numbers of the elements of [mesh], as the core gave them with it. */
    private var ids: List<String> = emptyList()
    private lateinit var overlay: GlOverlayView

    /** What is on the picture now: the things of the layer, the colours, the names and numbers, and all that the core said of it. */
    protected class Shown<L>(val look: L, val items: List<JSONObject>, val paint: LookPaint?, val labels: List<JSONObject>, val meta: JSONObject)

    protected var shown: Shown<L>? = null
        private set
    private var card: Pair<String, List<String>>? = null

    /** Counts the pictures that were asked for: only the last one is of interest. */
    @Volatile private var turn = 0

    override val exportName: String get() = op

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        look = decode(savedInstanceState?.getString(STATE_LOOK))
        if (savedInstanceState == null) wanted = intent.getStringExtra(EXTRA_ASKED)?.let { runCatching { JSONObject(it) }.getOrNull() }
        otherOf(savedInstanceState)?.let { chosenFile(it.first, it.second) } ?: load(null)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putString(STATE_LOOK, look.encode())
    }

    override fun pictures(): List<View> = super.pictures() + if (::overlay.isInitialized) listOf(overlay) else emptyList()

    // ---------------------------------------------------------------- the file

    override fun fits(name: String): Boolean =
        name.endsWith(".json", ignoreCase = true) && !OTHER_JSON.containsMatchIn(name) && KINDS.none { it != op && name.endsWith(".$it.json", ignoreCase = true) }

    override fun chosenFile(uri: Uri, name: String) {
        if (!name.endsWith(".json", ignoreCase = true)) return note(getString(words.wrongKind))
        other = uri
        otherName = name
        load(uri to name)
    }

    /** Reads the file that lies beside the model, or [file], and the model itself when it is not there yet. */
    private fun load(file: Pair<Uri, String>?) {
        tell(getString(words.busy))
        column.removeAllViews()
        heading.text = "${getString(screenTitle)} · $title"
        val needed = mesh == null
        worker.execute {
            val got = runCatching {
                val with = file?.let { (uri, name) ->
                    val input = SceneLoader.apiFileOf(this, uri)?.inputStream() ?: contentResolver.openInputStream(uri) ?: error("cannot read $uri")
                    val bytes = input.use { it.readBytes() }.also { require(it.size <= MOST_BYTES) { getString(words.tooLarge) } }
                    JSONObject().put("text", bytes.toString(Charsets.UTF_8)).put("name", name)
                }
                val said = fileOf(request { with?.let { put("with", it) } })
                neighbour = CadBridge.call(mine, JSONObject().put("op", KINDS.first { it != op })).getOrNull()
                val body = if (needed) meshes(mine) else null
                Triple(said, body, body?.let { MeshModel.parse(it.bytes, it.ids) })
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { (said, body, model) ->
                    house = said
                    if (file != null) heading.text = "${getString(screenTitle)} · $title + ${said.file}"
                    wanted?.let { look = asked(it, said) }
                    wanted = null
                    look = fitted(look, said)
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

    protected fun request(more: JSONObject.() -> Unit): JSONObject =
        CadBridge.call(mine, JSONObject().put("op", op).put("lang", AppLanguage.current).put("max_reply_bytes", 0).apply(more)).getOrThrow()

    /** There is no file, or none that can be read: one can be chosen. [why] stands in place of the picture. */
    protected fun showChoice(why: String) {
        tell(why)
        column.removeAllViews()
        scroll.scrollTo(0, 0)
        column.addView(CadUi.pill(this, getString(words.pick), CadUi.Look.PRIMARY, Glyph(R.drawable.ic_folder, words.pick)) { pick.launch(arrayOf("*/*")) })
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
    private var busyWith: L? = null

    /** The picture for [look]; the camera stays. */
    private fun paint() {
        val all = house ?: return
        val want = look
        val now = ++turn
        busyWith = want
        worker.execute {
            if (now != turn) return@execute
            val made = runCatching {
                val q = into(JSONObject().put("op", op), want, all).put("bundle", true)
                val bundle = CadBridge.callBytes(mine, q).getOrThrow()
                if (bundle.isEmpty()) {
                    CadBridge.call(mine, q).getOrThrow() // the reason of the failure
                    error("$op returned no picture")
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

    private fun show(want: L, meta: JSONObject, layer: SceneLayer) {
        val model = mesh ?: return
        val view = gl ?: return
        val said = meta.optJSONObject("paint")
        val paint = LookPaint.parse(said, ids)
        shown = Shown(want, VersionChanges.objects(meta.optJSONArray("items")), paint, VersionChanges.objects(meta.optJSONArray("labels")), meta)
        val asked = said?.optJSONArray("shown")?.let { a -> IntArray(a.length()) { a.optInt(it) } }
        view.setLook(LookTable(model, null, Look(), paint, asked))
        view.setLayer(layer, flows = flows(want) && !still())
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
        val items = if (!look.labels) emptyList() else at.labels.sortedByDescending { it.optDouble("weight", 0.0) }.mapNotNull { l ->
            val p = l.optJSONArray("at") ?: return@mapNotNull null
            OverlayItem.Label(DoubleArray(3) { p.optDouble(it) - c[it] }, said(l), OverlayStyle.NUMBER)
        }
        gl?.setMarks(items)
    }

    // ---------------------------------------------------------------- the list

    protected fun change(to: L) {
        if (to == look) return
        val picture = to.drawn != look.drawn
        look = to
        card = null
        if (picture) paint() else labels()
        showList()
    }

    protected fun showList() {
        val all = house ?: return
        column.removeAllViews()
        card?.let { showCard(it) }
        fill(all)
    }

    /** From the loads to the results and back, when both lie beside the model. */
    protected fun neighbourPill(): Pill? {
        if (neighbour == null) return null
        val other = KINDS.first { it != op }
        val word = if (other == "loads") R.string.loads_title else R.string.results_title
        return CadUi.pill(this, getString(word), glyph = ButtonGlyphs.of(word)) {
            start(this, other, mine, title, intent.data, null)
            finish()
        }
    }

    protected fun choice(label: String, on: Boolean, act: () -> Unit): Pill = CadUi.pill(this, label, if (on) CadUi.Look.PRIMARY else CadUi.Look.NORMAL, onClick = act).apply { isSelected = on }

    protected fun headline(text: String) = column.addView(caption(text, 20f).apply {
        setTypeface(typeface, Typeface.BOLD)
        CadUi.darkText(this)
    })

    protected fun warnings(all: List<String>) {
        if (all.isNotEmpty()) column.addView(caption(SpannableStringBuilder().also { colored(it, all.joinToString("\n") { w -> "⚠ $w" }, VersionPicture.CHANGED) }))
    }

    /** What the colours of the picture stand for, a line for each; on the ground of the picture, or the darkest would be lost in the panel. */
    protected fun scale(rows: List<Pair<Int?, String>>) {
        if (rows.isEmpty()) return
        val text = SpannableStringBuilder()
        for ((rgb, words) in rows) {
            if (text.isNotEmpty()) text.append('\n')
            rgb?.let { colored(text, "■  ", it) }
            text.append(words)
        }
        column.addView(caption(text, 14f).apply {
            setTextColor(getColor(R.color.textPrimary))
            setBackgroundColor(PAPER)
            setPadding(dp(12), dp(8), dp(12), dp(8))
        })
    }

    /** The steps of the colours of the parts, each number in the words of [say]. */
    protected fun steps(paint: LookPaint?, unit: String, say: (Double) -> String): List<Pair<Int?, String>> = paint?.legend.orEmpty().filter { !it.none }.map { r ->
        r.rgb to when {
            r.from == null -> "≤ ${say(r.to ?: 0.0)}"
            r.to == null -> "> ${say(r.from)}"
            else -> "${say(r.from)} – ${say(r.to)}"
        } + " $unit"
    }

    /** A row of the list that says more than one line. */
    protected fun row(text: CharSequence, act: () -> Unit): View = CadUi.listRow(this, "", act).apply {
        maxLines = Int.MAX_VALUE
        ellipsize = null
        this.text = text
    }

    // ---------------------------------------------------------------- a touch

    override fun onPicked(id: Int) {
        val at = shown ?: return
        if (id and SceneLayer.PICKED != 0) return touched(at.items.getOrNull((id and SceneLayer.PICKED.inv()) - 1) ?: return)
        val guid = mesh?.guidOf(id)
        if (guid != null) return open(guid, go = false)
        gl?.setSelected(0)
        if (card == null) return
        card = null
        showList()
    }

    /** The card of the part [guid]; [go]: the camera goes there; [more]: a place of it. */
    protected fun open(guid: String, go: Boolean, more: JSONObject.() -> Unit = {}) {
        val model = mesh ?: return
        val id = model.idOf(guid)
        id?.let { gl?.setSelected(it) }
        if (go) id?.let { model.element(it) }?.let { e -> goTo(DoubleArray(6) { k -> (if (k < 3) e.lo[k] else e.hi[k - 3]) + model.centre[k % 3] }, listOf(guid)) }
        ask({
            put("of", guid)
            more()
        }) { partCard(it) }
    }

    /** What the core says to a touch, for the picture that is on. */
    protected fun ask(what: JSONObject.() -> Unit, words: (JSONObject) -> Pair<String, List<String>>) {
        val all = house ?: return
        val want = look
        worker.execute {
            val got = runCatching {
                words(request {
                    into(this, want, all)
                    what()
                })
            }
            runOnUiThread {
                if (isDestroyed || look != want) return@runOnUiThread
                got.onSuccess {
                    card = it
                    showList()
                    scroll.scrollTo(0, 0)
                }.onFailure { note(getString(this.words.notTold)) }
            }
        }
    }

    private fun showCard(said: Pair<String, List<String>>) {
        val text = SpannableStringBuilder()
        colored(text, said.first, getColor(R.color.accent), bold = true)
        for (line in said.second) text.append('\n').append(line)
        column.addView(row(text) {
            card = null
            gl?.setSelected(0)
            showList()
        }.apply { isSelected = true })
    }

    companion object {
        private const val STATE_LOOK = "look"
        private const val EXTRA_ASKED = "com.sikkatu.sikkatucad.house.ASKED"
        private const val MOST_BYTES = 64 shl 20

        /** The files that lie beside a model, by what they end with. */
        private val KINDS = listOf("loads", "results")

        /** Other files of an exchange folder: its title, the passports of edits, answers to a sheet. */
        private val OTHER_JSON = Regex("""(^folder|\.edited(-\d+)?|\.answer)\.json$""", RegexOption.IGNORE_CASE)

        /** The background of the 3D view. */
        private const val PAPER = 0xFFEEF1F5.toInt()

        /** Starts the screen of the `loads` or of the `results`, which is [what]; [asked]: what a program wants to be shown (the field of `show`). */
        fun start(from: Activity, what: String, session: Long, title: String, uri: Uri?, asked: String?) =
            PictureListActivity.start(from, if (what == "loads") LoadsActivity::class.java else ResultsActivity::class.java, session, title, uri) { putExtra(EXTRA_ASKED, asked) }

        /** The colours that a `show` asks for are those of the loads or of the results: which, and what it says of them. */
        fun askedIn(look: String?): Pair<String, String>? {
            val o = look?.let { runCatching { JSONObject(it) }.getOrNull() } ?: return null
            return KINDS.firstNotNullOfOrNull { k -> o.optJSONObject(k)?.let { k to it.toString() } }
        }
    }
}
