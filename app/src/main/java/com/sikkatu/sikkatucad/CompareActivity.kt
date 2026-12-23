// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.net.Uri
import android.os.Bundle
import android.text.SpannableStringBuilder
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.TextView
import org.json.JSONObject

/**
 * Two versions of a drawing or of a model side by side in one picture: what was added, removed and changed, one entry for
 * one edit (`compare` of the core), and a touch on an entry goes to its place. The other version is the second file of
 * [PictureListActivity]; the open document is only read.
 */
class CompareActivity : PictureListActivity(), DxfCanvasView.Listener {

    private var canvas: DxfCanvasView? = null
    private var isModel = false

    override val screenTitle: Int get() = R.string.cmp_title
    override val exportName: String get() = "changes"

    /** The other version is the newer one. */
    private var swapped = false
    private var look = VersionPicture.Look.BOTH
    private var found: VersionChanges? = null

    /** The entry that was touched, and the sheet of the drawing in the picture; null: the model. */
    private var chosen: Int? = null
    private var sheet: String? = null
    private var rows: Map<Int, TextView> = emptyMap()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        isModel = intent.getBooleanExtra(EXTRA_MODEL, false)
        val again = otherOf(savedInstanceState)
        if (again != null) {
            swapped = savedInstanceState?.getBoolean(STATE_SWAPPED) == true
            chosenFile(again.first, again.second)
        } else {
            showChoice()
        }
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        outState.putBoolean(STATE_SWAPPED, swapped)
    }

    override fun pictures(): List<View> = listOfNotNull<View>(canvas) + super.pictures()

    // ---------------------------------------------------------------- which version

    override fun fits(name: String): Boolean {
        val ext = name.substringAfterLast('.', "").lowercase()
        return if (isModel) ext == "ifc" else ext == "dxf" || ext == "dwg"
    }

    private fun showChoice() {
        found = null
        heading.text = getString(R.string.cmp_title)
        tell(getString(R.string.cmp_choose, title))
        column.removeAllViews()
        column.addView(CadUi.pill(this, getString(R.string.cmp_pick), CadUi.Look.PRIMARY, Glyph(R.drawable.ic_folder, R.string.cmp_pick)) { pick.launch(arrayOf("*/*")) })
        val own = intent.data
        if (own != null) column.addView(CadUi.listRow(this, getString(R.string.cmp_saved)) { chosenFile(own, title) })
        offerFiles { other == null }
    }

    override fun chosenFile(uri: Uri, name: String) {
        if (!fits(name)) {
            tell(getString(R.string.cmp_wrong_kind))
            return
        }
        other = uri
        otherName = name
        chosen = null
        sheet = null
        tell(getString(R.string.cmp_busy))
        column.removeAllViews()
        worker.execute {
            closeOther()
            val opened = runCatching { open(uri, name) }.onSuccess { otherSession = it }
            runOnUiThread { if (!isDestroyed) opened.onSuccess { compare() }.onFailure { failed(it) } }
        }
    }

    private fun failed(t: Throwable) {
        showChoiceAgain()
        tell(DrawingEditor.message(t))
    }

    private fun showChoiceAgain() {
        other = null
        showChoice()
    }

    // ---------------------------------------------------------------- the comparison

    private val newer: Long get() = if (swapped) otherSession else mine
    private val older: Long get() = if (swapped) mine else otherSession

    private fun compare() {
        tell(getString(R.string.cmp_busy))
        heading.text = if (swapped) "$title → $otherName" else "$otherName → $title"
        val (new, old) = newer to older
        worker.execute {
            val got = runCatching {
                val request = JSONObject().put("op", "compare").put("with", JSONObject().put("session", old)).put("max_reply_bytes", 0)
                VersionChanges(CadBridge.call(new, request).getOrThrow(), say)
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess {
                    found = it
                    chosen = null
                    sheet = null
                    showList(it)
                    paint(keepView = false)
                }.onFailure { failed(it) }
            }
        }
    }

    /** The picture for [look] and [sheet]; [then] runs when it is there. */
    private fun paint(keepView: Boolean, then: () -> Unit = {}) {
        val changes = found ?: return
        val (new, old) = newer to older
        val (at, how) = sheet to look
        worker.execute {
            val things = changes.changes.filter { it.sheet == at }.flatMap { it.things }
            val made = runCatching {
                if (isModel) {
                    val now = if (how == VersionPicture.Look.WAS) null else meshes(new)
                    // of the old model only what is gone from its place, unless all of it is looked at
                    val gone = things.filter { it.kind == VersionChanges.Kind.REMOVED || it.kind == VersionChanges.Kind.CHANGED && it.body }.map { it.was }
                    val was = if (how == VersionPicture.Look.NOW || how == VersionPicture.Look.BOTH && gone.isEmpty()) null else meshes(old, if (how == VersionPicture.Look.BOTH) gone else null)
                    VersionPicture.model(was, now, things, how)
                } else {
                    VersionPicture.drawing(scene(old, at), scene(new, at), things, how)
                }
            }
            runOnUiThread {
                if (isDestroyed || found !== changes || look != how || sheet != at) return@runOnUiThread
                made.onSuccess {
                    tell(null)
                    show(it, keepView)
                    then()
                }.onFailure { tell(DrawingEditor.message(it)) }
            }
        }
    }

    private fun scene(session: Long, layout: String?): DxfDocument {
        val request = JSONObject().put("op", "scene")
        layout?.let { request.put("layout", it) }
        return SceneLoader.fromSceneJson(title, CadBridge.call(session, request).getOrThrow())
    }

    private fun show(what: Any, keepView: Boolean) {
        if (what is MeshModel) return show(model = what, keepView = keepView)
        if (what !is DxfDocument) return
        val view = canvas ?: DxfCanvasView(this).also {
            it.listener = this
            canvas = it
            picture.addView(it, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        }
        // another picture of the same place, not the same drawing after an edit
        val place = view.sheetView().takeIf { keepView }
        view.setDocument(what)
        place?.let { view.showView(it) }
    }

    // ---------------------------------------------------------------- the list

    private fun showList(all: VersionChanges) {
        column.removeAllViews()
        scroll.scrollTo(0, 0)
        if (all.changes.isEmpty()) {
            column.addView(caption(getString(R.string.cmp_same), 16f))
        } else {
            val legend = SpannableStringBuilder()
            for ((kind, label) in listOf(VersionChanges.Kind.ADDED to R.string.cmp_added, VersionChanges.Kind.REMOVED to R.string.cmp_removed, VersionChanges.Kind.CHANGED to R.string.cmp_changed)) {
                if (legend.isNotEmpty()) legend.append("   ")
                colored(legend, "${kind.sign} ${getString(label, all.count(kind))}", VersionPicture.colorOf(kind))
            }
            column.addView(caption(resources.getQuantityString(R.plurals.cmp_edits, all.changes.size, all.changes.size), 16f))
            column.addView(caption(legend))
            for ((l, label) in listOf(VersionPicture.Look.BOTH to R.string.cmp_both, VersionPicture.Look.WAS to R.string.cmp_was, VersionPicture.Look.NOW to R.string.cmp_now)) {
                column.addView(CadUi.pill(this, getString(label), if (l == look) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { lookAt(l) })
            }
        }
        column.newGroup()
        if (all.changes.isNotEmpty()) column.addView(saveButton("changes") { all.sheets(getString(R.string.cmp_title), heading.text.toString()) })
        column.addView(CadUi.pill(this, getString(R.string.cmp_swap), glyph = Glyph(R.drawable.ic_i_compare, R.string.tip_cmp_swap)) {
            swapped = !swapped
            compare()
        })
        column.addView(CadUi.pill(this, getString(R.string.cmp_other), glyph = Glyph(R.drawable.ic_folder, R.string.cmp_other)) { showChoiceAgain() })
        val made = HashMap<Int, TextView>()
        rows = made
        GrowingRows(column, all.changes.size) { i -> CadUi.listRow(this, "") { choose(i) }.also { made[i] = it; word(it, all.changes[i], i == chosen) } }
    }

    /** The words of an entry; the one that is chosen tells what followed from it object by object. */
    private fun word(row: TextView, c: VersionChanges.Change, open: Boolean) {
        val text = SpannableStringBuilder()
        colored(text, "${c.kind.sign} ${c.said.title}", VersionPicture.colorOf(c.kind), bold = true)
        c.sheet?.let { text.append(" · ").append(getString(R.string.cmp_sheet, it)) }
        c.said.words.forEach { text.append('\n').append(it) }
        if (!open) {
            c.after?.let { text.append('\n').append(it) }
        } else {
            for (o in c.others.take(TOLD)) {
                text.append('\n')
                colored(text, "${o.kind.sign} ${o.title}", VersionPicture.colorOf(o.kind))
                if (o.words.isNotEmpty()) text.append(": ").append(o.words.joinToString("; "))
            }
            if (c.others.size > TOLD) text.append('\n').append(getString(R.string.cmp_more, c.others.size - TOLD))
        }
        row.maxLines = Int.MAX_VALUE
        row.ellipsize = null
        row.text = text
        row.isSelected = open
    }

    private fun lookAt(l: VersionPicture.Look) {
        if (l == look) return
        look = l
        found?.let {
            showList(it)
            paint(keepView = true)
        }
    }

    /** An entry was touched in the list or in the picture: its words in full, and its place. */
    private fun choose(i: Int, go: Boolean = true) {
        val all = found?.changes ?: return
        val before = chosen
        chosen = i
        before?.let { b -> rows[b]?.let { word(it, all[b], false) } }
        rows[i]?.let { word(it, all[i], true) }
        if (!go) {
            rows[i]?.let { r -> scroll.post { scroll.smoothScrollTo(0, r.top) } }
            return
        }
        val c = all[i]
        if (c.box == null) return
        if (c.sheet != sheet) {
            sheet = c.sheet
            paint(keepView = false) { goTo(c) }
        } else {
            goTo(c)
        }
    }

    private fun goTo(c: VersionChanges.Change) {
        val b = c.box ?: return
        canvas?.takeIf { b.size >= 4 }?.let { view ->
            // with what stands round it, so that the place is recognised
            val rim = maxOf(b[2] - b[0], b[3] - b[1]) * 0.4
            view.showArea(RectBounds(b[0] - rim, b[1] - rim, b[2] + rim, b[3] + rim))
        }
        if (isModel) goTo(b, c.things.flatMap { listOf(it.key, it.was) })
    }

    // ---------------------------------------------------------------- touches on the picture

    override fun onMeasureUpdated(text: String?) = Unit

    override fun onSelectionChanged(selection: Picked?) = Unit

    /** The smallest of the entries whose place was touched. */
    override fun onCanvasTap(x: Double, y: Double, tolerance: Double) {
        val all = found?.changes ?: return
        all.withIndex().filter { (_, c) ->
            val b = c.box
            c.sheet == sheet && b != null && b.size >= 4 && x >= b[0] - tolerance && x <= b[2] + tolerance && y >= b[1] - tolerance && y <= b[3] + tolerance
        }.minByOrNull { (_, c) -> (c.box!![2] - c.box[0]) * (c.box[3] - c.box[1]) }?.let { choose(it.index, go = false) }
    }

    override fun onPicked(id: Int) {
        val guid = mesh?.guidOf(id) ?: return
        val i = found?.changes?.indexOfFirst { c -> c.things.any { it.key == guid || it.was == guid } } ?: return
        if (i < 0) return
        gl?.setSelected(id)
        choose(i, go = false)
    }

    companion object {
        private const val EXTRA_MODEL = "com.sikkatu.sikkatucad.compare.MODEL"
        private const val STATE_SWAPPED = "swapped"

        /** So many objects are told one by one. */
        private const val TOLD = 40

        /** Compares the open document [session], which was read from [uri] and is called [title], with another version. */
        fun start(from: Activity, session: Long, title: String, uri: Uri?, model: Boolean) =
            PictureListActivity.start(from, CompareActivity::class.java, session, title, uri) { putExtra(EXTRA_MODEL, model) }
    }
}
