// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.Typeface
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.TextUtils
import android.text.format.DateUtils
import android.text.format.Formatter
import android.view.Gravity
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import java.util.concurrent.Executors

/**
 * "Inbox" (ТЗ 2, С4.2): the folders that other programs left in the API directory, newest first, with the marks
 * "new", "updated" and "asked to show"; a folder opens into its files, a file opens in the main screen. The list is
 * looked at again every two seconds and redrawn only when something changed. Built in code like [ApiActivity]; the
 * theme has no action bar, so the screen draws its own header: a "Back" button and the title (the folder's name inside a folder).
 */
class InboxActivity : AppCompatActivity() {
    private lateinit var content: LinearLayout
    private lateinit var heading: TextView
    private val main = Handler(Looper.getMainLooper())
    private val io = Executors.newSingleThreadExecutor { r -> Thread(r, "sikkatu-inbox").apply { isDaemon = true } }

    private var folders: List<InboxFolder> = emptyList()
    private var shown: List<InboxFolder>? = null
    private var openFolder: String? = null
    private var shownFolder: String? = null
    private var resumed = false

    private val rescan = object : Runnable {
        override fun run() {
            if (!resumed) return
            scan()
            main.postDelayed(this, RESCAN_MS)
        }
    }

    /** The language chosen in Settings applies to this screen too (see [AppLanguageContext]). */
    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLanguageContext.wrap(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        title = getString(R.string.inbox_title)
        content = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(CadUi.dp(this@InboxActivity, 12), CadUi.dp(this@InboxActivity, 12), CadUi.dp(this@InboxActivity, 12), CadUi.dp(this@InboxActivity, 24))
        }
        val scroll = ScrollView(this).apply {
            addView(content, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        heading = TextView(this).apply {
            text = getString(R.string.inbox_title)
            textSize = 18f
            setTypeface(typeface, Typeface.BOLD)
            setTextColor(getColor(R.color.panelTextPrimary))
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        }
        val back = CadUi.pill(this, getString(R.string.viewer_back), glyph = Glyph(R.drawable.ic_back, R.string.viewer_back)) {
            onBackPressedDispatcher.onBackPressed()
        }
        val header = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(CadUi.dp(this@InboxActivity, 12), CadUi.dp(this@InboxActivity, 10), CadUi.dp(this@InboxActivity, 12), CadUi.dp(this@InboxActivity, 6))
            addView(back, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(heading, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginStart = CadUi.dp(this@InboxActivity, 12)
            })
        }
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(getColor(R.color.panelDark))
            addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        }
        setContentView(root)
        openFolder = savedInstanceState?.getString(STATE_FOLDER)
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (openFolder != null) {
                    openFolder = null
                    render()
                } else {
                    finish()
                }
            }
        })
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        openFolder?.let { outState.putString(STATE_FOLDER, it) }
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        main.removeCallbacks(rescan)
        main.post(rescan)
    }

    override fun onPause() {
        resumed = false
        main.removeCallbacks(rescan)
        super.onPause()
    }

    override fun onDestroy() {
        io.shutdown()
        super.onDestroy()
    }

    /** Look at the directory on a worker thread; redraw on the screen thread when the list differs from the one shown. */
    private fun scan() {
        val dir = ApiRuntime.apiDir(this)
        val seen = ApiRuntime.seen(this)
        io.execute {
            val asked = ExchangeBridge.pendingFiles()
            val now = ExchangeInbox.scan(dir, seen, asked)
            main.post {
                if (isDestroyed) return@post
                folders = now
                if (now != shown || openFolder != shownFolder) render()
            }
        }
    }

    private fun render() {
        shown = folders
        shownFolder = openFolder
        content.removeAllViews()
        val folder = openFolder?.let { name -> folders.firstOrNull { it.name == name } }
        if (openFolder != null && folder == null) openFolder = null // the folder went away meanwhile
        shownFolder = openFolder
        if (folder != null) {
            title = folder.title
            heading.text = folder.title
            for (f in folder.files) content.addView(fileRow(f))
            return
        }
        title = getString(R.string.inbox_title)
        heading.text = title
        if (folders.isEmpty()) {
            content.addView(TextView(this).apply {
                text = getString(R.string.inbox_none)
                textSize = 14f
                setTextColor(getColor(R.color.panelTextSecondary))
                setPadding(CadUi.dp(this@InboxActivity, 4), CadUi.dp(this@InboxActivity, 8), 0, 0)
            })
            return
        }
        for (d in folders) content.addView(folderRow(d))
    }

    private fun marks(files: List<InboxFile>): String {
        val parts = ArrayList<String>(3)
        if (files.any { it.asked }) parts += getString(R.string.inbox_mark_asked)
        if (files.any { it.mark == InboxMark.UPDATED }) parts += getString(R.string.inbox_mark_updated)
        if (files.any { it.mark == InboxMark.NEW }) parts += getString(R.string.inbox_mark_new)
        return parts.joinToString(", ")
    }

    private fun whenText(ms: Long): String =
        DateUtils.formatDateTime(this, ms, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_TIME or DateUtils.FORMAT_ABBREV_ALL)

    private fun folderRow(d: InboxFolder): TextView {
        val size = Formatter.formatShortFileSize(this, d.files.sumOf { it.bytes })
        val mark = marks(d.files)
        val line = getString(R.string.inbox_folder_line, d.files.size, size)
        val label = buildString {
            append(d.title)
            append('\n')
            append(line)
            append(", ").append(whenText(d.newestMs))
            if (mark.isNotEmpty()) append("  ·  ").append(mark)
        }
        return CadUi.listRow(this, label) {
            openFolder = d.name
            render()
        }
    }

    private fun fileRow(f: InboxFile): TextView {
        val mark = marks(listOf(f))
        val label = buildString {
            append(f.shortName)
            append('\n')
            append(getString(R.string.inbox_file_line, Formatter.formatShortFileSize(this@InboxActivity, f.bytes), whenText(f.mtimeMs)))
            if (mark.isNotEmpty()) append("  ·  ").append(mark)
        }
        return CadUi.listRow(this, label) { open(f) }
    }

    /** Hand the file to the main screen (with the element a program asked to show, if one did) and leave. */
    private fun open(f: InboxFile) {
        val dir = ApiRuntime.apiDir(this)
        if (ExchangeInbox.fileOf(dir, f.name) == null) {
            Toast.makeText(this, R.string.inbox_missing, Toast.LENGTH_SHORT).show()
            scan()
            return
        }
        io.execute {
            val asked = ExchangeBridge.takeFor(f.name).lastOrNull { it.file == f.name }
            main.post {
                if (isDestroyed) return@post
                startActivity(ForegroundTracker.intentFor(this, asked ?: ShowRequest(f.name, null, emptyList(), emptyList())))
            }
        }
    }

    private companion object {
        const val RESCAN_MS = 2000L
        const val STATE_FOLDER = "folder"
    }
}
