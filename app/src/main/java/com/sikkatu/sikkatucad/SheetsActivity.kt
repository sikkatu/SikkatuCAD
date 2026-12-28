// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import java.io.File
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import org.json.JSONArray
import org.json.JSONObject

/**
 * The sheets of the open model (`sheet_set`): each in a frame with a title block and a number, the general data first. They lie
 * in a folder of the app, one drawing each, and stay there: the next time the screen says which of them the model has outgrown,
 * and brings them up to date with what a person has written into them.
 */
class SheetsActivity : PictureListActivity() {

    override val screenTitle: Int get() = R.string.sh_title
    override val exportName: String get() = "sheets"

    private lateinit var pages: PdfPages
    private lateinit var home: File
    private var wish = SheetWish(JSONObject())
    private var names = JSONObject()
    private var list: SheetList? = null
    private var chosen = 0
    private var working = false

    private val prefs get() = getSharedPreferences("sheets", MODE_PRIVATE)
    private val pdf get() = File(home, "${title.substringBeforeLast('.').ifEmpty { "sheets" }}.pdf")
    private val stamp get() = home.listFiles().orEmpty().firstOrNull { it.nameWithoutExtension == STAMP }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        heading.text = getString(R.string.sh_heading, title)
        home = folderOf(this, title, intent.data)
        pages = PdfPages(this) { choose(it, turn = false) }
        picture.addView(pages, 0, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        wish = SheetWish(runCatching { JSONObject(File(home, ANSWERS).readText()) }.getOrElse { JSONObject().put("lang", first()) })
        look()
    }

    override fun onDestroy() {
        pages.close()
        super.onDestroy()
    }

    override fun pictures(): List<View> = listOf(pages)

    /** The language of the sheets that a person has not chosen yet: that of the last ones, else that of the app. */
    private fun first(): String = last().optString("lang").ifEmpty { AppLanguage.current.takeIf { it in setOf("ru", "en", "zh", "es", "th") } ?: "en" }

    private fun last(): JSONObject = runCatching { JSONObject(prefs.getString(LAST, null) ?: "{}") }.getOrDefault(JSONObject())

    // ---------------------------------------------------------------- the core

    private fun request(op: String, session: Long = mine, more: JSONObject.() -> Unit): JSONObject =
        CadBridge.call(session, JSONObject().put("op", op).put("max_reply_bytes", 0).apply(more)).getOrThrow()

    /** The drawings of the set in the order of their numbers. */
    private fun drawings(): List<File> = File(home, DRAWINGS).listFiles().orEmpty().filter { it.extension == "dxf" }
        .sortedBy { placeInSet(it.name) }

    /** What the sheets are, and how they stand to the model as it is now. Nothing is written. */
    private fun look(): Unit = work(getString(R.string.sh_busy), {
        names = request("sheet_set") { put("about", true) }
        val old = drawings()
        if (old.isEmpty()) null
        else SheetList(request("sheet_set") { put("old", paths(old)).put("dry", true) }, say).also { l ->
            // the pages stand as the list does
            if (!pdf.isFile || old.any { d -> d.lastModified() > pdf.lastModified() }) print(old.sortedBy { d -> l.sheets.indexOfFirst { it.old == d.name }.takeIf { it >= 0 } ?: l.sheets.size })
        }
    }) { found ->
        list = found
        show()
        turnPages()
        // of a model with bars two sets can be made: the person chooses which
        if (found == null && (names.optBoolean("sikkatu") || !names.optBoolean("bars"))) askStamp()
    }

    private fun paths(files: List<File>) = JSONArray(files.map { it.path })

    private fun print(files: List<File>) {
        request("sheets_pdf") { put("drawings", paths(files)).put("path", pdf.path).put("title", title.substringBeforeLast('.')) }
    }

    /**
     * Makes the sheets, or brings those that are there up to date. The sheets of the time before are kept beside them once.
     * [ready]: the sheets of other programs that go into the set; without it those that are in it stay.
     */
    private fun make(ready: List<File>? = null): Unit = work(getString(R.string.sh_busy), {
        val old = drawings()
        val own = stamp
        val reply = request("sheet_set") {
            wish.request(names).let { w -> w.keys().forEach { put(it, w.get(it)) } }
            if (old.isNotEmpty()) put("old", paths(old))
            if (ready != null) put("ready", paths(ready))
            put("stamp_file", own?.path ?: false)
        }
        val into = File(home, DRAWINGS).apply { mkdirs() }
        val before = File(home, BEFORE).apply {
            deleteRecursively()
            mkdirs()
        }
        old.forEach { it.copyTo(File(before, it.name), overwrite = true) }
        val made = VersionChanges.objects(reply.optJSONArray("sheets")).map { s ->
            val file = File(into, s.optString("file"))
            val coming = File(into, "${file.name}.partial")
            coming.writeText(s.optString("text"))
            file to coming
        }
        // all of them are there: now they take the place of the old ones
        old.forEach { it.delete() }
        made.forEach { (file, coming) -> check(coming.renameTo(file)) { getString(R.string.s0038) } }
        File(home, ANSWERS).writeText(wish.json().toString())
        prefs.edit().putString(LAST, wish.forNext().toString()).apply()
        print(made.map { it.first })
        File(home, COMING).deleteRecursively()
        reply.optInt("total")
    }) { n ->
        note(resources.getQuantityString(R.plurals.sh_made, n, n))
        look()
    }

    private fun <T> work(message: String, task: () -> T, then: (T) -> Unit) {
        if (working) return
        working = true
        tell(message)
        worker.execute {
            val got = runCatching(task)
            runOnUiThread {
                working = false
                if (isDestroyed) return@runOnUiThread
                got.onSuccess {
                    tell(null)
                    then(it)
                }.onFailure {
                    tell(DrawingEditor.message(it))
                    show()
                }
            }
        }
    }

    // ---------------------------------------------------------------- the list

    private fun pill(label: Int, look: CadUi.Look = CadUi.Look.NORMAL, act: () -> Unit) = CadUi.pill(this, getString(label), look, ButtonGlyphs.of(label), act)

    private fun show() {
        val at = scroll.scrollY
        column.removeAllViews()
        val found = list
        if (found == null) {
            column.addView(pill(R.string.sh_make, CadUi.Look.PRIMARY) { askStamp() })
            if (names.optBoolean("sikkatu")) offerReady()
            else if (names.optBoolean("bars")) column.addView(pill(R.string.sh_kzh) {
                wish = wish.reinforcement()
                askStamp()
            })
            return
        }
        column.addView(caption(if (found.stale) getString(R.string.sh_all_stale) else getString(R.string.sh_all_fresh), 15f))
        if (found.stale) column.addView(pill(R.string.sh_update, CadUi.Look.PRIMARY) { make() })
        column.addView(pill(R.string.sh_pdf, if (found.stale) CadUi.Look.NORMAL else CadUi.Look.PRIMARY) { PdfActivity.start(this, pdf, 0L, PlotAsk(colors = PlotAsk.Colors.BLACK), false) })
        column.addView(pill(R.string.sh_zip) { saveZip() })
        column.newGroup()
        column.addView(pill(R.string.sh_stamp) { askStamp() })
        column.addView(pill(R.string.sh_content) { askContent() })
        if (stamp == null) column.addView(pill(R.string.sh_own) { askOwn() }) else column.addView(pill(R.string.sh_own_off) { dropOwn() })
        offerReady()
        if (found.sheets.any { it.ready }) column.addView(pill(R.string.sh_ready_off) { make(emptyList()) })
        found.bars?.let { column.addView(caption(it)) }
        if (found.gone.isNotEmpty()) column.addView(caption(getString(R.string.sh_gone, found.gone.joinToString())))
        found.emptyEverywhere?.let { column.addView(caption("✖ $it")) }
        found.sheets.forEachIndexed { i, s ->
            if (s.set != null && s.set != found.sheets.getOrNull(i - 1)?.set) column.addView(caption(s.set, 15f))
            column.addView(row(i, s))
        }
        found.sheets.getOrNull(chosen)?.let { s ->
            val files = drawings()
            // a sheet that is new has no drawing yet
            files.firstOrNull { it.name == (s.old ?: s.file) }?.let { f -> column.addView(CadUi.pill(this, getString(R.string.sh_open, s.no), glyph = ButtonGlyphs.of(R.string.sh_open)) { open(f) }) }
        }
        scroll.post { scroll.scrollTo(0, at) }
    }

    private fun offerReady() {
        if (names.optBoolean("sikkatu") && list?.sheets.orEmpty().none { it.ready }) column.addView(caption(getString(R.string.sh_sikkatu_house)))
        column.addView(pill(R.string.sh_ready) { pickReady.launch(arrayOf("*/*")) })
    }

    private fun row(i: Int, s: SheetList.Sheet) = CadUi.listRow(this, (listOf("${s.no}  ${s.title}") + listOfNotNull(s.state?.let { "⚠ $it" }, s.byHand) + s.problems.map { "✖ $it" }).joinToString("\n")) { choose(i, turn = true) }.apply {
        maxLines = Int.MAX_VALUE
        ellipsize = null
        isSelected = i == chosen
    }

    private fun choose(i: Int, turn: Boolean) {
        if (i == chosen && !turn) return
        chosen = i
        if (turn) pages.show(i)
        show()
    }

    /** The pages on the screen are those of the file as it is now: it is read again when it has been written since. */
    private fun turnPages() {
        val now = pdf.takeIf { it.isFile }?.let { it.lastModified() to it.length() } ?: return
        if (now == seen) return
        seen = now
        pages.open(pdf) {
            seen = null
            note(getString(R.string.pl_no_file))
        }
    }

    /** When the file of the pages on the screen was written, and how long it is. */
    private var seen: Pair<Long, Long>? = null

    override fun onResume() {
        super.onResume()
        turnPages()
    }

    // ---------------------------------------------------------------- what is asked

    private fun ask(label: Int, fields: List<FormField>, about: String?, then: (SheetWish) -> Unit) {
        val form = EditForm(this, fields)
        FormDialog.show(this, getString(label), form, getString(if (list == null) R.string.sh_make else R.string.sh_remake), getString(R.string.s0134), about) {
            form.collect().onSuccess { then(wish.with(it, fields)) }.onFailure { note(getString(R.string.ed_bad_number, it.message.orEmpty())) }
        }
    }

    private fun askStamp() = ask(R.string.sh_stamp, wish.stampFields(say, names, last(), list?.sections.orEmpty()), getString(R.string.sh_stamp_about)) {
        wish = it
        make()
    }

    private fun askContent() = ask(R.string.sh_content, wish.contentFields(say, names), null) {
        wish = it
        make()
    }

    // ---------------------------------------------------------------- the sheets of other programs

    private val pickReady = registerForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { list -> if (list.isNotEmpty()) addReady(list.map { it to nameOf(it) }) }

    /** Sheets that are ready go into the set after those that are in it already, in the order of their names. */
    private fun addReady(files: List<Pair<Uri, String>>) {
        if (files.any { !fits(it.second) }) return note(getString(R.string.sh_ready_kind))
        val old = drawings().associateBy { it.name }
        val there = list?.sheets.orEmpty().filter { it.ready }.mapNotNull { old[it.old ?: it.file] }
        val coming = File(home, COMING).apply { deleteRecursively(); mkdirs() }
        val copied = runCatching {
            files.sortedBy { inOrder(it.second) }.map { (uri, name) ->
                File(coming, name).also { to -> contentResolver.openInputStream(uri)?.use { input -> to.outputStream().use { input.copyTo(it) } } ?: error("cannot read $uri") }
            }
        }
        copied.onSuccess { make(there + it) }.onFailure { tell(DrawingEditor.message(it)) }
    }

    // ---------------------------------------------------------------- the title block of the organisation

    /** Nothing here is three-dimensional. */
    override fun onPicked(id: Int) = Unit

    override fun fits(name: String): Boolean = name.substringAfterLast('.', "").lowercase() in setOf("dxf", "dwg")

    private fun askOwn() {
        AlertDialog.Builder(this).setTitle(R.string.sh_own).setMessage(R.string.sh_own_about)
            .setPositiveButton(R.string.sh_own_pick) { _, _ -> pick.launch(arrayOf("*/*")) }
            .setNegativeButton(R.string.s0134, null).show()
    }

    override fun chosenFile(uri: Uri, name: String) {
        if (!fits(name)) return note(getString(R.string.sh_own_kind))
        work(getString(R.string.sh_busy), {
            val coming = File(home, "coming.${name.substringAfterLast('.').lowercase()}")
            home.mkdirs()
            try {
                contentResolver.openInputStream(uri)?.use { input -> coming.outputStream().use { input.copyTo(it) } } ?: error("cannot read $uri")
                val id = CadBridge.open(coming.path).getOrThrow()
                val about = try { request("stamp_about", id) {} } finally { CadBridge.close(id) }
                stamp?.delete()
                check(coming.renameTo(File(home, "$STAMP.${coming.extension}")))
                VersionChanges.objects(about.optJSONArray("tags"))
            } finally {
                coming.delete()
            }
        }) { tags -> askTags(tags) }
    }

    /** The attributes that the program does not know by their names: the person says what goes there. */
    private fun askTags(tags: List<JSONObject>) {
        val had = wish.json().optJSONObject("fields") ?: JSONObject()
        val open = tags.filter { VersionChanges.text(it, "graph") == null && !it.optBoolean("person") }.map { it.optString("tag") to it.optString("prompt") }.distinctBy { it.first }
        if (open.isEmpty()) return make()
        val fields = open.map { (tag, prompt) -> FormField(tag, if (prompt.isEmpty()) tag else "$prompt ($tag)", FormField.Kind.TEXT, had.optString(tag)) }
        val form = EditForm(this, fields)
        FormDialog.show(this, getString(R.string.sh_own), form, getString(R.string.sh_remake), getString(R.string.s0134), getString(R.string.sh_own_tags, tags.size - open.size)) {
            form.collect().onSuccess { answer ->
                val told = JSONObject()
                answer.keys().forEach { k -> answer.optString(k).trim().takeIf { it.isNotEmpty() }?.let { told.put(k, it) } }
                wish = wish.withFields(told)
                make()
            }
        }
    }

    private fun dropOwn() {
        stamp?.delete()
        make()
    }

    // ---------------------------------------------------------------- where they go

    private fun saveZip() = saveFile("${title.substringBeforeLast('.')}_sheets.zip") { out ->
        ZipOutputStream(out.outputStream().buffered()).use { zip ->
            for (f in drawings() + listOf(pdf).filter { it.isFile }) {
                zip.putNextEntry(ZipEntry(f.name).apply { time = f.lastModified() })
                f.inputStream().use { it.copyTo(zip) }
                zip.closeEntry()
            }
        }
    }

    /** The drawing itself, to look at and to write into: the main screen opens it, and keeps what is changed in it. */
    private fun open(file: File) {
        setResult(Activity.RESULT_OK, Intent().setData(Uri.fromFile(file)))
        finish()
    }

    companion object {
        /** The folder of the drawings has the name by which the main screen knows a drawing of the app's own. */
        private const val DRAWINGS = "Drawings"
        private const val BEFORE = "Before"
        private const val ANSWERS = "sheets.json"
        private const val STAMP = "title-block"
        private const val COMING = "Coming"
        private const val LAST = "last"

        /** Where the sheets of the model [title], read from [uri], are kept. */
        fun folderOf(c: android.content.Context, title: String, uri: Uri?): File {
            val name = title.substringBeforeLast('.').map { if (it.isLetterOrDigit() || it in "._- ") it else '_' }.joinToString("").trim().take(60).ifEmpty { "model" }
            val of = (uri?.toString() ?: title).hashCode().toUInt().toString(16)
            return File(File(FileLibraryStore(c).managedRootDirectory(), "Sheets"), "$name-$of")
        }

        fun intent(from: Activity, session: Long, title: String, uri: Uri?): Intent =
            Intent(from, SheetsActivity::class.java).setData(uri).putExtra(EXTRA_SESSION, session).putExtra(EXTRA_TITLE, title).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
}
