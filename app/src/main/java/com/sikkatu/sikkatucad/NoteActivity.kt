// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.Manifest
import android.app.DatePickerDialog
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Typeface
import android.net.Uri
import android.os.Bundle
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.AutoCompleteTextView
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.addCallback
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import java.io.File
import java.util.Calendar
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/**
 * One note: what it says, the photographs, the recordings, who sees to it and by when, what was answered. A new one gets its
 * place, or its elements of a model, from the screen that opens this one.
 *
 * What is typed, photographed and spoken lies in files of this app until "Save" puts all of it into the notes of the drawing
 * at once. It outlives this screen, and the whole app: the camera is a large program, and Android may make room for it.
 */
class NoteActivity : AppCompatActivity(), UnsavedEdits {

    private val worker = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-note").apply { isDaemon = true } }
    private lateinit var book: NoteBook
    private lateinit var draft: NoteDraft
    private var note: SheetNote? = null

    private lateinit var column: LinearLayout
    private lateinit var heading: TextView
    private lateinit var words: EditText
    private lateinit var answer: EditText
    private lateinit var assigned: AutoCompleteTextView
    private lateinit var author: EditText
    private lateinit var pictures: FlowLayout
    private lateinit var voices: FlowLayout
    private lateinit var due: FlowLayout
    private var people: List<String> = emptyList()

    private val recorder by lazy { VoiceRecorder(this) }
    private val player = VoicePlayer { if (::voices.isInitialized) showVoices() }
    private var busy = false

    // ---- what other programs bring

    private val camera = registerForActivityResult(ActivityResultContracts.TakePicture()) { taken ->
        val shot = draft.shot
        draft.shot = null
        if (shot != null) if (taken) takeIn(shot) else shot.delete()
    }

    private val gallery = registerForActivityResult(ActivityResultContracts.PickMultipleVisualMedia()) { uris -> uris.forEach { takeIn(it) } }

    private val microphone = registerForActivityResult(ActivityResultContracts.RequestPermission()) { given ->
        if (given) record() else tell(getString(R.string.nt_no_microphone))
    }

    private val photo = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        val file = r.data?.getStringExtra(PhotoActivity.EXTRA_FILE)?.let { File(it) } ?: return@registerForActivityResult
        when (r.data?.getStringExtra(PhotoActivity.EXTRA_ANSWER)) {
            PhotoActivity.REMOVE -> draft.removePhoto(file)
            PhotoActivity.DRAWN -> draft.drawnOn(file)
        }
        showPictures()
    }

    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLanguageContext.wrap(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val unit = intent.getDoubleExtra(EXTRA_UNIT, 0.0).takeIf { it > 0 }
        // a number of a session means nothing in another process: it may be another drawing there
        val session = if (intent.getStringExtra(EXTRA_PROCESS) == PROCESS) intent.getLongExtra(EXTRA_SESSION, 0L) else 0L
        book = NoteBook(session, File(intent.getStringExtra(EXTRA_FILE).orEmpty()), unit)
        val dir = File(drafts(this), savedInstanceState?.getString(STATE_DRAFT) ?: intent.getStringExtra(EXTRA_DRAFT) ?: java.util.UUID.randomUUID().toString())
        val begun = savedInstanceState?.getString(STATE_WORDS)?.let { w -> NoteDraft(dir).apply { read(JSONObject(w)) } } ?: NoteDraft.of(dir)?.draft
        draft = begun ?: NoteDraft(dir)
        goesOn = begun != null
        NoteDraft.clean(dir)
        build()
        fill()
        onBackPressedDispatcher.addCallback(this) { leave() }
        load(begun == null)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        keepWords()
        outState.putString(STATE_DRAFT, draft.dir.name)
        outState.putString(STATE_WORDS, draft.json().toString())
    }

    override fun onStop() {
        // nobody is recorded who has left this screen
        if (recorder.isOn) stopRecording()
        player.stop()
        keep()
        super.onStop()
    }

    /** The person has saved the note or given it up: nothing of it is kept here. */
    private var settled = false

    private fun settle() {
        settled = true
        draft.dir.deleteRecursively()
        finish()
    }

    /** This screen has taken over what another one had begun. */
    private var goesOn = false

    /** Whether there is something here that the note does not have yet. */
    private fun isBegun(): Boolean {
        keepWords()
        return if (guid == null) !draft.isEmpty else note?.let { draft.changes(it) } ?: goesOn
    }

    override fun hasUnsavedEdits(): Boolean = recorder.isOn || isBegun()

    /** The screen may go without a word from the person: what is here is written down, and the main screen asks about it. */
    private fun keep() {
        if (settled) return
        if (!isBegun()) return draft.forget()
        val about = JSONObject()
        for (k in listOf(EXTRA_FILE, EXTRA_GUID, EXTRA_WHAT)) intent.getStringExtra(k)?.let { about.put(k, it) }
        runCatching { draft.keep(about.put(EXTRA_UNIT, intent.getDoubleExtra(EXTRA_UNIT, 0.0))) }
    }

    override fun onDestroy() {
        worker.shutdown()
        super.onDestroy()
    }

    private val guid: String? get() = intent.getStringExtra(EXTRA_GUID)

    /** The note as it is in the file, and the names of the people of the other notes. */
    private fun load(fresh: Boolean) = work({ book.read().getOrThrow()?.notes.orEmpty() }) { r ->
        r.onSuccess { all ->
            people = all.flatMap { listOf(it.assigned, it.author) + it.comments.map { c -> c.author } }.filter { it.isNotBlank() && it != "SikkatuCAD" }.distinct()
            CadUi.suggestions(assigned, people)
            val g = guid ?: return@work
            val n = all.firstOrNull { it.guid == g } ?: return@work tell(getString(R.string.nt_gone)).also { settle() }
            note = n
            if (fresh) draft.from(n)
            fill()
        }.onFailure { tell(DrawingEditor.message(it)) }
    }

    private fun <T> work(task: () -> T, then: (Result<T>) -> Unit) = worker.execute {
        val done = runCatching(task)
        runOnUiThread { if (!isDestroyed) then(done) }
    }

    private fun tell(text: String) = Toast.makeText(this, text, Toast.LENGTH_LONG).show()

    // ---- the screen

    private fun dp(v: Int) = CadUi.dp(this, v)

    private fun pill(@StringRes label: Int, look: CadUi.Look = CadUi.Look.NORMAL, act: () -> Unit) = CadUi.pill(this, getString(label), look, ButtonGlyphs.of(label), act)

    private fun flow() = FlowLayout(this).apply {
        hGap = dp(8)
        vGap = dp(8)
    }

    private fun caption(@StringRes id: Int) = TextView(this).apply {
        setText(id)
        textSize = 13f
        setPadding(0, dp(14), 0, dp(4))
        CadUi.darkText(this, secondary = true)
    }

    private fun input(@StringRes hint: Int, lines: Int, view: EditText = EditText(this)) = view.apply {
        setHint(hint)
        textSize = 15f
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or if (lines > 1) InputType.TYPE_TEXT_FLAG_MULTI_LINE else 0
        minLines = lines
        gravity = if (lines > 1) Gravity.TOP or Gravity.START else Gravity.CENTER_VERTICAL
        CadUi.styleInput(this)
    }

    private fun build() {
        val match = ViewGroup.LayoutParams.MATCH_PARENT
        val wrap = ViewGroup.LayoutParams.WRAP_CONTENT
        heading = TextView(this).apply {
            textSize = 17f
            setTypeface(typeface, Typeface.BOLD)
            CadUi.darkText(this)
        }
        val header = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(12), dp(10), dp(12), dp(6))
            addView(CadUi.pill(context, getString(R.string.viewer_back), glyph = Glyph(R.drawable.ic_back, R.string.viewer_back)) { leave() })
            addView(heading, LinearLayout.LayoutParams(0, wrap, 1f).apply { marginStart = dp(12) })
            addView(pill(R.string.nt_save, CadUi.Look.PRIMARY) { save() })
        }
        words = input(R.string.nt_text, 3)
        answer = input(R.string.nt_answer, 2)
        assigned = input(R.string.nt_nobody, 1, AutoCompleteTextView(this)) as AutoCompleteTextView
        author = input(R.string.nt_author, 1)
        pictures = flow()
        voices = flow()
        due = flow()
        column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(14), 0, dp(14), dp(24))
        }
        val narrow = LinearLayout(this).apply {
            gravity = Gravity.CENTER_HORIZONTAL
            addView(column, LinearLayout.LayoutParams(minOf(resources.displayMetrics.widthPixels, dp(720)), wrap))
        }
        setContentView(LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(getColor(R.color.panelDark))
            addView(header, LinearLayout.LayoutParams(match, wrap))
            addView(ScrollView(context).apply { addView(narrow, ViewGroup.LayoutParams(match, wrap)) }, LinearLayout.LayoutParams(match, 0, 1f))
        })
    }

    private fun fill() {
        val n = note
        heading.text = if (n == null) getString(R.string.nt_new) else getString(R.string.nt_n, n.number)
        words.setText(draft.text)
        assigned.setText(draft.assigned)
        author.setText(draft.author ?: NoteAuthor.name(this).orEmpty())
        answer.setText(draft.answer)
        val match = ViewGroup.LayoutParams.MATCH_PARENT
        val wrap = ViewGroup.LayoutParams.WRAP_CONTENT
        fun add(v: View) = column.addView(v, LinearLayout.LayoutParams(match, wrap))
        column.removeAllViews()
        if (n != null) add(caption(if (n.done) R.string.nt_is_done else R.string.nt_is_open).apply { setTextColor(getColor(if (n.done) R.color.accent else R.color.btn_text_danger)) })
        add(words)
        add(pictures.apply { setPadding(0, dp(12), 0, 0) })
        add(voices.apply { setPadding(0, dp(10), 0, 0) })
        add(caption(R.string.nt_assigned))
        add(assigned)
        add(caption(R.string.nt_due))
        add(due)
        if (n != null) {
            add(caption(R.string.nt_answers))
            n.comments.forEach { c ->
                add(TextView(this).apply {
                    text = getString(R.string.nt_said, c.author, NoteWords.date(c.date, resources.configuration.locales[0]), c.text)
                    textSize = 14f
                    CadUi.darkText(this)
                    setPadding(0, dp(3), 0, dp(6))
                })
            }
            add(answer)
        }
        add(caption(R.string.nt_from))
        add(author)
        if (n != null) {
            add(flow().apply {
                setPadding(0, dp(18), 0, 0)
                addView(pill(if (n.done) R.string.nt_reopen else R.string.nt_done, CadUi.Look.PRIMARY) { save(if (n.done) "open" else "resolved") })
                addView(pill(R.string.nt_delete, CadUi.Look.DANGER) { askDelete() })
            })
        }
        showPictures()
        showVoices()
        showDue()
    }

    private fun showPictures() {
        pictures.removeAllViews()
        pictures.addView(pill(R.string.nt_camera) { shoot() })
        pictures.addView(pill(R.string.nt_gallery) { gallery.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) })
        val side = dp(112)
        for (f in draft.photos) pictures.addView(tile(side, getString(R.string.nt_photo)) { v ->
            small(f, v)
        }.apply { setOnClickListener { photo.launch(PhotoActivity.intent(this@NoteActivity, f, change = true)) } })
        val n = note ?: return
        for (name in listOfNotNull(SNAPSHOT.takeIf { n.snapshot }) + n.photos.filter { it !in draft.removed }) pictures.addView(tile(side, getString(R.string.nt_photo)) { v ->
            work({ draft.kept(name) { book.take(n.guid, name, it).getOrThrow() } }) { r -> r.onSuccess { small(it, v) } }
        }.apply {
            setOnClickListener {
                work({ draft.kept(name) { book.take(n.guid, name, it).getOrThrow() } }) { r ->
                    r.onSuccess { f -> photo.launch(PhotoActivity.intent(this@NoteActivity, f, change = name != SNAPSHOT)) }.onFailure { tell(DrawingEditor.message(it)) }
                }
            }
        })
    }

    private fun tile(side: Int, says: String, load: (ImageView) -> Unit) = ImageView(this).apply {
        scaleType = ImageView.ScaleType.CENTER_CROP
        setBackgroundResource(R.drawable.bg_group)
        contentDescription = says
        layoutParams = ViewGroup.LayoutParams(side, side)
        load(this)
    }

    /** The picture of [f] in a small size on [v], read apart from the screen. */
    private fun small(f: File, v: ImageView) = work({ UnderlayPictures.photo(f, 320) }) { r -> r.onSuccess { b: Bitmap -> v.setImageBitmap(b) } }

    private fun showVoices() {
        voices.removeAllViews()
        if (recorder.isOn) {
            voices.addView(CadUi.pill(this, getString(R.string.nt_recording, VoiceRecorder.time(recorder.seconds)), CadUi.Look.DANGER, ButtonGlyphs.of(R.string.nt_record)) { stopRecording() })
            voices.postDelayed({ if (recorder.isOn && !isDestroyed) showVoices() }, 500)
            return
        }
        voices.addView(pill(R.string.nt_record) { askRecord() })
        for ((f, long) in draft.voice) voiceRow(long, { f }, { f }) { draft.removeVoice(f) }
        val n = note ?: return
        for (v in n.voice.filter { it.file !in draft.removed }) voiceRow(v.long, { draft.keptFile(v.file) }, { draft.kept(v.file) { book.take(n.guid, v.file, it).getOrThrow() } }) { draft.removed += v.file }
    }

    /** A recording: to listen to, and to take away. [file] is where it is or will be, [fetch] brings it there. */
    private fun voiceRow(long: String, file: () -> File, fetch: () -> File, remove: () -> Unit) {
        val plays = player.file == file()
        voices.addView(CadUi.pill(this, long.ifEmpty { getString(R.string.nt_voice) }, if (plays) CadUi.Look.PRIMARY else CadUi.Look.NORMAL, Glyph(if (plays) R.drawable.ic_close else R.drawable.ic_play, R.string.tip_nt_play)) {
            work(fetch) { r -> r.mapCatching { player.toggle(it) }.onFailure { tell(DrawingEditor.message(it)) } }
        })
        voices.addView(CadUi.iconButton(this, getString(R.string.nt_voice_remove), CadUi.Look.DANGER, ButtonGlyphs.of(R.string.nt_voice_remove)) {
            AlertDialog.Builder(this).setMessage(R.string.nt_voice_remove_ask).setPositiveButton(R.string.nt_voice_remove) { _, _ ->
                player.stop()
                remove()
                showVoices()
            }.setNegativeButton(R.string.s0134, null).show()
        }, ViewGroup.LayoutParams(dp(38), dp(38)))
    }

    private fun showDue() {
        due.removeAllViews()
        val day = draft.due
        due.addView(CadUi.pill(this, if (day.isEmpty()) getString(R.string.nt_no_due) else NoteWords.date(day, resources.configuration.locales[0]), glyph = ButtonGlyphs.of(R.string.nt_due)) { askDue() })
        if (day.isNotEmpty()) due.addView(pill(R.string.nt_no_due) {
            draft.due = ""
            showDue()
        })
    }

    private fun askDue() {
        val c = Calendar.getInstance()
        draft.due.split('-').mapNotNull { it.toIntOrNull() }.takeIf { it.size == 3 }?.let { (y, m, d) -> c.set(y, m - 1, d) }
        DatePickerDialog(this, { _, y, m, d ->
            draft.due = "%04d-%02d-%02d".format(java.util.Locale.ROOT, y, m + 1, d)
            showDue()
        }, c.get(Calendar.YEAR), c.get(Calendar.MONTH), c.get(Calendar.DAY_OF_MONTH)).show()
    }

    // ---- photographs

    private fun shoot() {
        val f = draft.fresh("shot", "jpg")
        draft.shot = f
        keepWords()
        val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", f)
        runCatching { camera.launch(uri) }.onFailure {
            draft.shot = null
            tell(getString(R.string.nt_no_camera))
        }
    }

    /** A photograph as the camera left it: upright, no larger than needed, and without the place where it was taken. */
    private fun takeIn(shot: File) = work({
        val f = draft.fresh("photo", "jpg")
        UnderlayPictures.write(UnderlayPictures.photo(shot, PHOTO_SIDE), f)
        shot.delete()
        f
    }, ::came)

    private fun takeIn(uri: Uri) = work({
        val copy = draft.fresh("from", "img")
        (contentResolver.openInputStream(uri) ?: throw java.io.IOException(uri.toString())).use { from -> copy.outputStream().use { from.copyTo(it) } }
        val f = draft.fresh("photo", "jpg")
        UnderlayPictures.write(UnderlayPictures.photo(copy, PHOTO_SIDE), f)
        copy.delete()
        f
    }, ::came)

    private fun came(r: Result<File>) {
        r.onSuccess {
            draft.photos += it
            showPictures()
            if (!lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.STARTED)) keep()
        }.onFailure { tell(getString(R.string.nt_no_picture)) }
    }

    // ---- the voice

    private fun askRecord() {
        if (ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) record() else microphone.launch(Manifest.permission.RECORD_AUDIO)
    }

    private var recording: File? = null

    private fun record() {
        player.stop()
        val f = draft.fresh("voice", "m4a")
        runCatching { recorder.start(f) }.onSuccess {
            recording = f
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }.onFailure {
            f.delete()
            tell(getString(R.string.nt_no_microphone))
        }
        showVoices()
    }

    private fun stopRecording() {
        val long = recorder.stop()
        window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val f = recording
        recording = null
        if (f != null) if (long != null && f.length() > 0) draft.voice += f to VoiceRecorder.time(long) else f.delete()
        if (!isDestroyed) showVoices()
    }

    // ---- to the file

    private fun keepWords() {
        draft.text = words.text.toString()
        draft.assigned = assigned.text.toString().trim()
        draft.answer = answer.text.toString()
        draft.author = author.text.toString().trim()
    }

    /** Writes everything at once; [status]: and the note is done now, or open again. */
    private fun save(status: String? = null) {
        if (busy) return
        if (recorder.isOn) stopRecording()
        keepWords()
        if (guid == null && draft.isEmpty) return tell(getString(R.string.nt_say_something))
        NoteAuthor.set(this, draft.author.orEmpty())
        val n = note
        if (guid != null && n == null) return
        val requests = draft.requests(n, status)
        if (n == null) intent.getStringExtra(EXTRA_WHAT)?.let { w -> JSONObject(w).let { j -> j.keys().forEach { requests[0].put(it, j.get(it)) } } }
        busy = true
        work({
            var id = n?.guid
            // one recording to a request: each of them has a length of its own
            for (r in requests) id = (if (id == null) book.add(r) else book.edit(id, r)).getOrThrow().guid
        }) { r ->
            busy = false
            r.onSuccess {
                setResult(RESULT_OK)
                settle()
            }.onFailure { tell(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
        }
    }

    private fun askDelete() {
        val g = guid ?: return
        AlertDialog.Builder(this)
            .setMessage(R.string.nt_delete_ask)
            .setPositiveButton(R.string.nt_delete) { _, _ ->
                work({ book.delete(g).getOrThrow() }) { r ->
                    r.onSuccess { settle() }.onFailure { tell(DrawingEditor.message(it)) }
                }
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun leave() {
        if (recorder.isOn) stopRecording()
        if (!isBegun()) return settle()
        AlertDialog.Builder(this)
            .setMessage(R.string.nt_leave_ask)
            .setPositiveButton(R.string.nt_save) { _, _ -> save() }
            .setNegativeButton(R.string.nt_leave) { _, _ -> settle() }
            .setNeutralButton(R.string.s0134, null)
            .show()
    }

    companion object {
        private const val EXTRA_SESSION = "session"
        private const val EXTRA_FILE = "file"
        private const val EXTRA_UNIT = "unit"
        private const val EXTRA_GUID = "guid"
        private const val EXTRA_WHAT = "what"
        private const val EXTRA_DRAFT = "draft"
        private const val EXTRA_PROCESS = "process"
        private const val STATE_DRAFT = "draft"
        private const val STATE_WORDS = "words"
        private const val SNAPSHOT = "snapshot.png"

        /** The longer side of a photograph in a note, pixels: a crack in a wall is seen, and fifty of them can still be sent. */
        const val PHOTO_SIDE = 2048

        /** Tells this process from the next one, whose sessions are other ones. */
        private val PROCESS = java.util.UUID.randomUUID().toString()

        /** Where the notes that are not saved yet have their files. */
        fun drafts(c: Context): File = File(c.filesDir, "note_drafts")

        private fun intent(c: Context, book: NoteBook): Intent = Intent(c, NoteActivity::class.java)
            .putExtra(EXTRA_PROCESS, PROCESS).putExtra(EXTRA_SESSION, book.session).putExtra(EXTRA_FILE, book.file.path).putExtra(EXTRA_UNIT, book.unit ?: 0.0)

        /** The file that the note was begun for. */
        fun fileOf(left: NoteDraft.Companion.Left): File = File(left.about.optString(EXTRA_FILE))

        /** Goes on with a note that was not finished; the notes of its file are written without the file being open. */
        fun goOn(c: Context, left: NoteDraft.Companion.Left): Intent {
            val book = NoteBook(0L, fileOf(left), left.about.optDouble(EXTRA_UNIT, 0.0).takeIf { it > 0 })
            return intent(c, book).putExtra(EXTRA_DRAFT, left.draft.dir.name).apply {
                for (k in listOf(EXTRA_GUID, EXTRA_WHAT)) left.about.optString(k).takeIf { it.isNotEmpty() }?.let { putExtra(k, it) }
            }
        }

        fun open(c: Context, book: NoteBook, guid: String): Intent = intent(c, book).putExtra(EXTRA_GUID, guid)

        /** A new note at a place of a drawing ([sheet]: of that paper sheet) with what the finger drew there. */
        fun at(c: Context, book: NoteBook, at: Point2, sheet: String?, shapes: JSONArray): Intent =
            of(c, book, JSONObject().put("at", JSONArray().put(at.x).put(at.y)).put("shapes", shapes).apply { sheet?.let { put("sheet", it) } })

        /** A new note; [what] goes into the request as it is. */
        fun of(c: Context, book: NoteBook, what: JSONObject): Intent = intent(c, book).putExtra(EXTRA_WHAT, what.toString())
    }
}
