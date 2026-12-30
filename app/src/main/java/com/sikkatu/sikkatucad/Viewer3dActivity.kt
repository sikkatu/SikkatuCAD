// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.provider.OpenableColumns
import android.graphics.BitmapFactory
import android.os.Build
import android.os.Bundle
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.roundToLong
import kotlin.math.sqrt
import org.json.JSONArray
import org.json.JSONObject
import androidx.annotation.StringRes
import androidx.activity.result.contract.ActivityResultContracts
import android.os.Looper
import android.os.Handler
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.ListView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextView
import androidx.activity.addCallback
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import androidx.core.widget.addTextChangedListener
import com.sikkatu.sikkatucad.databinding.ActivityViewer3dBinding
import java.io.File
import java.io.OutputStream
import java.text.NumberFormat
import java.util.Locale
import java.util.UUID
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.Executors

/**
 * The 3D viewer (phase 4B): an IFC model, or the 3D content of a DXF / DWG drawing, as OpenGL ES 3.0 geometry
 * from the Rust operation `mesh_buffers`. Orbit, pan, zoom, section, tap for the properties of an element,
 * "agent view" (the picture the Rust CPU renderer gives an AI agent) and a frame-rate test.
 *
 * The file arrives as `intent.data` (a content or file Uri) with the display name in [EXTRA_TITLE]. The viewer
 * copies it to the cache and opens a session of its own, so that it never depends on the session of
 * [MainActivity] (which closes it when it goes away).
 */
class Viewer3dActivity : AppCompatActivity(), GlSceneView.Listener, UnsavedEdits {

    override fun hasUnsavedEdits(): Boolean = dirty

    private lateinit var binding: ActivityViewer3dBinding
    private val worker = Executors.newSingleThreadExecutor()

    @Volatile private var session = 0L

    /** С28: when the viewer was made, and how long after it the first frame of the model was on the screen (-1: not yet). */
    private val createdNs = System.nanoTime()
    @Volatile private var firstFrameMs = -1L
    private var tempFile: File? = null
    /** The file when it lies in the API directory (opened in place, no copy): "Save" goes next to it. */
    private var apiFile: File? = null
    private var loaded: Viewer3dLoader.Loaded? = null

    /** What a `show` asked to highlight or isolate; part of the mesh, so every reload passes it (until "whole model"). */
    @Volatile private var viewFilter = ViewFilter.NONE

    /** The file this viewer shows, as text: the name [ViewerMemory] knows it by. */
    private var uriText: String? = null

    /** The user leaves (Back, the arrow, another file): the session is closed, not parked for a viewer that comes back. */
    private var leaving = false

    /** Tells this viewer from the one it replaces or that replaces it (see [ViewerMemory]). */
    private val memoryOwner = ViewerMemory.newOwner()

    /** The camera at the last pause: what a viewer that comes back (see [ViewerMemory]) puts back. */
    private var camSnap: CameraPose? = null

    /** The view that the system closed and that this viewer replaces: put back once the model is on screen. */
    private var restore: ViewerMemory.ViewState? = null

    /** The revision of an adopted session: without it the first poll would take the old edits for an agent's change. */
    private var adoptedRev: Long? = null

    /** The exchange file with these edits as this viewer read or saved it last (see [ExchangeInbox.saveName]). */
    @Volatile private var known: ExchangeInbox.Known? = null

    private var selectedId = 0
    /** The selected element is pinned in the SIKKATU project (`SKT_Element.locked`): the editor warns before a change. */
    private var selectedLocked = false
    /** The IFC class of the selected element (from `get`): the panel offers a tee only on a segment of a run. */
    private var selectedClass: String? = null
    /** GlobalIds of the type and of the storey that the picked element has; null: it has none, or they are not read yet. */
    private var selectedType: String? = null
    private var selectedStorey: String? = null
    /** Where the selected element stands (from `get`): the origin of its placement in the world, metres; and its turn. */
    private var selectedOrigin: DoubleArray? = null
    private var selectedAngle: Double? = null
    private var propertySeq = 0

    private var sectionEnabled = false
    private var sectionZRel = 0f
    /** What is hidden, coloured and cut, with the panel "View" and the legend. */
    private lateinit var viewerLook: ViewerLook
    private lateinit var walk: WalkMode
    private var sectionLoWorld = 0.0
    private var sectionHiWorld = 0.0

    private val labels: PropertyText.Labels by lazy {
        PropertyText.Labels(
            identity = getString(R.string.prop_identity),
            attributes = getString(R.string.prop_attributes),
            cls = getString(R.string.prop_class),
            guid = getString(R.string.prop_guid),
            name = getString(R.string.prop_name),
            storey = getString(R.string.prop_storey),
            container = getString(R.string.prop_container),
            type = getString(R.string.prop_type),
            handle = getString(R.string.prop_handle),
            noValue = getString(R.string.prop_no_value),
            rowsSuffix = getString(R.string.prop_rows),
            strength = getString(R.string.prop_strength),
            checked = getString(R.string.prop_strength_checked),
            yes = getString(R.string.look_yes),
            no = getString(R.string.look_no),
        )
    }

    /** The language chosen in Settings applies to this screen too (see [AppLanguageContext]). */
    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLanguageContext.wrap(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        binding = ActivityViewer3dBinding.inflate(layoutInflater)
        setContentView(binding.root)

        ForegroundTracker.install(application) // a `show` of a program reaches this screen too
        val uri = intent.data
        uriText = uri?.toString()
        ViewerMemory.releaser = { p -> closeParked(p) }
        val title = intent.getStringExtra(EXTRA_TITLE) ?: uri?.lastPathSegment?.substringAfterLast('/') ?: ""
        // Restored by the system after the process was killed: the memory of the process is empty, so this viewer
        // makes itself known again (it can then be parked, and a start by the launcher brings it back).
        if (savedInstanceState != null && uriText != null && ViewerMemory.toReopen(true) == null) {
            ViewerMemory.opened(uriText!!, title)
        }
        apiFile = uri?.let { SceneLoader.apiFileOf(this, it) }
        binding.titleText.text = title
        binding.statsText.text = ""
        binding.glView.listener = this
        binding.glView.onOverlay = { binding.glOverlay.show(it) }
        binding.glView.free = { floatArrayOf(0f, binding.topBar.bottom.toFloat(), freeWidth().toFloat(), binding.bottomArea.top.toFloat()) }

        viewerLook = ViewerLook(this, binding, lookHost)
        walk = WalkMode(this, binding, walkHost)

        binding.btnBack.setOnClickListener { leave() }
        binding.btnFit.setOnClickListener { binding.glView.fitView() }
        binding.btnFitAll.setOnClickListener { binding.glView.fitAll() }
        binding.btnShowAll.setOnClickListener { showWholeModel() }
        viewFilter = ViewFilter(
            intent.getStringArrayListExtra(ShowRequest.EXTRA_HIGHLIGHT).orEmpty(),
            intent.getStringArrayListExtra(ShowRequest.EXTRA_ISOLATE).orEmpty(),
        )
        binding.btnAgentView.setOnClickListener { showAgentView() }
        binding.btnFps.setOnClickListener { runFpsTest() }
        binding.glView.onFirstFrame = { if (firstFrameMs < 0) firstFrameMs = (System.nanoTime() - createdNs) / 1_000_000L }
        CadUi.tooltipsIn(binding.root)
        CadUi.tip(binding.btnFit, getString(R.string.tip_bar_fit))
        CadUi.tip(binding.btnOther, getString(R.string.tip_pick_other))
        CadUi.tip(binding.btnFitAll, getString(R.string.tip_bar_fit_all))
        CadUi.tip(binding.btnShowAll, getString(R.string.tip_bar_show_all))
        CadUi.tip(binding.btnLook, getString(R.string.tip_bar_look))
        binding.btnLook.setOnClickListener { togglePanel(PanelKind.LOOK) }
        binding.btnWalk.setOnClickListener { walk.start() }
        CadUi.tip(binding.btnWalk, getString(R.string.tip_walk))
        CadUi.tip(binding.btnLoads, getString(R.string.tip_loads))
        binding.btnLoads.setOnClickListener { showBeside("loads") }
        CadUi.tip(binding.btnResults, getString(R.string.tip_results))
        binding.btnResults.setOnClickListener { showBeside("results") }
        CadUi.tip(binding.btnAgentView, getString(R.string.tip_bar_agent))
        CadUi.tip(binding.btnFps, getString(R.string.tip_bar_fps))
        CadUi.tip(binding.actionIfcEdit, getString(R.string.tip_bar_edit))
        binding.actionIfcEdit.setOnClickListener { togglePanel(PanelKind.EDIT) }
        CadUi.tip(binding.btnTexts, getString(R.string.tip_bar_texts))
        binding.btnTexts.setOnClickListener { togglePanel(PanelKind.TEXTS) }
        CadUi.tip(binding.btnSettings, getString(R.string.tip_nav_settings))
        binding.btnSettings.setOnClickListener { togglePanel(PanelKind.SETTINGS) }
        CadUi.tip(binding.btnFiles, getString(R.string.tip_bar_files))
        binding.btnFiles.setOnClickListener { togglePanel(PanelKind.FILES) }
        binding.bannerText.setOnClickListener { hideBanner.run() }
        CadUi.tip(binding.btnScaleCorner, getString(R.string.tip_scale_corner))
        binding.btnScaleCorner.setOnClickListener {
            ScaleCornerPrefs.set(this, !ScaleCornerPrefs.isOn(this))
            applyScaleCornerState()
        }
        // the model is in metres: the corner shows how long a cell of its scale is at the orbit target
        binding.glView.onScale = { pxPerMetre -> binding.scaleCorner.update(ScaleBar.cell(pxPerMetre, 1000.0)) }
        applyScaleCornerState()
        binding.panelClose.setOnClickListener { hideEditPanel() }
        binding.bottomArea.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
            if (binding.sidePanel.visibility == View.VISIBLE) layoutEditPanel()
            layoutScaleCorner()
            layoutLegend()
            walk.layout()
        }
        binding.btnCloseProps.setOnClickListener { clearSelection() }
        binding.btnOther.setOnClickListener { nextUnder() }
        binding.sectionSeek.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar, progress: Int, fromUser: Boolean) {
                applySection(progress)
            }

            override fun onStartTrackingTouch(seekBar: SeekBar) {}

            override fun onStopTrackingTouch(seekBar: SeekBar) {}
        })
        binding.sectionLabel.setOnClickListener { askSectionHeight() }
        onBackPressedDispatcher.addCallback(this) {
            when {
                viewerLook.askingForSurface -> viewerLook.stopAsking()
                steps.mode != MeasureMode.NONE -> stopMeasure()
                live != null -> endLive()
                laying != null -> endLaying()
                binding.glView.pointsActive || asksForNote || asksForPart || asksForEnd != null -> stopTaps()
                choosesWay -> questions.endWay()
                binding.sidePanel.visibility == View.VISIBLE -> hideEditPanel()
                binding.propertyPanel.visibility == View.VISIBLE -> clearSelection()
                walk.on -> walk.stop()
                else -> leave()
            }
        }

        setControlsEnabled(false)
        binding.sectionBar.visibility = View.GONE
        if (uri == null) {
            fail(getString(R.string.viewer_no_source))
            return
        }
        // The system closed the viewer of this very file (the launcher started the main screen again, or the screen was
        // recreated): its session, with the edits that were not saved yet, the view and the selection come back.
        pendingExport = PendingExport.decode(savedInstanceState?.getString(STATE_EXPORT))
        if (pendingExport == null) worker.execute { PendingExport.clean(this, EXPORT_NAME) }
        val parked = uriText?.let { ViewerMemory.claim(it, memoryOwner) }
        restore = parked?.state ?: savedInstanceState?.let { readViewState(it) }
        // the highlight or isolation that the viewer had comes back, unless a new `show` brings its own
        restore?.filter?.let { f -> if (viewFilter.isEmpty && !f.isEmpty) viewFilter = f }
        // what was hidden and coloured comes back too, or the colours that a program asked for with `show`
        val asked = intent.getStringExtra(ShowRequest.EXTRA_LOOK)
        // the loads and the results have screens of their own, which open over this one
        askedBeside = HouseFileActivity.askedIn(asked).takeIf { restore == null }
        viewerLook.begin(restore?.let { Look.decode(it.look) } ?: Look(paint = asked.takeIf { HouseFileActivity.askedIn(it) == null }))
        if (parked != null) {
            dirty = parked.dirty
            adoptedRev = parked.rev
            known = parked.known
            ignoredSha = parked.ignoredSha
            texts = parked.texts
            worker.execute {
                val result = runCatching { Viewer3dLoader.load(adoptSession(parked), viewFilter, viewerLook.request).getOrThrow() }
                runOnUiThread { if (!isDestroyed) onLoaded(result) }
            }
            return
        }
        // The process was killed: the session is gone. Its edits are in the copy that [Backups] keeps, and nobody is asked
        // whether they are wanted: the person has not left the model.
        val away = savedInstanceState?.getBoolean(STATE_DIRTY) == true
        openModel(uri, title, if (away || intent.getBooleanExtra(EXTRA_TAKE_COPY, false)) true else null, away)
    }

    /**
     * Reads the model. [copy]: the edits that the app could not save the last time ([Backups]) are taken back or not; null:
     * the person is asked, if there are any. [away]: the model had edits when Android took the app out of memory.
     */
    private fun openModel(uri: Uri, title: String, copy: Boolean?, away: Boolean): Unit = worker.execute {
        Keeper.finish() // it may be the file that is being written
        if (copy == false) Backups.drop(this, uri.toString())
        val kept = if (copy == false) null else Backups.of(this, uri.toString())
        if (kept != null && copy == null) {
            runOnUiThread { if (!isDestroyed) CopyQuestion.ask(this, kept) { take -> openModel(uri, title, take, away) } }
            return@execute
        }
        val restored = kept?.let { k ->
            runCatching {
                val sid = k.open().getOrThrow()
                session = sid
                Viewer3dLoader.load(sid, viewFilter, viewerLook.request).onFailure { CadBridge.close(sid) }.getOrThrow()
            }.getOrNull()
        }
        if (kept != null && restored == null) Backups.drop(this, uri.toString()) // it is no good
        if (restored != null) apiFile?.let { known = knownFile(it) }
        val result = if (restored != null) Result.success(restored) else runCatching { Viewer3dLoader.load(openSession(uri, title), viewFilter, viewerLook.request).getOrThrow() }
        runOnUiThread {
            if (isDestroyed) return@runOnUiThread
            onLoaded(result)
            if (restored != null) {
                written.cameBack(kept.was, PendingExport.Revision(session, restored.rev))
                edited(!written.holds(PendingExport.Revision(session, restored.rev)))
                if (dirty) showBanner(getString(R.string.copy_taken))
            } else if ((away || kept != null) && !written.any) {
                editsLost = true
                tellEditsLost()
            }
        }
    }

    override fun onResume() {
        super.onResume()
        binding.glView.onResume()
        readNotes(back = noteOpened)
        noteOpened = false
    }

    override fun onStart() {
        super.onStart()
        seen = true
        if (ifcEditor != null) look()
    }

    override fun onStop() {
        super.onStop()
        seen = false
        pollHandler.removeCallbacks(pollAgent)
        // a model of the app's own (made with "New 3D model") keeps its edits when the viewer goes to the background
        if (!isChangingConfigurations) saveOwn(quiet = true)
        Keeper.hurry() // Android may take the app away from now on
    }

    override fun onPause() {
        // the camera belongs to the GL thread, which answers before it pauses
        loaded?.let { l -> binding.glView.cameraPose(l.mesh.centre) { camSnap = it; publishMemory() } }
        publishMemory()
        binding.glView.onPause()
        super.onPause()
    }

    /**
     * Tells [ViewerMemory] what a viewer that takes this one's place needs: the session with its edits, and the view.
     * Called when the viewer goes out of sight and when it is destroyed, so it is there whichever the system does first.
     */
    private fun publishMemory() {
        val uri = uriText ?: return
        val sid = session
        if (sid <= 0L || leaving) return
        val rev = adoptedRev ?: lastRev // a viewer that is still loading an adopted session has not looked at it yet
        ViewerMemory.publish(
            memoryOwner,
            ViewerMemory.Parked(uri, sid, tempFile?.absolutePath, rev, dirty, viewState(), known, ignoredSha, texts),
        )
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        writeViewState(outState, viewState())
        outState.putBoolean(STATE_DIRTY, dirty)
        pendingExport?.let { outState.putString(STATE_EXPORT, it.encode()) }
    }

    /** What the viewer shows apart from the model: the camera, the selected element, the section and the highlight. */
    private fun viewState() = ViewerMemory.ViewState(
        camSnap,
        selectedGuid(),
        if (binding.sectionBar.visibility == View.VISIBLE) binding.sectionSeek.progress else -1,
        viewFilter,
        viewerLook.look.encode(),
    )

    private fun writeViewState(b: Bundle, st: ViewerMemory.ViewState) {
        st.pose?.let {
            b.putDoubleArray(STATE_POSE, doubleArrayOf(it.targetX, it.targetY, it.targetZ, it.azimuthDeg, it.elevationDeg, it.distance))
        }
        st.selectedGuid?.let { b.putString(STATE_SELECTED, it) }
        b.putInt(STATE_SECTION, st.sectionProgress)
        b.putStringArrayList(STATE_HIGHLIGHT, ArrayList(st.filter.highlight))
        b.putStringArrayList(STATE_ISOLATE, ArrayList(st.filter.isolate))
        b.putString(STATE_LOOK, st.look)
    }

    private fun readViewState(b: Bundle): ViewerMemory.ViewState {
        val a = b.getDoubleArray(STATE_POSE)
        val pose = if (a != null && a.size == 6) CameraPose(a[0], a[1], a[2], a[3], a[4], a[5]) else null
        val filter = ViewFilter(
            b.getStringArrayList(STATE_HIGHLIGHT).orEmpty(),
            b.getStringArrayList(STATE_ISOLATE).orEmpty(),
        )
        return ViewerMemory.ViewState(pose, b.getString(STATE_SELECTED), b.getInt(STATE_SECTION, -1), filter, b.getString(STATE_LOOK))
    }

    override fun onDestroy() {
        super.onDestroy()
        pollHandler.removeCallbacks(pollAgent)
        val sid = session
        val tmp = tempFile
        // Closed by the system, not by the user (the launcher started the main screen again, the screen is made anew):
        // the session stays open with its edits for the viewer that comes back (see ViewerMemory). Whether the new
        // viewer was made before this one is destroyed or after, the one that holds the session decides.
        publishMemory()
        val uri = uriText
        val parked = sid > 0L && uri != null && ViewerMemory.leave(uri, memoryOwner, sid, keep = !leaving)
        if (!parked) {
            // Closed behind anything still running with the session, on the worker and in the writer of files.
            worker.execute { closeBehind(sid, tmp) }
        }
        worker.shutdown()
        measureExec.shutdown()
    }

    // ------------------------------------------------------------------ loading

    /** Worker thread: the session that a viewer closed by the system left open (edits and all). */
    private fun adoptSession(p: ViewerMemory.Parked): Long {
        session = p.session
        tempFile = p.tempPath?.let { File(it) }
        return p.session
    }

    /**
     * Worker thread: copies the file into the cache and opens a session on it. Every viewer has a folder of its own for it:
     * two of them, one that is going and one that is coming, wrote over each other's file.
     */
    private fun openSession(uri: android.net.Uri, title: String): Long {
        apiFile?.let { f -> // an exchange file: opened where it lies, so the passport names the real file
            known = knownFile(f)
            val sid = CadBridge.open(f.absolutePath).getOrThrow()
            session = sid
            return sid
        }
        val ext = title.substringAfterLast('.', "").lowercase(Locale.ROOT).ifEmpty { "ifc" }
        val copies = File(cacheDir, "viewer")
        // what an app that was taken out of memory left behind: nothing of this process is there yet
        if (!swept.getAndSet(true)) copies.deleteRecursively()
        val tmp = File(File(copies, UUID.randomUUID().toString()).apply { mkdirs() }, "viewer3d_src.$ext")
        tempFile = tmp
        contentResolver.openInputStream(uri)?.use { input ->
            tmp.outputStream().use { output -> input.copyTo(output) }
        } ?: error(getString(R.string.ui_cannot_read))
        val sid = CadBridge.open(tmp.absolutePath).getOrThrow()
        session = sid
        // the loads, the results and the sheets of a house lie beside the file, and not beside this copy
        NoteBook.tell(sid, NoteBook.fileOf(this, uri, title))
        return sid
    }

    /** An exchange file as it is now; asked before it is read, so that a change after that shows. */
    private fun knownFile(f: File): ExchangeInbox.Known? =
        ApiRuntime.apiDir(this).let { dir -> ExchangeInbox.nameOf(dir, f)?.let { ExchangeInbox.Known.of(dir, it) } }

    private fun onLoaded(result: Result<Viewer3dLoader.Loaded>) {
        binding.loadingPanel.visibility = View.GONE
        val l = result.getOrElse {
            fail(DrawingEditor.whyNotOpened(this, it, R.string.viewer_load_failed))
            return
        }
        loaded = l
        // an adopted session may have gone on without a viewer: the first look finds that out
        lastRev = adoptedRev ?: l.rev
        newestRev = lastRev
        adoptedRev = null
        if (l.kind == "ifc") attachEditor()
        binding.glView.setModel(l.mesh, look = viewerLook.tableFor(l))
        loadBands(l)
        findBeside(l)
        binding.btnFitAll.visibility = if (l.mesh.hasOutliers) View.VISIBLE else View.GONE
        when {
            l.mesh.isEmpty && !viewFilter.isEmpty -> showBanner(getString(R.string.inbox_missing))
            // A new model (`new_ifc`) has only its storeys: it is edited all the same, the first element comes from "Edit".
            l.mesh.isEmpty && ifcEditor != null && l.failedProducts == 0 -> showBanner(getString(R.string.ifc_empty_model))
            l.mesh.isEmpty -> showBanner(getString(R.string.no_geometry))
            l.verdict == "model_broken" -> showBanner(getString(R.string.model_broken, l.failedProducts, l.totalProducts))
            l.verdict == "suspect_units" -> showBanner(getString(R.string.suspect_units))
            l.mesh.hasOutliers -> showBanner(getString(R.string.viewer_outliers))
        }
        sectionLoWorld = l.mesh.centre[2] + l.mesh.lo[2]
        sectionHiWorld = l.mesh.centre[2] + l.mesh.hi[2]
        if (!l.mesh.isEmpty && sectionHiWorld - sectionLoWorld > 1e-6) {
            binding.sectionBar.visibility = View.VISIBLE
            binding.sectionSeek.progress = binding.sectionSeek.max
            applySection(binding.sectionSeek.max)
        }
        viewerLook.shown()
        setControlsEnabled(true)
        // the element a program asked to show (`show`)
        intent.getStringExtra(ShowRequest.EXTRA_SELECT)?.let { guid ->
            val id = l.mesh.idOf(guid)
            viewerLook.reveal(listOf(guid))
            if (id != null) select(id) else showBanner(getString(R.string.inbox_missing))
        }
        restore?.let { st ->
            restore = null
            st.pose?.let { binding.glView.restoreCamera(it, l.mesh.centre) }
            if (binding.sectionBar.visibility == View.VISIBLE && st.sectionProgress in 0..binding.sectionSeek.max) {
                binding.sectionSeek.progress = st.sectionProgress
                applySection(st.sectionProgress)
            }
            st.selectedGuid?.let { g -> l.mesh.idOf(g)?.let { select(it) } }
        }
    }

    private fun updateStats() {
        val l = loaded ?: return
        val nf = NumberFormat.getIntegerInstance()
        val all = getString(R.string.viewer_stats, l.mesh.elements.size, nf.format(l.mesh.triangleCount))
        val hidden = viewerLook.hidden
        binding.statsText.text = if (hidden == 0) all else "$all · ${getString(R.string.look_hidden, hidden)}"
    }

    private fun fail(message: String) {
        binding.loadingPanel.visibility = View.GONE
        setControlsEnabled(false)
        showBanner(message)
    }

    /** The user leaves the viewer himself: the main screen must not bring it back (see [ViewerMemory]). */
    private fun leave() = guardLeave { leaveNow() }

    private fun leaveNow() {
        leaving = true
        ViewerMemory.closedByUser()
        finish()
    }

    private fun showBanner(message: String) {
        binding.bannerText.text = message
        binding.bannerText.visibility = View.VISIBLE
        layoutBanner()
    }

    private val hideBanner = Runnable { binding.bannerText.visibility = View.GONE }

    /** So much of the width is not under the panel at the side. */
    private fun freeWidth(): Int {
        val panel = binding.sidePanel
        val screen = resources.displayMetrics.widthPixels
        if (panel.visibility != View.VISIBLE || panelLeaves) return screen
        val lp = panel.layoutParams as ViewGroup.MarginLayoutParams
        return screen - lp.width - lp.rightMargin
    }

    /**
     * What is said stands in the middle of the model that is seen. Beside a panel on a narrow screen there is no room for
     * it: it is over the panel for a while then, and a touch takes it away.
     */
    private fun layoutBanner() {
        val banner = binding.bannerText
        banner.removeCallbacks(hideBanner)
        if (banner.visibility != View.VISIBLE) return
        val screen = resources.displayMetrics.widthPixels
        val free = freeWidth()
        val over = free < dp(LEAST_FREE_DP)
        banner.translationX = if (over) 0f else (free - screen) / 2f
        val room = (if (over) screen else free) - dp(32)
        if (banner.maxWidth != room) banner.maxWidth = room
        if (over) banner.postDelayed(hideBanner, 6000)
    }

    /**
     * [enabled] is false while something runs (a load, an edit, a picture for the agent). Which buttons then work is
     * [ViewerControls]: the view buttons need something on the screen, the edit of an IFC model does not.
     */
    private fun setControlsEnabled(enabled: Boolean) {
        val c = ViewerControls.of(
            idle = enabled,
            hasGeometry = loaded?.mesh?.isEmpty == false,
            editable = loaded != null && ifcEditor != null,
        )
        binding.btnFit.isEnabled = c.view
        binding.btnWalk.isEnabled = c.view
        // on a phone the bar has no room for one more word: the panel "View" has the button too
        val walks = loaded?.let { it.kind == "ifc" && !it.mesh.isEmpty } == true && resources.configuration.screenWidthDp >= WALK_BUTTON_DP
        binding.btnWalk.visibility = if (walks) View.VISIBLE else View.GONE
        binding.btnFitAll.isEnabled = c.view
        binding.btnLook.isEnabled = c.view
        binding.btnLoads.isEnabled = c.view
        binding.btnResults.isEnabled = c.view
        binding.btnShowAll.isEnabled = c.view || !viewFilter.isEmpty
        binding.btnAgentView.isEnabled = c.view
        binding.btnFps.isEnabled = c.view
        binding.actionIfcEdit.isEnabled = c.edit
        binding.btnTexts.isEnabled = c.texts
    }

    override fun onGlError(message: String) {
        fail(getString(R.string.viewer_gl_failed, message))
    }

    // ------------------------------------------------------------------ section

    /** The slider is the height of the cut: all the way right = no section. */
    private fun applySection(progress: Int) {
        val l = loaded ?: return
        val max = binding.sectionSeek.max
        if (progress >= max) {
            sectionEnabled = false
            binding.sectionLabel.text = getString(R.string.section_off)
        } else {
            sectionEnabled = true
            val zWorld = sectionLoWorld + (sectionHiWorld - sectionLoWorld) * progress / max
            sectionZRel = (zWorld - l.mesh.centre[2]).toFloat()
            val height = AppLanguage.formatNumber(zWorld, 2)
            binding.sectionLabel.text = getString(R.string.section_height, if (l.kind == "ifc") "$height ${getString(R.string.scale_unit_m)}" else height)
        }
        viewerLook.showCut(mark = false)
    }

    /** The height of the section as a number, or by a storey: at the height of its windows. */
    private fun askSectionHeight() {
        val l = loaded ?: return
        val span = sectionHiWorld - sectionLoWorld
        fun go(z: Double) {
            binding.sectionSeek.progress = Math.round((z - sectionLoWorld) / span * binding.sectionSeek.max).toInt().coerceIn(0, binding.sectionSeek.max)
        }
        val now = if (sectionEnabled) l.mesh.centre[2] + sectionZRel else sectionHiWorld
        val floors = l.groups?.storeys.orEmpty().filter { r -> r.elevation?.let { it + PLAN_ABOVE_FLOOR in sectionLoWorld..sectionHiWorld } == true }
        val typed = { askIfc(getString(R.string.look_level_at), listOf(num("z", R.string.look_level_at, EditForm.fmt(Math.round(now * 1000) / 1000.0)))) { p -> if (p.has("z")) go(p.getDouble("z")) } }
        if (floors.isEmpty()) return typed()
        val names = floors.map { getString(R.string.look_level_storey, it.name, AppLanguage.formatNumber(PLAN_ABOVE_FLOOR, 1)) } + getString(R.string.look_level_at)
        AlertDialog.Builder(this)
            .setTitle(R.string.look_level_at)
            .setAdapter(CadUi.dialogItems(this, names)) { _, i -> floors.getOrNull(i)?.elevation?.let { go(it + PLAN_ABOVE_FLOOR) } ?: typed() }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** What [ViewerLook] needs of this screen. */
    private val lookHost = object : ViewerLook.Host {
        override val session: Long get() = this@Viewer3dActivity.session
        override val loaded: Viewer3dLoader.Loaded? get() = this@Viewer3dActivity.loaded
        override val selected: Int get() = selectedId
        override val lit: Boolean get() = viewFilter.highlight.isNotEmpty()
        override val level: Double? get() = if (sectionEnabled) sectionZRel.toDouble() else null

        override fun noLevel() {
            binding.sectionSeek.progress = binding.sectionSeek.max
        }

        override fun unlight(then: () -> Unit) = showAgain(viewFilter.copy(highlight = emptyList()), keepView = true, then)

        override fun work(job: () -> Unit) = worker.execute(job)
        override fun tell(message: String) = showBanner(message)
        override fun select(id: Int) = this@Viewer3dActivity.select(id)
        override fun find() = showEditPanel(PanelKind.FIND)
        override fun walk() = walk.start()
        override fun unselect() = clearSelection()

        override fun changed() {
            updateStats()
            binding.btnShowAll.visibility = if (viewFilter.isEmpty && !viewerLook.look.hides) View.GONE else View.VISIBLE
            layoutLegend()
        }

        override fun ask(title: String, fields: List<FormField>, then: (JSONObject) -> Unit) = askIfc(title, fields, onOk = then)

        override fun save(sheets: List<Table.Sheet>, ending: String) {
            val formats = Table.Format.entries
            AlertDialog.Builder(this@Viewer3dActivity)
                .setTitle(R.string.takeoff_save)
                .setAdapter(CadUi.dialogItems(this@Viewer3dActivity, listOf(R.string.takeoff_format_ods, R.string.takeoff_format_xlsx).map { getString(it) })) { _, i ->
                    export(formats[i].extension, { formats[i].write(sheets, it) }) { askWhere(it, "$ending.${formats[i].extension}") }
                }
                .setNegativeButton(R.string.s0134, null)
                .show()
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean =
        if (::walk.isInitialized && event.action != KeyEvent.ACTION_MULTIPLE && walk.key(event.keyCode, event.action == KeyEvent.ACTION_DOWN)) true else super.dispatchKeyEvent(event)

    private val walkHost = object : WalkMode.Host {
        override val session: Long get() = this@Viewer3dActivity.session
        override val loaded: Viewer3dLoader.Loaded? get() = this@Viewer3dActivity.loaded
        override fun work(job: () -> Unit) = worker.execute(job)
        override fun tell(message: String) = showBanner(message)
        override fun shown(id: Int): Boolean = viewerLook.shows(id)

        private var dockWas = false
        private var sectionWas = View.GONE

        override fun walks(on: Boolean) {
            hideEditPanel()
            if (on) {
                dockWas = dockShown
                sectionWas = binding.sectionBar.visibility
                hideDock()
            } else if (dockWas && ifcEditor != null) {
                showDock()
            }
            clearSelection()
            hidePortMarkers()
            binding.viewBar.visibility = if (on) View.GONE else View.VISIBLE
            binding.sectionBar.visibility = if (on) View.GONE else sectionWas
            binding.btnScaleCorner.visibility = if (on) View.GONE else View.VISIBLE
            if (on) {
                binding.cutBar.visibility = View.GONE
                binding.scaleCorner.visibility = View.GONE
                binding.glView.setCuts(emptyList())
            } else {
                binding.bannerText.visibility = View.GONE
                applyScaleCornerState()
                viewerLook.showCut(mark = false)
            }
        }
    }

    private val finder by lazy {
        ElementFinder(this, binding.sideContent, object : ElementFinder.Host {
            override val loaded: Viewer3dLoader.Loaded? get() = this@Viewer3dActivity.loaded

            override fun find(args: JSONObject, then: (Result<JSONObject>) -> Unit) {
                val sid = session
                worker.execute {
                    val got = CadBridge.call(sid, args.put("op", "find").put("max_reply_bytes", 0))
                    runOnUiThread { if (!isDestroyed && panelKind == PanelKind.FIND) then(got) }
                }
            }

            override fun nameOf(row: LookGroups.Row): String = viewerLook.groupName(row, loaded?.groups)

            override fun show(guid: String) = goTo(guid)
        })
    }

    /** An element that was asked for by its row: it is shown whatever was hidden, selected and brought near. */
    private fun goTo(guid: String) {
        val l = loaded ?: return
        val e = l.mesh.idOf(guid)?.let(l.mesh::element) ?: return
        viewerLook.reveal(listOf(guid))
        select(e.id)
        binding.glView.setSelected(e.id, through = true)
        if (freeWidth() < dp(LEAST_FREE_DP)) hideEditPanel()
        // the card takes room at the bottom: what is free is known when it stands there
        androidx.core.view.OneShotPreDrawListener.add(binding.root) { if (loaded === l) binding.glView.lookAt(e.lo, e.hi) }
        binding.root.invalidate()
    }

    /** The legend ends above the bars at the bottom and beside the strip of tools, whatever their size. */
    private fun layoutLegend() {
        val lp = binding.lookLegend.layoutParams as android.widget.FrameLayout.LayoutParams
        val want = binding.bottomArea.height + dp(8)
        if (lp.bottomMargin != want) {
            lp.bottomMargin = want
            binding.lookLegend.layoutParams = lp
        }
    }

    // ------------------------------------------------------------------ selection and properties

    override fun onPicked(id: Int) {
        if (isDestroyed) return
        when {
            asksForNote -> noteOn(id)
            asksForEnd != null -> loaded?.mesh?.guidOf(id)?.let { guid ->
                val then = asksForEnd
                stopTaps()
                then?.invoke(guid)
            }
            id == 0 -> {
                if (selectedId == 0 && loaded?.mesh?.isEmpty == false) showBanner(getString(if (loaded?.kind == "ifc") R.string.pick_nothing_find else R.string.pick_nothing))
                clearSelection()
            }
            id == selectedId && moreBars() -> Unit
            deeper(id) -> Unit
            else -> {
                select(id)
                binding.glView.under { u ->
                    if (isDestroyed || selectedId != id) return@under
                    pile = around(u, id)
                    showOther()
                }
            }
        }
    }

    /** What was under the finger, and which of it is selected; see [deeper]. */
    private var pile: Pair<GlSceneView.Under, Int>? = null

    /** An edge can be touched that no ray meets: the touched one is first then. */
    private fun around(u: GlSceneView.Under, id: Int): Pair<GlSceneView.Under, Int> =
        (if (id in u.ids) u else GlSceneView.Under(u.x, u.y, u.corner, listOf(id) + u.ids)).let { it to it.ids.indexOf(id) }

    /** The button in the card for the next one of [pile]: a second touch without having to hit the same place. */
    private fun showOther() {
        val (p, at) = pile?.takeIf { (p, at) -> p.ids.size > 1 && p.ids[at] == selectedId } ?: run {
            binding.btnOther.visibility = View.GONE
            return
        }
        binding.btnOther.text = getString(R.string.pick_other, at + 1, p.ids.size)
        binding.btnOther.visibility = View.VISIBLE
    }

    private fun nextUnder() {
        val (p, at) = pile ?: return
        val next = (at + 1) % p.ids.size
        pile = p to next
        select(p.ids[next])
        showBanner(getString(R.string.pick_next, next + 1, p.ids.size))
    }

    /**
     * A second touch at the same place selects what stands behind the first or close beside it, a third the next, and so round:
     * a column between two walls, a beam in a slab. False: [id] is another thing than is selected, nothing more to ask.
     */
    private fun deeper(id: Int): Boolean {
        val before = pile?.takeIf { (p, at) -> selectedId != 0 && p.ids[at] == selectedId }
        if (id != selectedId && before == null) return false
        binding.glView.under { u ->
            if (isDestroyed) return@under
            val same = before != null && u.again(before.first, dp(24).toFloat())
            if (!same) pile = around(u, id)
            when {
                !same && id != selectedId -> select(id)
                (pile?.first?.ids?.size ?: 0) > 1 -> nextUnder()
            }
        }
        return true
    }

    /** What the core knows of the selected bar (`rebar`): who has its position, what lies in the same concrete. */
    private var barAbout: JSONObject? = null
    private var barStep = 0

    /** A touch of the selected bar again: all of its position, then all the bars of its concrete, then every bar again. */
    private fun moreBars(): Boolean {
        val about = barAbout ?: return false
        fun of(key: String) = guidsOf(about.optJSONArray(key)).toSet()
        barStep = (barStep + 1) % 3
        when (barStep) {
            1 -> about.optJSONObject("position")?.let { BarPosition(it) }?.let { p ->
                viewerLook.among(of("same"))
                showBanner(getString(R.string.bars_shown_position, p.mark, p.count, AppLanguage.formatNumber(p.mass, 1)))
            } ?: return moreBars()
            2 -> {
                if (!about.has("together")) return moreBars()
                val all = of("together")
                viewerLook.among(all)
                showBanner(getString(R.string.bars_shown_host, about.optJSONObject("host")?.optString("name").orEmpty(), all.size))
            }
            else -> viewerLook.among(null)
        }
        return true
    }

    private fun select(id: Int) {
        val l = loaded ?: return
        val guid = l.mesh.guidOf(id)
        if (guid == null) {
            clearSelection()
            return
        }
        selectedId = id
        barAbout = null
        barStep = 0
        viewerLook.wake(guid)
        showOther()
        if (binding.bannerText.text.toString() in listOf(getString(R.string.pick_nothing), getString(R.string.pick_nothing_find))) binding.bannerText.visibility = View.GONE
        selectedLocked = false
        selectedClass = null
        selectedType = null
        selectedStorey = null
        selectedOrigin = null
        selectedAngle = null
        binding.glView.setSelected(id)
        refreshEditPanel()
        showPortMarkers(guid)
        viewerLook.selectionChanged()
        val seq = ++propertySeq
        if (l.kind != "ifc") {
            showPanel(PropertyText.fromHandle(guid, labels))
            return
        }
        showPanel(PropertyText.Panel(guid, "", emptyList()))
        val sid = session
        worker.execute {
            val reply = Viewer3dLoader.properties(sid, guid)
            val isBar = reply.getOrNull()?.optString("class").orEmpty().startsWith("IfcReinforcing")
            val about = if (isBar) CadBridge.call(sid, JSONObject().put("op", "rebar").put("guid", guid).put("max_reply_bytes", 0)).getOrNull() else null
            val report = if (isBar) CadBridge.call(sid, JSONObject().put("op", "quick_report").put("guid", guid)).getOrNull() else null
            runOnUiThread {
                if (isDestroyed || seq != propertySeq) return@runOnUiThread
                barAbout = about
                reply.onSuccess {
                    selectedLocked = PropertyText.isLocked(it)
                    selectedClass = if (it.isNull("class")) null else it.optString("class").ifEmpty { null }
                    selectedType = it.optJSONObject("type")?.optString("guid")
                    selectedStorey = it.optJSONObject("storey")?.optString("guid")
                    it.optJSONObject("placement")?.let { pl ->
                        val o = pl.optJSONArray("origin")
                        if (o != null && o.length() == 3) selectedOrigin = DoubleArray(3) { k -> o.optDouble(k) }.takeIf { v -> v.all { x -> x.isFinite() } }
                        selectedAngle = pl.optDouble("angle").takeIf { a -> a.isFinite() }
                    }
                    showPanel(PropertyText.fromIfc(it, labels), about?.let { a -> BarCard.of(this, a, report) })
                    refreshEditPanel() // the buttons that depend on the class (a tee on a segment)
                }
                    .onFailure { showPanel(PropertyText.Panel(guid, getString(R.string.prop_load_failed, it.message ?: ""), emptyList())) }
            }
        }
    }

    private fun clearSelection() {
        selectedId = 0
        barAbout = null
        viewerLook.among(null)
        selectedLocked = false
        selectedClass = null
        selectedType = null
        selectedStorey = null
        selectedOrigin = null
        selectedAngle = null
        propertySeq++
        binding.glView.setSelected(0)
        binding.propertyPanel.visibility = View.GONE
        hidePortMarkers()
        refreshEditPanel()
        viewerLook.selectionChanged()
    }

    // ------------------------------------------------------------------ C12.9: "+" at the free ports of the selection

    private var markerSeq = 0

    /** A marker in front of every free port of the selected element; a tap on one starts a run from that port. */
    private fun showPortMarkers(guid: String) {
        val ed = ifcEditor ?: return
        val l = loaded ?: return
        val seq = ++markerSeq
        worker.execute {
            val got = ed.read("ports") { put("guid", guid) }
            val arr = got.getOrNull()?.optJSONArray("ports")
            // C12.9: no marker at a port from which no piece can be laid (a wall nearer than the least piece, a refusal)
            val free = if (arr == null) emptyList() else List(arr.length()) { arr.getJSONObject(it) }
                .filter { it.isNull("connected_to") }
                .filter { seq == markerSeq && ed.buildsFrom(it) }
            runOnUiThread {
                if (isDestroyed || seq != markerSeq || laying != null || live != null || loaded !== l) return@runOnUiThread
                if (free.isEmpty()) {
                    binding.glView.setMarkers(emptyList(), null, null)
                    return@runOnUiThread
                }
                val c = l.mesh.centre
                val shapes = PreviewShapes()
                val points = free.map { port ->
                    val at = port.optJSONArray("at")
                    val dir = port.optJSONArray("dir")
                    val a = DoubleArray(3) { (at?.optDouble(it) ?: 0.0) - c[it] }
                    val m = DoubleArray(3) { a[it] + 0.18 * (dir?.optDouble(it) ?: 0.0) }
                    shapes.line(a, m)
                    shapes.mark(m[0], m[1], m[2], 0.07)
                    m
                }
                binding.glView.setMarkers(points, shapes) { i -> startRouteFromPort(free[i]) }
            }
        }
    }

    private fun hidePortMarkers() {
        markerSeq++
        binding.glView.setMarkers(emptyList(), null, null)
    }

    /** A run from a free port: the run of the palette of its kind and system, its size, from its place and direction. */
    private fun startRouteFromPort(port: JSONObject) {
        if (ifcEditor == null) return
        val lang = AppLanguage.current
        worker.execute {
            val cats = PaletteModel.load(this, lang)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                val runs = cats.getOrNull().orEmpty().flatMap { it.items }.filter { it.isRun }
                val kind = port.optString("kind")
                val system = port.optString("system_type")
                val item = runs.firstOrNull { it.portKind == kind && it.systemType == system } ?: runs.firstOrNull { it.portKind == kind }
                if (item == null) {
                    showBanner(getString(R.string.ifc_port_no_run, kind))
                    return@runOnUiThread
                }
                val at = port.optJSONArray("at") ?: return@runOnUiThread
                val dir = port.optJSONArray("dir")
                val p = PaletteModel.params(item, JSONObject())
                storeyGuid()?.let { p.put("storey", it) }
                val d = port.optDouble("diameter", Double.NaN)
                if (kind == "PIPE" && d.isFinite() && d > 0.0) p.put("profile", JSONObject().put("circle", d))
                p.put("elevation", at.optDouble(2) - floorZ())
                hidePortMarkers()
                val start = doubleArrayOf(at.optDouble(0), at.optDouble(1), at.optDouble(2), dir?.optDouble(0) ?: 1.0, dir?.optDouble(1) ?: 0.0)
                startRoute(item, p, null, port.optString("guid"), start)
            }
        }
    }

    /**
     * The properties of the selected element. In an IFC model that can be edited a row with a pencil is changed by a tap
     * (its name, an attribute, a property or a quantity), a set of the element's own has a "+" for a new property, and
     * "Add property" at the top makes a property in any set. The other rows are only read (their text can be copied).
     */
    /** [above]: what goes before the properties. */
    private fun showPanel(panel: PropertyText.Panel, above: View? = null) {
        binding.propTitle.text = panel.title
        binding.propSubtitle.text = panel.subtitle
        binding.propSubtitle.visibility = if (panel.subtitle.isEmpty()) View.GONE else View.VISIBLE
        val rows = binding.propRows
        rows.removeAllViews()
        above?.let(rows::addView)
        val guid = if (ifcEditor != null && loaded?.kind == "ifc") selectedGuid() else null
        if (guid != null && panel.rows.any { it is PropertyText.Row.Item && it.edit != null }) {
            rows.addView(LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = android.view.Gravity.CENTER_VERTICAL
                setPadding(0, dp(4), 0, dp(2))
                addView(TextView(context).apply {
                    text = getString(R.string.prop_tap_hint)
                    textSize = 12f
                    setTextColor(getColor(R.color.panelTextSecondary))
                }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                addView(CadUi.pill(context, getString(R.string.prop_add), CadUi.Look.PRIMARY, ButtonGlyphs.of(R.string.prop_add)) {
                    guarded { askProp(guid) }
                })
            })
        }
        for (r in panel.rows) {
            when (r) {
                is PropertyText.Row.Section -> {
                    val title = TextView(this).apply {
                        text = r.title
                        textSize = 12f
                        setTextColor(getColor(R.color.accent))
                        setPadding(0, dp(10), 0, dp(2))
                    }
                    val set = r.pset
                    if (guid == null || set == null) {
                        rows.addView(title)
                    } else {
                        rows.addView(LinearLayout(this).apply {
                            orientation = LinearLayout.HORIZONTAL
                            gravity = android.view.Gravity.BOTTOM
                            addView(title, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                            addView(ImageView(context).apply {
                                setImageResource(R.drawable.ic_plus)
                                setColorFilter(getColor(R.color.accent))
                                contentDescription = getString(R.string.prop_add_to, set)
                                CadUi.tip(this, getString(R.string.prop_add_to, set))
                                setPadding(dp(8), dp(6), dp(4), dp(2))
                                background = rowRipple()
                                setOnClickListener { guarded { if (PropertyText.standardSet(set)) askStandardProp(guid, set) else askProp(guid, set) } }
                            }, LinearLayout.LayoutParams(dp(32), dp(28)))
                        })
                    }
                }
                is PropertyText.Row.Item -> {
                    val edit = r.edit
                    val g = guid
                    val canEdit = g != null && edit != null
                    rows.addView(LinearLayout(this).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = android.view.Gravity.CENTER_VERTICAL
                        addView(TextView(context).apply {
                            text = r.name
                            textSize = 13f
                            setTextColor(getColor(R.color.panelTextSecondary))
                        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                        addView(TextView(context).apply {
                            text = r.value
                            textSize = 13f
                            setTextColor(getColor(R.color.panelTextPrimary))
                            // a row that a tap changes is not selectable text: the tap goes to the row
                            if (!canEdit) setTextIsSelectable(true)
                        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                        if (g != null && edit != null) {
                            addView(ImageView(context).apply {
                                setImageResource(R.drawable.ic_pencil)
                                setColorFilter(getColor(R.color.accent))
                                setPadding(dp(6), 0, 0, 0)
                            }, LinearLayout.LayoutParams(dp(22), dp(16)))
                            setPadding(0, dp(3), 0, dp(3))
                            background = rowRipple()
                            isClickable = true
                            isFocusable = true
                            setOnClickListener { guarded { askRowEdit(g, edit) } }
                        }
                    })
                }
            }
        }
        binding.propertyPanel.visibility = View.VISIBLE
    }

    /** The touch feedback of the theme for a row that a tap changes. */
    private fun rowRipple(): android.graphics.drawable.Drawable? {
        val tv = android.util.TypedValue()
        if (!theme.resolveAttribute(android.R.attr.selectableItemBackground, tv, true) || tv.resourceId == 0) return null
        return getDrawable(tv.resourceId)
    }

    /**
     * A tap on a row of the panel: the value in a box of its kind (text, number, whole number, yes / no), written back
     * with the same type (`set_attr`, or `set_prop` with the measure the file gave). Nothing is written when the value
     * is left as it was. A property of the element's own set can be removed from here.
     */
    private fun askRowEdit(guid: String, e: PropertyText.Edit) {
        val type = when (e) {
            is PropertyText.Edit.Attr -> e.type
            is PropertyText.Edit.Prop -> e.measure
        }
        val input = PropertyText.inputOf(type)
        if (input == null) {
            showBanner(getString(R.string.prop_not_editable, type ?: "?"))
            return
        }
        val title = when (e) {
            is PropertyText.Edit.Attr -> e.attribute
            is PropertyText.Edit.Prop -> nameOf(e)
        }
        val kind = when (input) {
            PropertyText.Input.TEXT -> FormField.Kind.TEXT
            PropertyText.Input.NUMBER -> FormField.Kind.NUMBER
            PropertyText.Input.INTEGER -> FormField.Kind.INT
            PropertyText.Input.FLAG -> FormField.Kind.FLAG
        }
        val initial = if (input == PropertyText.Input.FLAG) {
            (PropertyText.valueOf(input, e.current) == true).toString()
        } else {
            e.current
        }
        val label = if (input == PropertyText.Input.FLAG) title else getString(R.string.ifc_f_value)
        val form = EditForm(this, listOf(FormField("value", label, kind, initial)))
        val where = when (e) {
            is PropertyText.Edit.Attr -> getString(R.string.prop_attribute_of, type ?: "?")
            is PropertyText.Edit.Prop -> listOfNotNull(
                "${e.set} · ${type ?: "IfcLabel"}",
                if (e.fromType) getString(R.string.prop_from_type) else null,
            ).joinToString("\n")
        }
        val remove = e is PropertyText.Edit.Prop && !e.fromType
        FormDialog.show(
            this, title, form, getString(R.string.ed_apply), getString(R.string.s0134),
            message = where,
            neutralLabel = if (remove) getString(R.string.prop_delete) else null,
            onNeutral = if (remove && e is PropertyText.Edit.Prop) {
                {
                    val p = JSONObject().put("pset", e.set).put("name", e.name).put("value", JSONObject.NULL)
                    runEdit(getString(R.string.prop_delete)) { it.edit(guid, "set_prop", p) }
                }
            } else {
                null
            },
        ) {
            form.collect(onlyChanged = true)
                .onSuccess { out ->
                    if (!out.has("value")) return@onSuccess // left as it was: nothing to write
                    val v = out.get("value")
                    when (e) {
                        is PropertyText.Edit.Attr -> {
                            val p = JSONObject().put("name", e.attribute).put("value", v)
                            runEdit(getString(R.string.prop_change_of, e.attribute)) { it.edit(guid, "set_attr", p) }
                        }
                        is PropertyText.Edit.Prop -> {
                            val p = JSONObject().put("pset", e.set).put("name", e.name).put("value", v)
                            e.measure?.let { p.put("type", it) }
                            runEdit(getString(R.string.prop_change_of, nameOf(e))) { it.edit(guid, "set_prop", p) }
                        }
                    }
                }
                .onFailure { showBanner(getString(R.string.ed_bad_number, it.message ?: "")) }
        }
    }

    /** What the card calls a property. */
    private fun nameOf(e: PropertyText.Edit.Prop) = if (e.set == PropertyText.STRENGTH && e.name == PropertyText.CHECKED) labels.checked else e.name

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density + 0.5f).toInt()

    // ------------------------------------------------------------------ editing of the model (phase 6A)
    // Every change is an `edit` request on the session (IfcEditor); the 3D model is rebuilt from it afterwards.

    private var ifcEditor: IfcEditor? = null

    /** Changed here (or by an agent) and not yet written to a file the user chose. */
    private var dirty = false

    /** Whether the model has edits that no file has. As long as it does, a copy of it is kept ([Backups]). */
    private fun edited(yes: Boolean) {
        dirty = yes
        val uri = uriText ?: return
        // a model that the app made is written into its own file after every edit
        if (!yes) Backups.drop(this, uri) else if (session > 0L && ownModel() == null) Backups.keep(this, uri, binding.titleText.text.toString(), session)
    }

    /** The revision that is on the screen. */
    @Volatile private var lastRev = 0L

    /** The newest revision that the viewer has heard of. The screen may be behind it: the model is still being read. */
    @Volatile private var newestRev = 0L

    private val tries = Tries()

    /** The viewer is seen (another app may be beside it, or a question over it): only then it asks for the edits of agents. */
    private var seen = false
    private val pollHandler = Handler(Looper.getMainLooper())
    private val pollAgent = object : Runnable {
        override fun run() {
            val ed = ifcEditor ?: return
            worker.execute { lookForEdits(ed) }
            pollHandler.postDelayed(this, 1000)
        }
    }

    /** Looks now whether an agent has changed the model, and every second from now on as long as the viewer is seen. */
    private fun look() {
        pollHandler.removeCallbacks(pollAgent)
        if (seen) pollHandler.post(pollAgent)
    }

    /**
     * Worker thread: the model that is on the screen is not the one of the session any more, so it is read again. A reading
     * that fails (there was no memory for it) leaves the screen behind, and the next looks try again.
     */
    private fun lookForEdits(ed: IfcEditor) {
        val st = ed.status().getOrNull() ?: return
        if (ifcEditor !== ed) return
        checkSourceFile(ed, st)
        if (st.rev == lastRev) return
        val byAgent = st.rev != newestRev
        if (byAgent) {
            newestRev = st.rev
            tries.anew()
            runOnUiThread { if (ifcEditor === ed) edited(true) } // see [runEdit]
        }
        if (!tries.now()) return
        val fresh = Viewer3dLoader.load(session, viewFilter, viewerLook.request).onSuccess { lastRev = it.rev }
        tries.done(fresh.isSuccess)
        runOnUiThread {
            if (isDestroyed || ifcEditor !== ed) return@runOnUiThread
            fresh.onSuccess {
                textsOutOfDate()
                applyEdited(it)
                if (byAgent) showBanner(getString(R.string.ed_agent_changed)) else binding.bannerText.visibility = View.GONE
            }.onFailure { showBanner(DrawingEditor.whyNotOpened(this, it, R.string.viewer_load_failed)) }
        }
    }

    // ---- С26: the file of an exchange folder was replaced under the viewer (a new release of the outside program)

    /** The hash of a version of the file the person chose to keep working beside ("keep mine"): not asked about again. */
    @Volatile private var ignoredSha: String? = null
    @Volatile private var rereading = false
    private var changedDialog: AlertDialog? = null

    /**
     * The poll's look at the file of the exchange folder the model was read from, as the drawing screen does it
     * (С4.5): the core says its length or time changed, the hash says whether it is another file. Worker thread.
     */
    private fun checkSourceFile(ed: IfcEditor, st: DrawingEditor.Status) {
        if (!st.diskChanged || rereading || changedDialog != null) return
        val file = apiFile ?: return
        if (System.currentTimeMillis() - file.lastModified() < 700L) return // still being written: look again next second
        val sha = runCatching { ApiRouter.sha256(file) }.getOrNull() ?: return
        if (sha == st.sourceSha256 || sha == ignoredSha) return
        runOnUiThread {
            if (isDestroyed || ifcEditor !== ed || rereading || changedDialog != null) return@runOnUiThread
            if (dirty || st.unsaved) askAboutNewVersion(sha) else rereadSource(sha)
        }
    }

    /** The model has edits: nothing happens until the person chooses the new version or their own. */
    private fun askAboutNewVersion(sha: String) {
        changedDialog = AlertDialog.Builder(this)
            .setTitle(getString(R.string.ext_changed))
            .setMessage(getString(R.string.c26_new_version_text))
            .setPositiveButton(getString(R.string.ext_open_new)) { _, _ -> changedDialog = null; rereadSource(sha) }
            .setNegativeButton(getString(R.string.ext_keep_mine)) { _, _ -> changedDialog = null; ignoredSha = sha }
            .setOnCancelListener { changedDialog = null; ignoredSha = sha }
            .show()
    }

    /**
     * The file is read again into a new session that takes the place of the old one; the camera and the highlight stay.
     * With edits this is "open the new version": they are dropped. A file that cannot be read leaves the old session as
     * it is and is not tried again until it changes once more.
     */
    private fun rereadSource(sha: String) {
        val file = apiFile ?: return
        rereading = true
        val old = session
        worker.execute {
            val asRead = knownFile(file)
            val fresh = runCatching {
                val sid = CadBridge.open(file.absolutePath).getOrThrow()
                try {
                    sid to Viewer3dLoader.load(sid, viewFilter, viewerLook.request).getOrThrow()
                } catch (t: Throwable) {
                    CadBridge.close(sid)
                    throw t
                }
            }
            runOnUiThread {
                rereading = false
                if (isDestroyed) {
                    fresh.getOrNull()?.let { (sid, _) -> Keeper.after { CadBridge.close(sid) } }
                    return@runOnUiThread
                }
                fresh.onSuccess { (sid, l) ->
                    pollHandler.removeCallbacks(pollAgent)
                    edited(false) // of the old session: the copy of its edits goes too
                    session = sid
                    if (old > 0L && old != sid) worker.execute { closeBehind(old, null) }
                    known = asRead
                    lastRev = l.rev
                    newestRev = l.rev
                    textsOutOfDate()
                    applyEdited(l)
                    attachEditor()
                    showBanner(getString(R.string.ext_reread))
                }.onFailure {
                    ignoredSha = sha
                    showBanner(getString(R.string.ext_unreadable))
                }
            }
        }
    }

    /** A file that waits for the person to choose its place (see [PendingExport]). */
    private var pendingExport: PendingExport? = null

    private val written = Written()

    /** A file of the person's holds the model in this state: saved, if nothing has been changed since. */
    private fun heldByFile(state: PendingExport.Revision?) {
        written.to(state ?: return)
        if (written.holds(PendingExport.Revision(session, newestRev))) edited(false)
    }

    /** The file that the person has chosen a place for is being written. */
    private var writing = false

    /** The process was taken out of memory with edits that no file had, and no copy either. */
    private var editsLost = false

    /** Says so, once; not before the person has chosen: a file that waits for its place may hold the edits. */
    private fun tellEditsLost() {
        if (!editsLost || pendingExport != null || writing) return
        editsLost = false
        showBanner(getString(R.string.viewer_edits_lost))
    }

    private val saveModel = registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri ->
        val export = pendingExport
        pendingExport = null
        if (uri == null) {
            export?.discard()
            showBanner(getString(R.string.save_cancelled))
            tellEditsLost()
            return@registerForActivityResult
        }
        writing = true
        worker.execute {
            val done = runCatching {
                if (export == null) {
                    PendingExport.removeEmpty(this, uri)
                    error(getString(R.string.s0041))
                }
                export.writeTo(this, uri)
            }
            export?.discard()
            runOnUiThread {
                writing = false
                if (isDestroyed) return@runOnUiThread
                done.onSuccess {
                    export?.holds?.let {
                        editsLost = false // if the edits of a process that is gone had no copy, they are in this file
                        heldByFile(it)
                    }
                    showBanner(getString(R.string.s0039))
                }.onFailure { showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
                tellEditsLost()
            }
        }
    }

    /** Hands a finished file over to the person: the system asks where it goes, [saveModel] gets the answer. */
    private fun askWhere(export: PendingExport, ending: String) {
        pendingExport = export
        saveModel.launch((intent.getStringExtra(EXTRA_TITLE) ?: "model").substringBeforeLast('.') + ending)
    }

    /** A text made from the model (a table, a sheet, a translation file) on its way to the file that the person chooses. */
    private fun export(text: String, extension: String, launch: (PendingExport) -> Unit) =
        export(extension, { it.write(text.toByteArray(Charsets.UTF_8)) }, launch)

    /** The same for a file that is more than text: [write] puts its bytes. */
    private fun export(extension: String, write: (OutputStream) -> Unit, launch: (PendingExport) -> Unit) {
        val out = PendingExport.file(this, "$EXPORT_NAME.$extension")
        worker.execute {
            val written = runCatching { out.outputStream().use(write) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                written.onSuccess { launch(PendingExport(out)) }
                    .onFailure { showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    /** An IFC model is on the screen: the edit button appears, agents may see the session, their edits are watched. */
    private fun attachEditor() {
        val sid = session
        if (sid <= 0L) return
        val ed = IfcEditor(sid)
        ifcEditor = ed
        binding.actionIfcEdit.visibility = View.VISIBLE
        binding.btnTexts.visibility = View.VISIBLE
        val book = noteBook()
        worker.execute {
            book?.let { NoteBook.tell(sid, it.file) }
            ed.share()
        }
        notesStamp = null
        readNotes()
        refreshStoreys(ed)
        if (seen) pollHandler.postDelayed(pollAgent, 1000)
        // the person keeps the tools of "Edit" on the right: they are there as soon as the model is
        if (EditDockPrefs.isOn(this)) binding.root.post { showDock() }
    }

    /** A model (rebuilt after an edit) replaces the one on the screen. */
    private fun applyEdited(l: Viewer3dLoader.Loaded, keepView: Boolean = true) {
        endLive() // a move, copy or turn being set belongs to the model that goes
        endLaying()
        hidePortMarkers()
        // the points of a measurement belong to the model as it was (its centre may have moved)
        if (steps.mode != MeasureMode.NONE) {
            steps.clear()
            aimPoint = null
            liveTag = null
            liveSeq++
            drawMeasure()
            showMeasureHint()
        }
        val keep = selectedGuid() // asked of the model on the screen, before it is replaced
        loaded = l
        pile = null
        clearSelection()
        pinNotes()
        binding.glView.setModel(l.mesh, keepView, viewerLook.tableFor(l))
        loadBands(l)
        sectionLoWorld = l.mesh.centre[2] + l.mesh.lo[2]
        sectionHiWorld = l.mesh.centre[2] + l.mesh.hi[2]
        // The first element of a model that was empty: the section slider (off for an empty model) appears now.
        if (!walk.on && binding.sectionBar.visibility != View.VISIBLE && !l.mesh.isEmpty && sectionHiWorld - sectionLoWorld > 1e-6) {
            binding.sectionBar.visibility = View.VISIBLE
            binding.sectionSeek.progress = binding.sectionSeek.max
        }
        applySection(binding.sectionSeek.progress)
        viewerLook.shown()
        setControlsEnabled(true)
        // the same element stays selected (with its new properties) unless the edit removed it
        keep?.let { g -> l.mesh.idOf(g)?.let { select(it) } }
        if (panelKind == PanelKind.FIND && binding.sidePanel.visibility == View.VISIBLE) finder.fill()
        walk.modelChanged()
    }

    /** C27: the walls of other programs become walls of SikkatuCAD: the selected one, or all of them. */
    private fun askTakeOver() {
        val wall = selectedGuid()?.takeIf { selectedClass?.startsWith("IfcWall") == true }
        val run = { targets: String? ->
            val p = JSONObject()
            if (targets != null) p.put("targets", org.json.JSONArray().put(targets))
            runEdit(getString(R.string.ifc_take_over_walls), describe = { reply -> takeOverText(reply) }) { it.edit(null, "take_over_walls", p) }
        }
        val items = if (wall != null) listOf(getString(R.string.ifc_take_over_this), getString(R.string.ifc_take_over_all)) else listOf(getString(R.string.ifc_take_over_all))
        AlertDialog.Builder(this)
            .setTitle(R.string.ifc_take_over_walls)
            .setAdapter(CadUi.dialogItems(this, items)) { _, i -> run(if (wall != null && i == 0) wall else null) }
            .setNegativeButton(android.R.string.cancel, null)
            .show()
    }

    /** How many walls were taken and why the others were left (the first one named). */
    private fun takeOverText(reply: JSONObject): String {
        val taken = reply.optJSONArray("taken")?.length() ?: 0
        val left = reply.optJSONArray("left") ?: org.json.JSONArray()
        val head = getString(R.string.ifc_take_over_done, taken, left.length())
        val first = left.optJSONObject(0) ?: return head
        val why = CoreMessages.finding(first.optString("why"), AppLanguage.current)
        return head + "\n" + getString(R.string.ifc_take_over_left, first.optString("name").ifEmpty { first.optString("guid") }, why)
    }

    private fun runEdit(label: String, describe: ((JSONObject) -> String)? = null, block: (IfcEditor) -> Result<JSONObject>) {
        val ed = ifcEditor ?: return
        setControlsEnabled(false)
        worker.execute {
            // The windows and doors that a deleted wall leaves without a wall (`orphaned_fillings`).
            var orphans = 0
            var layersLeft = 0 // insulation and facing whose shape the program cannot change with the opening of their wall
            var newGuid: String? = null // the element an edit made (a copy, a wall ...): it is selected, so the person sees it
            var sikkatuNotice = false // C12.6: the first new element in a model from SIKKATU does not go back into it
            var said: String? = null // C27: what the edit itself says, in place of "done"
            val outcome = block(ed).mapCatching { reply ->
                if (describe != null) said = describe(reply)
                newestRev = reply.optLong("rev", newestRev)
                // at once: a large model is read for seconds, and the viewer may be closed or the reading fail meanwhile
                runOnUiThread { edited(true) }
                orphans = reply.optJSONArray("orphaned_fillings")?.length() ?: 0
                layersLeft = reply.optInt("layers_left")
                sikkatuNotice = reply.has("sikkatu_notice")
                newGuid = reply.optString("new_guid").ifEmpty { null }
                // if this fails, the looks for the edits of agents bring the model later (see [lookForEdits])
                Viewer3dLoader.load(session, viewFilter, viewerLook.request).getOrThrow().also { lastRev = it.rev } to (reply.optJSONArray("warnings")?.length() ?: 0)
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                outcome.onSuccess { (model, notes) ->
                    saveOwn(quiet = true) // a model of the app's own is written back after every change, as a new drawing is
                    textsOutOfDate()
                    applyEdited(model)
                    ifcEditor?.let { refreshStoreys(it) } // a storey may have been added
                    newGuid?.let { g -> model.mesh.idOf(g)?.let { select(it) } }
                    showBanner(
                        when {
                            said != null -> said!!
                            sikkatuNotice -> getString(R.string.ifc_done_sikkatu, label)
                            orphans > 0 -> getString(R.string.ifc_done_orphans, label, orphans)
                            layersLeft > 0 -> getString(R.string.ifc_done_layers, label, layersLeft)
                            notes > 0 -> getString(R.string.ifc_done_notes, label)
                            else -> getString(R.string.ed_done, label)
                        }
                    )
                }.onFailure {
                    setControlsEnabled(true)
                    showBanner(DrawingEditor.message(it))
                }
            }
        }
    }

    private fun selectedGuid(): String? = loaded?.mesh?.guidOf(selectedId)

    /** Nothing is hidden and nothing lit up any more: the whole model again, the selected element and the colours kept; [then] the rest. */
    private fun showWholeModel(then: () -> Unit = {}) {
        viewerLook.showAll()
        if (viewFilter.isEmpty) return then()
        showAgain(ViewFilter.NONE, keepView = false, then)
    }

    /** The model by another [filter], the selected element and the colours kept. */
    private fun showAgain(filter: ViewFilter, keepView: Boolean, then: () -> Unit) {
        val keep = selectedGuid()
        viewFilter = filter
        binding.bannerText.visibility = View.GONE
        setControlsEnabled(false)
        worker.execute {
            val fresh = Viewer3dLoader.load(session, filter, viewerLook.request)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                fresh.onSuccess { model ->
                    applyEdited(model, keepView)
                    keep?.let { g -> model.mesh.idOf(g)?.let { select(it) } }
                    then()
                }.onFailure {
                    setControlsEnabled(true)
                    showBanner(DrawingEditor.message(it))
                }
            }
        }
    }

    /** A pinned element gets a warning first; the change is not forbidden. */
    private fun guarded(block: () -> Unit) {
        if (!selectedLocked) {
            block()
            return
        }
        AlertDialog.Builder(this)
            .setMessage(R.string.ifc_locked_warning)
            .setPositiveButton(android.R.string.ok) { _, _ -> block() }
            .setNegativeButton(android.R.string.cancel, null)
            .show()
    }

    private fun askIfc(title: String, fields: List<FormField>, okLabel: String = getString(R.string.ed_apply), onOk: (JSONObject) -> Unit) {
        val form = EditForm(this, fields)
        FormDialog.show(this, title, form, okLabel, getString(R.string.s0134)) {
            form.collect()
                .onSuccess { onOk(it) }
                .onFailure { showBanner(getString(R.string.ed_bad_number, it.message ?: "")) }
        }
    }

    private fun num(key: String, label: Int, initial: String) = FormField(key, getString(label), FormField.Kind.NUMBER, initial)
    private fun pt(key: String, label: Int, initial: String) = FormField(key, getString(label), FormField.Kind.POINT, initial)
    private fun pt3(key: String, label: Int, initial: String) = FormField(key, getString(label), FormField.Kind.POINT3, initial)
    private fun txt(key: String, label: Int, initial: String) = FormField(key, getString(label), FormField.Kind.TEXT, initial)

    // The edit panel is the same kind of side panel as the one of the drawings: a button in the bottom bar opens it,
    // the buttons are small ovals in framed groups (see SideColumn), the forms are dialogs.

    private fun showEditPanel(kind: PanelKind = PanelKind.EDIT) {
        if (kind !in listOf(PanelKind.SETTINGS, PanelKind.FILES, PanelKind.LOOK, PanelKind.FIND) && ifcEditor == null) return
        panelKind = kind
        renderSidePanel()
        layoutEditPanel()
        val p = binding.sidePanel
        p.animate().cancel()
        panelLeaves = false
        if (p.visibility != View.VISIBLE) {
            p.translationX = resources.displayMetrics.widthPixels.toFloat()
            p.alpha = 0f
            p.visibility = View.VISIBLE
        }
        layoutBanner()
        p.animate().translationX(0f).alpha(1f).setDuration(140L).start()
    }

    /** The panel is on its way out: what is framed now has its room too. */
    private var panelLeaves = false

    private fun hideEditPanel() {
        val p = binding.sidePanel
        viewerLook.open = false
        if (p.visibility != View.VISIBLE) return
        panelLeaves = true
        p.animate().cancel()
        p.animate()
            .translationX(resources.displayMetrics.widthPixels.toFloat())
            .alpha(0f)
            .setDuration(120L)
            .withEndAction {
                p.visibility = View.GONE
                panelLeaves = false
                p.translationX = 0f
                p.alpha = 1f
                layoutBanner()
            }
            .start()
    }

    /** The panel stands to the right, below the top bar and above the bars at the bottom. */
    private fun layoutEditPanel() {
        val p = binding.sidePanel
        val lp = p.layoutParams as android.widget.FrameLayout.LayoutParams
        val screen = resources.displayMetrics.widthPixels
        val end = if (dockShown) dp(DOCK_WIDTH_DP + 16) else dp(8)
        // beside "View" and the notes as much of the model stays in sight as can be: what is chosen there is seen there
        val wide = if (panelKind in listOf(PanelKind.LOOK, PanelKind.FIND, PanelKind.NOTES)) dp(LOOK_WIDTH_DP) else maxOf((screen * 0.54f).toInt(), dp(300))
        val width = wide.coerceAtMost(screen - end - dp(8))
        val bottom = binding.bottomArea.height + dp(8)
        if (lp.width != width || lp.bottomMargin != bottom || lp.rightMargin != end) {
            lp.width = width
            lp.bottomMargin = bottom
            lp.rightMargin = end
            lp.marginEnd = end
            p.layoutParams = lp
            layoutBanner()
        }
    }

    /** The selection changed (or the model was rebuilt): what the panel offers for the element changes with it. */
    private fun refreshEditPanel() {
        if (ifcEditor != null && binding.sidePanel.visibility == View.VISIBLE && panelKind == PanelKind.EDIT) renderEditPanel()
        if (ifcEditor != null && dockShown) renderDock()
    }

    /** A button of the panel; it does nothing while an edit is running (the bottom button is off then). */
    private fun tool(@StringRes label: Int, look: CadUi.Look = CadUi.Look.NORMAL, block: () -> Unit) =
        CadUi.pill(this, getString(label), look, ButtonGlyphs.of(label)) { if (binding.actionIfcEdit.isEnabled) block() }

    /** One tool of "Edit": its label (and so its drawing and tooltip, see [ButtonGlyphs]), its look, what it does. */
    private class EditTool(@StringRes val label: Int, val look: CadUi.Look = CadUi.Look.NORMAL, val action: () -> Unit)

    /** The tools of "Edit" in their groups; the ones for one element only when an element is selected. */
    private fun editTools(): List<List<EditTool>> {
        val ed = ifcEditor ?: return emptyList()
        val guid = selectedGuid()
        val groups = ArrayList<List<EditTool>>()
        // the same three tools as on the drawing sheet: the numbers are those of the space
        groups += listOf(
            measureTool(R.string.s0184, MeasureMode.DISTANCE),
            measureTool(R.string.s0186, MeasureMode.ANGLE),
            measureTool(R.string.s0188, MeasureMode.AREA),
        )
        groups += listOf(
            EditTool(R.string.ifc_add_storey) { askStorey() },
            EditTool(R.string.ifc_add_wall) { askWall() },
            EditTool(R.string.ifc_add_slab) { askSlab() },
            EditTool(R.string.ifc_add_column) { askColumn() },
            EditTool(R.string.ifc_add_beam) { askBeam() },
            // C14: rooms from the walls, and a line between rooms where there is no wall
            EditTool(R.string.ifc_spaces) { guarded { askSpaces() } },
            EditTool(R.string.ifc_boundary) { askBoundary() },
            // C27: walls of other programs become walls of SikkatuCAD
            EditTool(R.string.ifc_take_over_walls) { guarded { askTakeOver() } },
            // C14.7: the storey once more, above or under
            EditTool(R.string.ifc_duplicate_storey) { guarded { askDuplicateStorey() } },
            // C19: notes beside the model (BCF)
            EditTool(R.string.ifc_notes) { togglePanel(PanelKind.NOTES) },
        )
        // stage C10: ready elements of every section, systems and the check of the networks
        groups += listOfNotNull(
            EditTool(R.string.ifc_palette, CadUi.Look.PRIMARY) { togglePanel(PanelKind.PALETTE) },
            EditTool(R.string.find_title) { showEditPanel(PanelKind.FIND) },
            EditTool(R.string.ifc_systems) { showSystems() },
            EditTool(R.string.ifc_mep_check) { questions.askNetworks() },
            // C16, C17: the check of the model, the openings for runs and their table
            EditTool(R.string.ifc_model_check) { askModelCheck() },
            if (loaded?.mesh?.hasBars == true) EditTool(R.string.barc_tool) { BarChecks(questionsHost).ask() } else null,
            if (loaded?.mesh?.hasBars == true) EditTool(R.string.st_title) { steelSchedule() } else null,
            if (loaded?.mesh?.hasBars == true) EditTool(R.string.site_title) { onSite().ask(selectedGuid()) } else null,
            EditTool(R.string.pour_title) { PourScreen(questionsHost).ask() },
            // runs against what is built, and the model against what a client asks of it (IDS)
            EditTool(R.string.clash_title) { ClashActivity.start(this, session, intent.getStringExtra(EXTRA_TITLE).orEmpty(), intent.data) },
            EditTool(R.string.loads_title) { showBeside("loads") },
            EditTool(R.string.results_title) { showBeside("results") },
            EditTool(R.string.ids_title) { RequirementsActivity.start(this, session, intent.getStringExtra(EXTRA_TITLE).orEmpty(), intent.data) },
            EditTool(R.string.ifc_penetrations) { guarded { askPenetrations() } },
            EditTool(R.string.ifc_penetration_table) { savePenetrationTable() },
            EditTool(R.string.ifc_takeoff) { showTakeoff() },
            EditTool(R.string.cmp_title) { CompareActivity.start(this, session, intent.getStringExtra(EXTRA_TITLE).orEmpty(), intent.data, model = true) },
            EditTool(R.string.ifc_wall_sheets) { askWallSheets() },
            EditTool(R.string.sh_title) { openSheets() },
            EditTool(R.string.sun_title) { questions.askSun(guid?.takeIf { selectedClass == "IfcWindow" }) },
            guid?.let { g -> EditTool(R.string.ifc_network) { showNetwork(g) } },
            // C12.2: a tee into the selected segment of a pipe, duct or cable carrier
            if (guid != null && selectedClass in RUN_SEGMENTS) EditTool(R.string.ifc_split_run) { guarded { startTee(guid) } } else null,
        )
        if (guid != null) {
            groups += listOfNotNull(
                EditTool(R.string.ifc_quick_report) { showQuickReport(guid) },
                if (isOnSheets(guid)) EditTool(R.string.sh_on_sheets) { openSheets(guid) } else null,
                if (selectedClass == "IfcWall") EditTool(R.string.ifc_wall_layers) { guarded { askWallLayers(guid) } } else null,
                if (selectedClass == "IfcWall") EditTool(R.string.ifc_split_wall) { guarded { askSplit(guid) } } else null,
                // C14.5: a slab, a floor and a ceiling by the selected room
                if (selectedClass == "IfcSpace") EditTool(R.string.ifc_room_slab) { guarded { askRoomSlab(guid) } } else null,
                if (selectedClass == "IfcSpace") EditTool(R.string.ifc_room_covering) { guarded { askRoomCovering(guid) } } else null,
                // C15.3, C15.4: the stair measured, fitted
                if (selectedClass == "IfcStair") EditTool(R.string.ifc_stair_measure) { showStairMeasure(guid) } else null,
                if (selectedClass == "IfcStair") EditTool(R.string.ifc_stair_fit) { guarded { askStairFit(guid) } } else null,
                EditTool(R.string.ifc_add_note) { askNote(guid) },
            )
            // what is cast: its sizes and its concrete, each tried before it is made
            if (selectedClass in ConcreteScreen.CAST) {
                groups += listOfNotNull(
                    if (selectedClass in ConcreteScreen.SIZED) EditTool(R.string.cc_sizes) { guarded { ConcreteScreen(questionsHost).askSizes(guid) } } else null,
                    EditTool(R.string.cc_concrete) { guarded { ConcreteScreen(questionsHost).askConcrete(guid) } },
                    if (selectedClass in LayScreen.LAID) EditTool(R.string.lay_title) { guarded { LayScreen(questionsHost).ask(guid) } } else null,
                    if (selectedClass in PourScreen.JOINTED) EditTool(R.string.joint_add) { guarded { startJoint(guid) } } else null,
                )
            }
            // a bar that the program laid: the rule of its element, and whether the program may move it
            barAbout?.takeIf { it.has("laid") }?.let { about ->
                val held = about.optBoolean("frozen")
                val word = if (held) R.string.lay_release else R.string.lay_hold
                groups += listOfNotNull(
                    about.optJSONObject("host")?.optString("guid")?.takeIf { it.isNotEmpty() }?.let { h -> EditTool(R.string.lay_title) { guarded { LayScreen(questionsHost).ask(h) } } },
                    EditTool(word) { guarded { runEdit(getString(word)) { it.edit(guid, "freeze_rebar", JSONObject().put("on", !held)) } } },
                )
            }
            groups += listOf(
                EditTool(R.string.ifc_add_opening) {
                    guarded { if (selectedClass in ConcreteScreen.FLAT) ConcreteScreen(questionsHost).askOpenings(guid) { startHole(guid) } else askOpening(guid, "add_opening", R.string.ifc_add_opening) }
                },
                EditTool(R.string.ifc_add_door) { guarded { askOpening(guid, "add_door", R.string.ifc_add_door) } },
                EditTool(R.string.ifc_add_window) { guarded { askOpening(guid, "add_window", R.string.ifc_add_window) } },
            )
            groups += listOf(
                EditTool(R.string.ifc_slide) { guarded { askSlide(guid) } },
                EditTool(R.string.ifc_resize_opening) { guarded { askResize(guid) } },
                EditTool(R.string.ifc_move_normal) { guarded { askAcross(guid) } },
            )
            groups += listOf(
                EditTool(R.string.ed_move) { guarded { startFingerMove(guid) } },
                EditTool(R.string.ed_rotate) { guarded { startTurn(guid) } },
                EditTool(R.string.ifc_clone) { guarded { startCopy(guid) } },
                EditTool(R.string.ifc_set_name) { guarded { askRename(guid) } },
                EditTool(R.string.ifc_set_prop) { guarded { askProp(guid) } },
                EditTool(R.string.ifc_std_prop) { guarded { askStandardProp(guid) } },
                EditTool(R.string.ifc_retype) { guarded { askRetype(guid) } },
                EditTool(R.string.ifc_assign_storey) { guarded { askStoreyOf(guid) } },
                EditTool(R.string.ed_delete, CadUi.Look.DANGER) {
                    guarded { runEdit(getString(R.string.ed_delete)) { it.edit(guid, "delete") } }
                },
            )
        }
        groups += listOf(
            EditTool(R.string.ed_undo) { runEdit(getString(R.string.ed_undo)) { it.undo() } },
            EditTool(R.string.ed_redo) { runEdit(getString(R.string.ed_redo)) { it.redo() } },
        )
        groups += saveTools(ed)
        return groups
    }

    /** The Save buttons: at the end of "Edit", and in "Files", where a person looks for Save first. */
    private fun saveTools(ed: IfcEditor): List<EditTool> {
        val own = ownModel() != null
        return listOfNotNull(
            if (known != null) EditTool(R.string.save_next, CadUi.Look.PRIMARY) { saveIfcNext(ed) } else null,
            if (own) EditTool(R.string.ifc_save_here, CadUi.Look.PRIMARY) { saveOwn(quiet = false) } else null,
            EditTool(R.string.ifc_save, if (known != null || own) CadUi.Look.NORMAL else CadUi.Look.PRIMARY) { saveIfc(ed) },
        )
    }

    private fun renderEditPanel() {
        val sc = binding.sideContent
        sc.removeAllViews()
        // the choice of the person: the tools here with their labels, or as a strip of icons on the right
        sc.newGroup()
        sc.addView(tool(R.string.ed_dock) { dockTools(true) })
        for (group in editTools()) {
            sc.newGroup()
            for (t in group) sc.addView(tool(t.label, t.look, t.action))
        }
    }

    // ------------------------------------------------------------------ the tools of "Edit" as a strip on the right

    /** The strip (a column of icons in a scroll view on the right edge); made at the first use. */
    private var dock: android.widget.ScrollView? = null
    private var dockColumn: LinearLayout? = null

    private val dockShown: Boolean get() = dock?.visibility == View.VISIBLE

    /**
     * The person's choice ([docked]): the tools of "Edit" as a strip of icons on the right (a long press shows what a
     * button does; "Edit" shows and hides the strip) or in the side panel with their labels. It is kept for next time.
     */
    private fun dockTools(docked: Boolean) {
        EditDockPrefs.set(this, docked)
        if (docked) {
            if (binding.sidePanel.visibility == View.VISIBLE && panelKind == PanelKind.EDIT) hideEditPanel()
            showDock()
        } else {
            hideDock()
            showEditPanel(PanelKind.EDIT)
        }
    }

    private fun showDock() {
        if (ifcEditor == null) return
        val strip = dock ?: makeDock()
        renderDock()
        strip.visibility = View.VISIBLE
        layoutDock()
        if (binding.sidePanel.visibility == View.VISIBLE) layoutEditPanel()
    }

    private fun hideDock() {
        dock?.visibility = View.GONE
        if (binding.sidePanel.visibility == View.VISIBLE) layoutEditPanel()
    }

    private fun makeDock(): android.widget.ScrollView {
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = android.view.Gravity.CENTER_HORIZONTAL
            setPadding(dp(6), dp(8), dp(6), dp(8))
        }
        val strip = android.widget.ScrollView(this).apply {
            setBackgroundResource(R.drawable.bg_side_panel)
            elevation = dp(12).toFloat()
            isVerticalScrollBarEnabled = false
            overScrollMode = View.OVER_SCROLL_NEVER
            visibility = View.GONE
            addView(column)
        }
        val lp = android.widget.FrameLayout.LayoutParams(dp(DOCK_WIDTH_DP), ViewGroup.LayoutParams.WRAP_CONTENT, android.view.Gravity.END or android.view.Gravity.TOP)
        lp.topMargin = dp(58)
        lp.rightMargin = dp(8)
        (binding.root as android.widget.FrameLayout).addView(strip, lp)
        // the strip ends above the bottom bars and the property panel, whatever their height is now
        binding.bottomArea.addOnLayoutChangeListener { _, _, top, _, bottom, _, oldTop, _, oldBottom ->
            if (bottom - top != oldBottom - oldTop) binding.root.post { layoutDock() }
        }
        dock = strip
        dockColumn = column
        return strip
    }

    private fun layoutDock() {
        val strip = dock ?: return
        val lp = strip.layoutParams as android.widget.FrameLayout.LayoutParams
        val bottom = binding.bottomArea.height + dp(8)
        if (lp.bottomMargin != bottom) {
            lp.bottomMargin = bottom
            strip.layoutParams = lp
        }
    }

    /** The icons of the strip: the same tools as the panel, in the same groups, and the way back to the panel. */
    private fun renderDock() {
        val column = dockColumn ?: return
        column.removeAllViews()
        column.addView(dockButton(EditTool(R.string.ed_undock) { dockTools(false) }))
        for (group in editTools()) {
            column.addView(View(this).apply { setBackgroundColor(getColor(R.color.panelTextSecondary)); alpha = 0.35f },
                LinearLayout.LayoutParams(dp(28), dp(1)).apply { topMargin = dp(6); bottomMargin = dp(6) })
            for (t in group) column.addView(dockButton(t))
        }
    }

    private fun dockButton(t: EditTool): View =
        CadUi.iconButton(this, getString(t.label), t.look, ButtonGlyphs.of(t.label)) { if (binding.actionIfcEdit.isEnabled) t.action() }
            .also { it.layoutParams = LinearLayout.LayoutParams(dp(44), dp(44)).apply { topMargin = dp(3); bottomMargin = dp(3) } }

    // ------------------------------------------------------------------ side panels: edit, texts, settings

    private enum class PanelKind { EDIT, TEXTS, SETTINGS, FILES, PALETTE, LOOK, FIND, NOTES }

    private var panelKind = PanelKind.EDIT

    /**
     * The texts of the model and the translations typed or loaded for them (see [TextTranslations]). A viewer that takes
     * this one's place goes on with them ([ViewerMemory]).
     */
    private var texts = TextTranslations()

    private fun togglePanel(kind: PanelKind) {
        if (kind == PanelKind.EDIT && EditDockPrefs.isOn(this) && ifcEditor != null) {
            if (dockShown) hideDock() else showDock()
            return
        }
        if (binding.sidePanel.visibility == View.VISIBLE && panelKind == kind) hideEditPanel() else showEditPanel(kind)
    }

    private fun renderSidePanel() {
        viewerLook.open = panelKind == PanelKind.LOOK
        when (panelKind) {
            PanelKind.EDIT -> {
                binding.sideTitle.setText(R.string.ifc_tools_title)
                renderEditPanel()
            }
            PanelKind.TEXTS -> {
                binding.sideTitle.setText(R.string.ui_translation_panel)
                renderTextsPanel()
            }
            PanelKind.SETTINGS -> {
                binding.sideTitle.setText(R.string.action_settings)
                renderSettingsPanel()
            }
            PanelKind.FILES -> {
                binding.sideTitle.setText(R.string.action_file)
                renderFilesPanel()
            }
            PanelKind.LOOK -> {
                binding.sideTitle.setText(R.string.look_open)
                viewerLook.fill()
            }
            PanelKind.FIND -> {
                binding.sideTitle.setText(R.string.find_title)
                finder.fill()
            }
            PanelKind.PALETTE -> {
                binding.sideTitle.setText(R.string.ifc_palette_title)
                renderPalettePanel()
            }
            PanelKind.NOTES -> {
                binding.sideTitle.setText(R.string.ifc_notes)
                renderNotesPanel()
                readNotes()
            }
        }
    }

    // ------------------------------------------------------------------ files: open another file

    private val openDocument = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) guardLeave { openOther(uri, stored = false) }
    }

    /** The sheets of the model; one of them that the person wants to write into opens as a drawing, in place of the model. */
    private val sheets = registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        r.data?.data?.takeIf { r.resultCode == RESULT_OK }?.let { uri -> guardLeave { openOther(uri, stored = true, name = uri.lastPathSegment) } }
        // an element was touched on a sheet: it is shown in the model
        r.data?.getStringExtra(SheetsActivity.EXTRA_GUID)?.takeIf { r.resultCode == RESULT_OK }?.let(::goTo)
    }

    /** What the sheets of this model show, as they were printed last, and when that was. */
    private var printed: Pair<Long, SheetLinks?>? = null

    /** Whether a sheet of the set shows this element. */
    private fun isOnSheets(guid: String): Boolean {
        val home = SheetsActivity.folderOf(this, intent.getStringExtra(EXTRA_TITLE).orEmpty(), intent.data)
        val now = File(home, SheetLinks.FILE).lastModified()
        if (now == 0L) return false
        return (printed?.takeIf { it.first == now } ?: (now to SheetLinks.read(home)).also { printed = it }).second?.on(guid).orEmpty().isNotEmpty()
    }

    private fun openSheets(guid: String? = null) = sheets.launch(SheetsActivity.intent(this, session, intent.getStringExtra(EXTRA_TITLE).orEmpty(), intent.data, guid))

    /** Open a file or make a new model, save this one, and the files opened lately (the same list as the main screen keeps). */
    private fun renderFilesPanel() {
        val sc = binding.sideContent
        sc.removeAllViews()
        sc.newGroup()
        sc.addView(
            CadUi.pill(this, getString(R.string.ifc_open_file), CadUi.Look.PRIMARY, ButtonGlyphs.of(R.string.ifc_open_file)) {
                openDocument.launch(arrayOf("*/*"))
            }
        )
        sc.addView(CadUi.pill(this, getString(R.string.ifc_new_model), CadUi.Look.NORMAL, ButtonGlyphs.of(R.string.ifc_new_model)) { askNewModel() })
        ifcEditor?.let { ed ->
            sc.newGroup()
            for (t in saveTools(ed)) sc.addView(tool(t.label, t.look, t.action))
        }
        val here = intent.data?.toString()
        val recents = FileLibraryStore(this).getRecentFiles().filter { it.uri != here }.take(MAX_RECENT_ROWS)
        if (recents.isEmpty()) return
        sc.newGroup()
        recents.forEach { ref ->
            sc.addView(
                CadUi.pill(this, ref.name, CadUi.Look.NORMAL, Glyph(R.drawable.ic_history, R.string.tip_open_file)) {
                    guardLeave { openOther(Uri.parse(ref.uri), stored = true, name = ref.name) }
                }
            )
        }
    }

    /**
     * Opens [uri] in place of this model: an IFC in a viewer of its own (this one closes), a drawing on the main screen.
     * [stored]: the file is one of the recent ones, the main screen opens it as it opens them (no new import).
     */
    private fun openOther(uri: Uri, stored: Boolean, name: String? = null) {
        val title = name ?: displayName(uri)
        leaving = true // this viewer is replaced by the user's choice: its session is closed, not kept for a return
        hideEditPanel()
        if (title.substringAfterLast('.', "").equals("ifc", ignoreCase = true)) {
            if (!stored) {
                runCatching { contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION) }
                FileLibraryStore(this).addRecentFile(uri, title)
            }
            ViewerMemory.opened(uri.toString(), title)
            startActivity(
                Intent(this, Viewer3dActivity::class.java)
                    .setData(uri)
                    .putExtra(EXTRA_TITLE, title)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            )
        } else {
            ViewerMemory.closedByUser()
            startActivity(
                MainScreens.toTheOne(Intent(this, MainActivity::class.java))
                    .setAction(Intent.ACTION_VIEW)
                    .setData(uri)
                    .putExtra(MainActivity.EXTRA_OPEN_STORED, stored)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            )
        }
        finish()
    }

    private fun displayName(uri: Uri): String {
        if (uri.scheme == "content") {
            runCatching {
                contentResolver.query(uri, null, null, null, null)?.use { c ->
                    val i = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (c.moveToFirst() && i >= 0) c.getString(i)?.let { return it }
                }
            }
        }
        return uri.lastPathSegment?.substringAfterLast('/') ?: ""
    }

    // ------------------------------------------------------------------ the scale corner

    private fun applyScaleCornerState() {
        val on = ScaleCornerPrefs.isOn(this)
        binding.btnScaleCorner.alpha = if (on) 1f else 0.55f
        binding.scaleCorner.visibility = if (on) View.VISIBLE else View.GONE
    }

    /** The corner stands just above the bars at the bottom, whatever their height. */
    private fun layoutScaleCorner() {
        val lp = binding.scaleCorner.layoutParams as android.widget.FrameLayout.LayoutParams
        val want = binding.bottomArea.height + dp(6)
        if (lp.bottomMargin != want) {
            lp.bottomMargin = want
            binding.scaleCorner.layoutParams = lp
        }
    }

    // ------------------------------------------------------------------ stage C10: the palette, places and routes

    /** The palette of the core in the app's language, read once (see [PaletteModel]). */
    private var palette: List<PaletteCategory> = emptyList()

    private val palettePanel by lazy {
        PalettePanel(
            this,
            onItem = { askPaletteItem(it) },
            onAnyClass = { askAnyClass() },
            onChanged = { if (panelKind == PanelKind.PALETTE) renderPalettePanel() },
            onImport = { importPalette.launch(arrayOf("application/json", "text/plain", "*/*")) },
        )
    }

    /** The storeys of the model (lowest first) and the one new elements go on. */
    private var storeys: List<IfcEditor.Storey> = emptyList()
    private var storeyIndex = 0

    private var tapBar: TapBar? = null

    private fun refreshStoreys(ed: IfcEditor) {
        worker.execute {
            val st = ed.storeys().getOrNull() ?: return@execute
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                storeys = st
                if (storeyIndex >= st.size) storeyIndex = 0
            }
        }
    }

    private fun storeyGuid(): String? = storeys.getOrNull(storeyIndex)?.guid

    /** The world height of the floor of the storey that new elements go on (0 when the model says none). */
    private fun floorZ(): Double = storeys.getOrNull(storeyIndex)?.z ?: 0.0

    private fun storeyText(st: IfcEditor.Storey): String =
        "${st.name.ifBlank { st.guid }} (${AppLanguage.formatNumber(st.z, 2)} ${getString(R.string.scale_unit_m)})"

    private fun renderPalettePanel() {
        val sc = binding.sideContent
        if (palette.isEmpty()) {
            sc.removeAllViews()
            sc.addView(TextView(this).apply {
                text = getString(R.string.ifc_palette_loading)
                setTextColor(getColor(R.color.panelTextSecondary))
            })
            val lang = AppLanguage.current
            worker.execute {
                val got = PaletteModel.load(this, lang)
                runOnUiThread {
                    if (isDestroyed) return@runOnUiThread
                    got.onSuccess {
                        palette = it
                        if (panelKind == PanelKind.PALETTE && binding.sidePanel.visibility == View.VISIBLE) renderPalettePanel()
                    }.onFailure { showBanner(DrawingEditor.message(it)) }
                }
            }
            return
        }
        val st = storeys.getOrNull(storeyIndex)
        val many = storeys.size > 1 && st != null
        palettePanel.render(
            sc, palette,
            if (many) getString(R.string.ifc_storey_pick, storeyText(st!!)) else null,
            if (many) ({ askStoreyChoice() }) else null,
        )
    }

    private fun askStoreyChoice() {
        if (storeys.isEmpty()) return
        chooseOne(R.string.ifc_f_storey, storeys.map { storeyText(it) }, storeyIndex) { which ->
            storeyIndex = which
            renderPalettePanel()
        }
    }

    /** One of a few things by their names, the one that holds now with its mark ([now]; -1: none of them). */
    private fun chooseOne(@StringRes title: Int, names: List<String>, now: Int, then: (Int) -> Unit) {
        AlertDialog.Builder(this)
            .setTitle(title)
            .setSingleChoiceItems(CadUi.dialogChoices(this, names), now) { dialog, which ->
                dialog.dismiss()
                if (which != now) then(which)
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** A choice of the form [key]: what the core takes ([values]) and the words a person reads for it, the first one chosen. */
    private fun choice(key: String, @StringRes label: Int, values: List<Pair<String, Int>>, initial: String = values[0].first) =
        FormField(key, getString(label), FormField.Kind.CHOICE, initial, values.map { it.first }, values.map { getString(it.second) })

    /** The form of a ready element; then a tap places it, taps draw its route, or the form's points make it. */
    private fun askPaletteItem(item: PaletteItem) {
        val fields = PaletteModel.formFields(item).toMutableList()
        val from = selectedGuid()
        if (item.isRun && from != null) {
            fields.add(FormField("from_selected", getString(R.string.ifc_route_from), FormField.Kind.FLAG, "true"))
        }
        val wallSelected = from != null && selectedClass?.startsWith("IfcWall") == true
        // C12.12: a run along the selected wall keeps off its face; C12.13: an element on the selected wall, under the
        // selected slab or on top of the selected element
        if (item.isRun && wallSelected) {
            fields.add(FormField("along_wall", getString(R.string.ifc_route_along_wall), FormField.Kind.FLAG, "false"))
        }
        if (item.isPoint && from != null && item.mount.isNotEmpty() && item.mount != "floor") {
            fields.add(FormField("on_selected", getString(R.string.ifc_mount_on_selected), FormField.Kind.FLAG, "true"))
        }
        val byTap = item.isPoint || item.isRun || item.isEmbed
        askIfc(item.label, fields, getString(if (byTap) R.string.ifc_place else R.string.ed_add)) { form ->
            val fromSelected = form.optBoolean("from_selected", false)
            val alongWall = form.optBoolean("along_wall", false)
            val onSelected = form.optBoolean("on_selected", false)
            form.remove("from_selected")
            form.remove("along_wall")
            form.remove("on_selected")
            val p = PaletteModel.params(item, form)
            storeyGuid()?.let { p.put("storey", it) }
            if (alongWall && from != null) p.put("wall", from)
            if (onSelected && from != null) p.put("host", from)
            when {
                item.isPoint -> startPlacing(item.label, "add_preset", p, p.optDouble("elevation", item.elevation), item)
                item.isRun -> startRoute(item, p, if (fromSelected) from else null)
                item.isEmbed -> startEmbed(item, p)
                else -> runEdit(item.label) { it.edit(null, "add_preset", p) }
            }
        }
    }

    private fun showTapBar(buttons: List<TapBar.Button>) {
        val bar = tapBar ?: TapBar(this, binding.root as android.widget.FrameLayout).also { tapBar = it }
        bar.show(buttons, binding.bottomArea.height + dp(12))
    }

    private fun stopTaps() {
        binding.glView.stopPoints()
        if (asksForPart) binding.glView.askSurface(done = null)
        asksForPart = false
        asksForNote = false
        asksForEnd = null
        binding.glView.throughPins = false
        tapBar?.hide()
        binding.bannerText.visibility = View.GONE
    }

    // ------------------------------------------------------------------ placing an element, drawing a run: the ghost

    /**
     * An element being placed or a run being drawn, before anything is in the model. [z] is the height of the plane the
     * finger works on (world metres: the floor of the storey and the height above it), [cursor] the point the ghost
     * stands at (world x, y), [drag] the shift of the finger that is down. A run has its [points] (world x, y).
     */
    private class Laying(
        val label: String,
        val action: String,
        val params: JSONObject,
        var z: Double,
        val size: DoubleArray,
        val run: PaletteItem?,
        val fromGuid: String?,
    ) {
        val cursor = DoubleArray(2)
        val drag = DoubleArray(2)
        var deg = params.optDouble("rotation", 0.0).takeIf { it.isFinite() } ?: 0.0
        val points = ArrayList<DoubleArray>()
        /** Where a run from an element starts (the middle of that element, world x, y), drawn up to the first corner. */
        var start: DoubleArray? = null
        /** C12.8: the direction that won under the finger last time (kept when a new one is hardly better). */
        var prevDir: Int? = null
        /** C12.7: how many corners each tap added (a step back takes the whole tap away). */
        val taps = ArrayList<Int>()
        /** The port a run starts from (C12.9). */
        var fromPort: String? = null
        /** C12.4: what the core said of the run so far (`dry_run`): null while it is being asked or when it is fine. */
        var check: String? = null
        var checkMs: Long = -1
        var checkSeq = 0
    }

    /**
     * C12.8: the next corner of a run snapped to a direction the system has (straight on, a bend of the palette left or
     * right). One function of the core (`run_directions`) decides, the same the tests check; here the "ray" is the
     * vertical through the finger on the plan.
     */
    private fun snapRun(s: Laying, x: Double, y: Double): DoubleArray {
        val corners = ArrayList<DoubleArray>()
        s.start?.let { corners.add(it) }
        corners.addAll(s.points)
        val last = corners.lastOrNull() ?: return doubleArrayOf(x, y)
        val before = corners.getOrNull(corners.size - 2)
        val req = JSONObject().put("op", "run_directions")
            .put("from", JSONArray().put(last[0]).put(last[1]).put(s.z))
            .put("ray", JSONObject().put("origin", JSONArray().put(x).put(y).put(s.z + 50.0)).put("dir", JSONArray().put(0.0).put(0.0).put(-1.0)))
            .put("min_length", 0.1)
            .put("px_per_degree", 10.0)
        s.run?.systemType?.takeIf { it.isNotEmpty() }?.let { req.put("system", it) }
        if (before != null) req.put("dir", JSONArray().put(last[0] - before[0]).put(last[1] - before[1]).put(0.0))
        s.prevDir?.let { req.put("prev", it) }
        return runCatching {
            val d = ApiReply.data(CadBridge.api(req.toString(), false))
            val w = d.optInt("winner", -1)
            val c = d.optJSONArray("candidates")?.optJSONObject(w) ?: return doubleArrayOf(x, y)
            val dir = c.optJSONArray("dir") ?: return doubleArrayOf(x, y)
            // a riser is not drawn on the plan: the corner stays where the finger is
            if (kotlin.math.abs(dir.optDouble(2)) > 0.5) return doubleArrayOf(x, y)
            s.prevDir = w
            val pt = c.getJSONArray("point")
            doubleArrayOf(pt.getDouble(0), pt.getDouble(1))
        }.getOrDefault(doubleArrayOf(x, y))
    }

    /**
     * C12.4: the run so far as the core would write it (`dry_run`), after each new corner: a corner after which the core
     * refuses (a bend the system has not, a piece too short) is named with the reason; the time of the answer is shown,
     * so that it can be read on the tablet.
     */
    private fun checkRun(s: Laying) {
        val ed = ifcEditor ?: return
        val need = if (s.fromGuid != null || s.fromPort != null) 1 else 2
        if (s.points.size < need) return
        val path = JSONArray()
        s.points.forEach { path.put(JSONArray().put(it[0]).put(it[1])) }
        val q = JSONObject(s.params.toString()).put("path", path).put("snap", 0.3)
        s.fromGuid?.let { q.put("from_element", it) }
        s.fromPort?.let { q.put("from", it) }
        val seq = ++s.checkSeq
        worker.execute {
            val t0 = android.os.SystemClock.elapsedRealtime()
            val got = ed.tryEdit(null, "add_run", q)
            val ms = android.os.SystemClock.elapsedRealtime() - t0
            runOnUiThread {
                if (isDestroyed || laying !== s || seq != s.checkSeq) return@runOnUiThread
                s.checkMs = ms
                s.check = got.exceptionOrNull()?.let { DrawingEditor.message(it) }
                showLaying(s)
            }
        }
    }

    /** C12.7: the next corner `len` metres from the last one, in the direction the cursor shows. */
    private fun cursorAtLength(s: Laying, len: Double) {
        val corners = ArrayList<DoubleArray>()
        s.start?.let { corners.add(it) }
        corners.addAll(s.points)
        val last = corners.lastOrNull() ?: return
        var dx = s.cursor[0] - last[0]
        var dy = s.cursor[1] - last[1]
        val l = hypot(dx, dy)
        if (l < 1e-9) {
            val before = corners.getOrNull(corners.size - 2) ?: return
            dx = last[0] - before[0]
            dy = last[1] - before[1]
        }
        val k = hypot(dx, dy).takeIf { it > 1e-9 } ?: return
        s.cursor[0] = last[0] + dx / k * len
        s.cursor[1] = last[1] + dy / k * len
    }

    private var laying: Laying? = null

    /** The size of an element being placed: the size typed into its form, the size of its preset, or a box of 0.4 m. */
    private fun sizeOf(p: JSONObject, item: PaletteItem?): DoubleArray {
        fun three(a: JSONArray?): DoubleArray? =
            a?.takeIf { it.length() == 3 }?.let { DoubleArray(3) { i -> it.optDouble(i) } }?.takeIf { v -> v.all { it.isFinite() && it > 0.0 } }
        three(p.optJSONArray("size"))?.let { return it }
        three(p.optJSONObject("shape")?.optJSONObject("box")?.optJSONArray("size"))?.let { return it }
        item?.fields?.firstOrNull { it.key == "size" }?.default
            ?.split(',')?.mapNotNull { it.trim().toDoubleOrNull() }?.takeIf { it.size == 3 && it.all { v -> v > 0.0 } }
            ?.let { return it.toDoubleArray() }
        return doubleArrayOf(0.4, 0.4, 0.4)
    }

    /**
     * Place an element: [action] (`add_preset` or `add_element`) with [p]. A box of the element's size (the ghost)
     * stands on the plane at [elevation] above the floor of the storey; one finger carries it, a tap puts it at the
     * tapped point, X, Y, Z and the turn can be typed. "Place" puts the element there.
     */
    private fun startPlacing(label: String, action: String, p: JSONObject, elevation: Double, item: PaletteItem? = null) {
        val l = loaded ?: return
        stopMeasure()
        endLive()
        endLaying()
        hidePortMarkers()
        hideEditPanel()
        val s = Laying(label, action, JSONObject(p.toString()), floorZ() + elevation, sizeOf(p, item), null, null)
        laying = s
        val c = l.mesh.centre
        val selected = l.mesh.element(selectedId)
        if (selected != null) {
            // next to what is selected, so the ghost is in sight at once
            s.cursor[0] = 0.5 * (selected.lo[0] + selected.hi[0]) + c[0] + s.size[0] + 0.3
            s.cursor[1] = 0.5 * (selected.lo[1] + selected.hi[1]) + c[1]
        } else {
            binding.glView.cameraWorld(c) { v -> if (laying === s) { s.cursor[0] = v.target[0]; s.cursor[1] = v.target[1]; showLaying(s) } }
        }
        val turn = { d: Double ->
            s.deg = ((s.deg + d) % 360.0 * 10.0).roundToLong() / 10.0
            livePanel?.setValue("deg", s.deg)
            showLaying(s)
        }
        livePanel().show(
            label, getString(R.string.live_place_hint),
            listOf(
                LivePanel.Field("x", getString(R.string.live_x), s.cursor[0]),
                LivePanel.Field("y", getString(R.string.live_y), s.cursor[1]),
                LivePanel.Field("z", getString(R.string.live_z), s.z),
                LivePanel.Field("deg", getString(R.string.live_deg), s.deg, decimals = 1),
            ),
            listOf(LivePanel.Step("\u221290\u00b0") { turn(-90.0) }, LivePanel.Step("+90\u00b0") { turn(90.0) }),
            getString(R.string.ifc_place), getString(R.string.s0134), liveBottom(), liveEnd(),
            onTyped = { key, v ->
                if (v != null) {
                    when (key) {
                        "x" -> s.cursor[0] = v
                        "y" -> s.cursor[1] = v
                        "z" -> s.z = v
                        "deg" -> s.deg = v
                    }
                    showLaying(s)
                }
            },
            onApply = {
                val q = JSONObject(s.params.toString())
                    .put("at", JSONArray().put(s.cursor[0]).put(s.cursor[1]))
                    .put("elevation", s.z - floorZ())
                    .put("rotation", s.deg)
                endLaying()
                runEdit(label) { it.edit(null, action, q) }
            },
            onCancel = { endLaying() },
        )
        carryLaying(s)
        showLaying(s)
    }

    /**
     * Draw a run: a tap is a corner at the height of the run, one finger moves the next corner (the ghost of the next
     * piece follows it), X, Y of it can be typed and added; "Done" lays the run out in the core (bends at the corners,
     * ports, connections). It starts at a free port of [fromGuid] when given, and an end that comes within 0.3 m of a
     * free port of the same kind is joined to it.
     */
    private fun startRoute(item: PaletteItem, p: JSONObject, fromGuid: String?, fromPort: String? = null, startAt: DoubleArray? = null) {
        val l = loaded ?: return
        stopMeasure()
        endLive()
        endLaying()
        hideEditPanel()
        hidePortMarkers()
        val c = l.mesh.centre
        val s = Laying(item.label, "add_run", JSONObject(p.toString()), floorZ() + p.optDouble("elevation", item.elevation), DoubleArray(3), item, fromGuid)
        s.fromPort = fromPort
        laying = s
        val from = fromGuid?.let { g -> l.mesh.idOf(g) }?.let { l.mesh.element(it) }
        if (startAt != null) {
            // C12.9: from a free port, straight on in its direction
            s.start = doubleArrayOf(startAt[0], startAt[1])
            s.cursor[0] = startAt[0] + 1.0 * startAt.getOrElse(3) { 1.0 }
            s.cursor[1] = startAt[1] + 1.0 * startAt.getOrElse(4) { 0.0 }
        } else if (from != null) {
            s.start = doubleArrayOf(0.5 * (from.lo[0] + from.hi[0]) + c[0], 0.5 * (from.lo[1] + from.hi[1]) + c[1])
            s.cursor[0] = s.start!![0] + 1.0
            s.cursor[1] = s.start!![1]
        } else {
            binding.glView.cameraWorld(c) { v -> if (laying === s) { s.cursor[0] = v.target[0]; s.cursor[1] = v.target[1]; showLaying(s) } }
        }
        val addCursor = {
            s.points.add(doubleArrayOf(s.cursor[0], s.cursor[1]))
            s.taps.add(1)
            showLaying(s)
            checkRun(s)
        }
        livePanel().show(
            item.label, getString(R.string.live_route_hint),
            listOf(
                LivePanel.Field("x", getString(R.string.live_x), s.cursor[0]),
                LivePanel.Field("y", getString(R.string.live_y), s.cursor[1]),
                LivePanel.Field("len", getString(R.string.live_route_len), 0.0),
            ),
            listOf(
                LivePanel.Step(getString(R.string.live_route_add)) { addCursor() },
                LivePanel.Step(getString(R.string.ifc_route_undo)) {
                    // C12.7: a step back takes away all that the last tap added
                    val n = if (s.taps.isNotEmpty()) s.taps.removeAt(s.taps.size - 1) else 1
                    repeat(n) { if (s.points.isNotEmpty()) s.points.removeAt(s.points.size - 1) }
                    s.prevDir = null
                    s.check = null
                    showLaying(s)
                    checkRun(s)
                },
            ) + if (fromGuid != null || fromPort != null) listOf(LivePanel.Step(getString(R.string.way_find), R.string.way_find) { findWay(s) }) else emptyList(),
            getString(R.string.ifc_route_done), getString(R.string.s0134), liveBottom(), liveEnd(),
            onTyped = { key, v ->
                if (v != null) {
                    when (key) {
                        "x" -> s.cursor[0] = v
                        "y" -> s.cursor[1] = v
                        // the length typed wins over the touch
                        else -> if (v > 0.0) cursorAtLength(s, v)
                    }
                    showLaying(s)
                }
            },
            onApply = {
                if (s.points.size < (if (fromGuid != null || fromPort != null) 1 else 2)) {
                    showBanner(getString(R.string.ifc_points_needed))
                } else {
                    val path = JSONArray()
                    s.points.forEach { path.put(JSONArray().put(it[0]).put(it[1])) }
                    val q = JSONObject(s.params.toString()).put("path", path).put("snap", 0.3)
                    fromGuid?.let { q.put("from_element", it) }
                    fromPort?.let { q.put("from", it) }
                    endLaying()
                    runEdit(item.label) { it.edit(null, "add_run", q) }
                }
            },
            onCancel = { endLaying() },
        )
        carryLaying(s)
        showLaying(s)
    }

    /** One finger moves the ghost (or the next corner of a run); a tap puts it there, and for a run adds the corner. */
    private fun carryLaying(s: Laying) {
        val c = loaded?.mesh?.centre ?: return
        binding.glView.startMove(object : GlSceneView.MoveListener {
            override fun planeZ(): Double = s.z - c[2]

            override fun centreXY(): DoubleArray = doubleArrayOf(s.cursor[0] - c[0], s.cursor[1] - c[1])

            override fun onMoveProgress(dx: Double, dy: Double) {
                if (laying !== s) return
                livePanel?.stopTyping()
                s.drag[0] = dx
                s.drag[1] = dy
                showLaying(s)
            }

            override fun onMoveBy(dx: Double, dy: Double) {
                if (laying !== s) return
                livePanel?.stopTyping()
                s.drag[0] = 0.0
                s.drag[1] = 0.0
                s.cursor[0] += dx
                s.cursor[1] += dy
                showLaying(s)
            }

            override fun onPlaneTap(x: Double, y: Double): Boolean {
                if (laying !== s || s.run == null) return false
                livePanel?.stopTyping()
                val q = snapRun(s, x + c[0], y + c[1])
                s.cursor[0] = q[0]
                s.cursor[1] = q[1]
                s.points.add(doubleArrayOf(s.cursor[0], s.cursor[1]))
                s.taps.add(1)
                showLaying(s)
                checkRun(s)
                return true
            }
        })
    }

    /** The ghost (the box, or the pieces of the run and the next one) and the numbers of the card. */
    private fun showLaying(s: Laying) {
        val l = loaded ?: return
        val p = livePanel ?: return
        val c = l.mesh.centre
        val x = s.cursor[0] + s.drag[0]
        val y = s.cursor[1] + s.drag[1]
        p.setValue("x", x)
        p.setValue("y", y)
        val shapes = PreviewShapes()
        val zr = s.z - c[2]
        if (s.run == null) {
            p.setValue("z", s.z)
            shapes.box(x - c[0], y - c[1], zr, s.size[0], s.size[1], s.size[2], s.deg)
            p.setInfo(getString(R.string.live_place_info, LivePanel.format(s.size[0], 2), LivePanel.format(s.size[1], 2), LivePanel.format(s.size[2], 2)))
        } else {
            val w = s.params.optDouble("width", s.params.optDouble("diameter", 0.05)).takeIf { it.isFinite() } ?: 0.05
            val h = s.params.optDouble("height", s.params.optDouble("diameter", 0.05)).takeIf { it.isFinite() } ?: 0.05
            val corners = ArrayList<DoubleArray>()
            s.start?.let { corners.add(it) }
            corners.addAll(s.points)
            fun rel(q: DoubleArray) = doubleArrayOf(q[0] - c[0], q[1] - c[1], zr)
            for ((a, b) in corners.zipWithNext()) shapes.piece(rel(a), rel(b), w, h)
            val next = if (s.drag[0] != 0.0 || s.drag[1] != 0.0) snapRun(s, x, y) else doubleArrayOf(x, y)
            corners.lastOrNull()?.let { last -> shapes.piece(rel(last), rel(next), w * 0.6, h * 0.6) }
            shapes.mark(x - c[0], y - c[1], zr, 0.25)
            val total = (corners + listOf(next)).zipWithNext { a, b -> hypot(b[0] - a[0], b[1] - a[1]) }.sum()
            val piece = corners.lastOrNull()?.let { hypot(x - it[0], y - it[1]) } ?: 0.0
            val info = getString(R.string.live_route_info, s.points.size, LivePanel.format(piece, 2), LivePanel.format(total, 2))
            // C12.4: the last corner the core would not lay, with its reason, and how long the core took
            val check = s.check?.let { "\n\u26A0 $it" }.orEmpty()
            val ms = if (s.checkMs >= 0) "  (${s.checkMs} ms)" else ""
            p.setInfo(info + ms + check)
            s.check?.let { shapes.mark(x - c[0], y - c[1], zr, 0.4) }
        }
        binding.glView.setPreview(shapes)
    }

    /** Ends a placing or a run being drawn, writing nothing: the ghost and the card go. */
    private fun endLaying() {
        if (asksForNote || asksForPart || asksForEnd != null) stopTaps()
        questions.endWay()
        if (laying == null) return
        laying = null
        binding.glView.stopMove()
        binding.glView.setPreview(null)
        livePanel?.hide()
        binding.bannerText.visibility = View.GONE
    }

    /**
     * A tee into the selected segment (`split_run`): a tap on the segment says where; "Numbers" takes the distance from
     * the start of the segment. The segment is cut in two and the tee gets a free port for the branch, which a new run
     * can start from ("Start from the selected element" with the tee selected).
     */
    private fun startTee(guid: String) {
        val l = loaded ?: return
        val element = l.mesh.element(selectedId) ?: return
        val label = getString(R.string.ifc_split_run)
        stopMeasure()
        endLive()
        endLaying()
        hideEditPanel()
        showBanner(getString(R.string.ifc_tee_tap))
        val c = l.mesh.centre
        val z = 0.5 * (element.lo[2] + element.hi[2])
        binding.glView.startPoints(z) { x, y ->
            val at = JSONArray().put(x + c[0]).put(y + c[1]).put(z + c[2])
            stopTaps()
            runEdit(label) { it.edit(guid, "split_run", JSONObject().put("at", at)) }
        }
        showTapBar(
            listOf(
                TapBar.Button(R.string.s0134, CadUi.Look.DANGER) { stopTaps() },
                TapBar.Button(R.string.ed_move_numbers, CadUi.Look.PRIMARY) {
                    stopTaps()
                    askIfc(label, listOf(num("along", R.string.ifc_f_along_run, "0.5"))) { q ->
                        runEdit(label) { it.edit(guid, "split_run", q) }
                    }
                },
            )
        )
    }

    /** An opening in a slab: its middle is where the finger touches the top of it, or two numbers. */
    private fun startHole(guid: String) {
        val l = loaded ?: return
        val element = l.mesh.element(selectedId) ?: return
        stopMeasure()
        endLive()
        endLaying()
        hideEditPanel()
        showBanner(getString(R.string.cc_tap_place))
        val c = l.mesh.centre
        val middle = DoubleArray(2) { 0.5 * (element.lo[it] + element.hi[it]) + c[it] }
        binding.glView.startPoints(element.hi[2].toDouble()) { x, y ->
            stopTaps()
            ConcreteScreen(questionsHost).askOpening(guid, x + c[0], y + c[1])
        }
        showTapBar(
            listOf(
                TapBar.Button(R.string.s0134, CadUi.Look.DANGER) { stopTaps() },
                TapBar.Button(R.string.ed_move_numbers, CadUi.Look.PRIMARY) {
                    stopTaps()
                    ConcreteScreen(questionsHost).askOpening(guid, middle[0], middle[1])
                },
            )
        )
    }

    /** The next touch says where in the concrete a part goes. */
    private var asksForPart = false

    /** A plate or a bolt of the palette: the finger touches the face of the concrete that it is cast into. */
    private fun startEmbed(item: PaletteItem, p: JSONObject) {
        val l = loaded ?: return
        stopMeasure()
        endLive()
        endLaying()
        hideEditPanel()
        questionsHost.read("find", { put("selector", EmbedScreen.CONCRETE).put("limit", l.mesh.ids.size.coerceAtLeast(1)).put("max_reply_bytes", 0) }) { r ->
            if (loaded !== l) return@read
            val guids = VersionChanges.objects(r.optJSONArray("items")).mapTo(HashSet()) { it.optString("guid") }
            val concrete = HashSet<Int>()
            l.mesh.ids.forEachIndexed { i, g -> if (g in guids) concrete += i }
            asksForPart = true
            showBanner(getString(R.string.embed_tap))
            showTapBar(listOf(TapBar.Button(R.string.s0134, CadUi.Look.DANGER) { stopTaps() }))
            binding.glView.askSurface({ it in concrete }) { s ->
                val guid = s?.let { l.mesh.guidOf(it.element) }
                when {
                    loaded !== l -> stopTaps()
                    s == null || guid == null -> showBanner(getString(R.string.embed_no_concrete))
                    else -> {
                        val c = l.mesh.centre
                        EmbedScreen(questionsHost).attempt(item.label, p, guid, DoubleArray(3) { s.point[it] + c[it] }, s.normal, { stopTaps() }) { startEmbed(item, p) }
                    }
                }
            }
        }
    }

    /** A construction joint through the selected element: where the finger touches it, or two numbers. */
    private fun startJoint(guid: String) {
        val l = loaded ?: return
        val element = l.mesh.element(selectedId) ?: return
        val flat = selectedClass in PourScreen.FLAT
        stopMeasure()
        endLive()
        endLaying()
        hideEditPanel()
        showBanner(getString(R.string.joint_tap))
        val c = l.mesh.centre
        val middle = DoubleArray(2) { 0.5 * (element.lo[it] + element.hi[it]) + c[it] }
        fun ask(x: Double, y: Double) {
            stopTaps()
            PourScreen(questionsHost).askJoint(guid, x, y, flat)
        }
        binding.glView.startPoints(element.hi[2].toDouble()) { x, y -> ask(x + c[0], y + c[1]) }
        showTapBar(
            listOf(
                TapBar.Button(R.string.s0134, CadUi.Look.DANGER) { stopTaps() },
                TapBar.Button(R.string.ed_move_numbers, CadUi.Look.PRIMARY) { ask(middle[0], middle[1]) },
            )
        )
    }

    /** Any element class of IFC: the list of the core (`classes`), then a box of it placed with a tap. */
    private fun askAnyClass() {
        worker.execute {
            val got = runCatching { ApiReply.data(CadBridge.api(JSONObject().put("op", "classes").toString(), false)) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { showClassPicker(it) }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    private fun showClassPicker(data: JSONObject) {
        val arr = data.optJSONArray("classes") ?: JSONArray()
        val types = LinkedHashMap<String, List<String>>()
        for (i in 0 until arr.length()) {
            val o = arr.getJSONObject(i)
            val pts = o.optJSONArray("predefined_types") ?: JSONArray()
            types[o.optString("class")] = List(pts.length()) { pts.optString(it) }
        }
        val names = types.keys.toList()
        val dc = CadUi.dialogContext(this)
        val adapter = CadUi.DarkList(dc, names, android.R.layout.simple_list_item_1)
        val box = LinearLayout(dc)
        box.orientation = LinearLayout.VERTICAL
        box.setPadding(dp(16), dp(8), dp(16), 0)
        val search = EditText(dc)
        search.hint = getString(R.string.ifc_classes_search)
        search.isSingleLine = true
        CadUi.styleInput(search)
        box.addView(search)
        val list = ListView(dc)
        list.adapter = adapter
        box.addView(list, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(360)))
        search.addTextChangedListener { text ->
            val q = text?.toString()?.trim().orEmpty()
            adapter.clear()
            adapter.addAll(names.filter { q.isEmpty() || it.contains(q, ignoreCase = true) })
        }
        val dialog = AlertDialog.Builder(this)
            .setTitle(R.string.ifc_all_classes)
            .setView(box)
            .setNegativeButton(R.string.s0134, null)
            .create()
        list.setOnItemClickListener { _, _, pos, _ ->
            val cls = adapter.getItem(pos)?.toString() ?: return@setOnItemClickListener
            dialog.dismiss()
            askClassForm(cls, types[cls].orEmpty())
        }
        dialog.show()
    }

    private fun askClassForm(cls: String, predefined: List<String>) {
        val fields = ArrayList<FormField>()
        if (predefined.isNotEmpty()) {
            fields.add(FormField("predefined_type", getString(R.string.ifc_f_predefined), FormField.Kind.CHOICE, "", listOf("") + predefined))
            fields.add(txt("object_type", R.string.ifc_f_object_type, ""))
        }
        fields.add(FormField("size", getString(R.string.ifc_f_size), FormField.Kind.POINT3, "1, 1, 1"))
        fields.add(num("elevation", R.string.ifc_f_above_floor, "0"))
        fields.add(num("rotation", R.string.ed_deg, "0"))
        fields.add(txt("name", R.string.ed_f_name, cls.removePrefix("Ifc")))
        askIfc(cls, fields, getString(R.string.ifc_place)) { form ->
            val p = JSONObject().put("class", cls)
            form.optString("predefined_type").takeIf { it.isNotEmpty() }?.let { p.put("predefined_type", it) }
            form.optString("object_type").takeIf { it.isNotBlank() }?.let { p.put("object_type", it) }
            form.optString("name").takeIf { it.isNotBlank() }?.let { p.put("name", it) }
            if (form.has("rotation")) p.put("rotation", form.getDouble("rotation"))
            val elevation = form.optDouble("elevation", 0.0)
            p.put("elevation", elevation)
            p.put("shape", JSONObject().put("box", JSONObject().put("size", form.optJSONArray("size") ?: JSONArray().put(1).put(1).put(1))))
            storeyGuid()?.let { p.put("storey", it) }
            startPlacing(cls, "add_element", p, elevation)
        }
    }

    // ------------------------------------------------------------------ stage C10: systems, networks, the check

    /** The elements named by [guids] light up (the rest stays); "whole model" takes it off. */
    private fun lightUp(guids: List<String>, message: String) {
        if (guids.isEmpty()) {
            showBanner(message)
            return
        }
        viewFilter = ViewFilter(highlight = guids)
        viewerLook.reveal(guids)
        setControlsEnabled(false)
        worker.execute {
            val fresh = Viewer3dLoader.load(session, viewFilter, viewerLook.request)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                fresh.onSuccess {
                    applyEdited(it)
                    showBanner(message)
                }.onFailure {
                    setControlsEnabled(true)
                    showBanner(DrawingEditor.message(it))
                }
            }
        }
    }

    private fun guidsOf(arr: JSONArray?, key: String? = null): List<String> {
        if (arr == null) return emptyList()
        return List(arr.length()) { i -> if (key == null) arr.optString(i) else arr.optJSONObject(i)?.optString(key).orEmpty() }
            .filter { it.isNotEmpty() }
    }

    /** Everything connected to the element, lit up; the banner says how much and how many ends are open. */
    private fun showNetwork(guid: String) {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = ed.read("trace") { put("guid", guid) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { t ->
                    val members = guidsOf(t.optJSONArray("elements"), "guid")
                    val open = t.optJSONArray("open_ports")?.length() ?: 0
                    lightUp(members, getString(R.string.ifc_network_shown, members.size, open))
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** C16 `model_check`: the findings in a list; a tap lights up the elements of one. */
    /** C16 with C14: the free space in front of doors (or the wheelchair size) is asked first. */
    private fun askModelCheck() = askIfc(
        getString(R.string.ifc_model_check),
        listOf(
            num("door_approach", R.string.ifc_f_door_approach, "0.9"),
            FormField("wheelchair", getString(R.string.ifc_f_wheelchair), FormField.Kind.FLAG, "false"),
        ),
        getString(R.string.ed_apply)
    ) { p -> runModelCheck(p) }

    private fun runModelCheck(options: JSONObject = JSONObject()) {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = ed.read("model_check") {
                if (options.has("door_approach")) put("door_approach", options.optDouble("door_approach"))
                put("wheelchair", options.optBoolean("wheelchair", false))
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { c ->
                    val arr = c.optJSONArray("findings") ?: JSONArray()
                    val rows = List(arr.length()) { arr.getJSONObject(it) }
                    if (rows.isEmpty()) {
                        showBanner(getString(R.string.ifc_model_check_clean))
                        return@onSuccess
                    }
                    val title = getString(R.string.ifc_model_check_result, c.optInt("errors"), c.optInt("warnings"), c.optInt("info"))
                    val labels = rows.map { f ->
                        val mark = when (f.optString("severity")) { "error" -> "\u2716"; "warning" -> "\u26A0"; else -> "\u2139" }
                        // the reinforcement has numbers and places of its own: the sentence is made of them
                        val bars = if (f.has("hosts")) BarFindings.finding(f) { id, a -> getString(id, *a) }.let { listOf(it.place, it.text).filter { t -> t.isNotEmpty() }.joinToString(". ") } else null
                        "$mark ${bars ?: CoreMessages.finding(f.optString("msg"), AppLanguage.current)}"
                    }
                    AlertDialog.Builder(this)
                        .setTitle(title)
                        .setAdapter(CadUi.dialogItems(this, labels)) { _, which ->
                            val f = rows[which]
                            lightUp(guidsOf(f.optJSONArray("guids")), labels[which])
                        }
                        .setNegativeButton(R.string.s0134, null)
                        .show()
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** C17.2: openings for every run that passes a wall or a slab without one. */
    private fun askPenetrations() {
        val shapes = listOf(getString(R.string.ifc_penetration_shape_auto), getString(R.string.ifc_penetration_shape_rect))
        askIfc(
            getString(R.string.ifc_penetrations),
            listOf(
                // empty: the gap of each system in the palette
                FormField("clearance", getString(R.string.ifc_f_clearance), FormField.Kind.TEXT, ""),
                FormField("shape", getString(R.string.ifc_f_penetration_shape), FormField.Kind.CHOICE, shapes[0], shapes),
                FormField("merge", getString(R.string.ifc_f_penetration_merge), FormField.Kind.FLAG, "false"),
                // "2d": closer than twice the larger of the two
                FormField("merge_gap", getString(R.string.ifc_f_merge_gap), FormField.Kind.TEXT, "2d"),
            ),
            getString(R.string.ed_add),
        ) { p ->
            p.put("shape", if (p.optString("shape") == shapes[1]) "rect" else "auto")
            val gap = p.optString("clearance").trim().replace(',', '.')
            if (gap.isEmpty()) p.remove("clearance") else gap.toDoubleOrNull()?.let { p.put("clearance", it) } ?: p.remove("clearance")
            val mg = p.optString("merge_gap").trim().replace(',', '.')
            when {
                !p.optBoolean("merge", false) || mg.isEmpty() -> p.remove("merge_gap")
                mg.equals("2d", ignoreCase = true) -> p.put("merge_gap", "2d")
                else -> mg.toDoubleOrNull()?.let { p.put("merge_gap", it) } ?: p.remove("merge_gap")
            }
            runEdit(getString(R.string.ifc_penetrations)) { it.edit(null, "add_penetrations", p) }
        }
    }

    /** C17.4: the openings as a table (CSV) in a file the person picks. */
    private fun savePenetrationTable() {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = ed.read("penetration_table") { put("format", "csv") }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { t ->
                    val n = t.optInt("total")
                    if (n == 0) {
                        showBanner(getString(R.string.ifc_penetration_table_empty, t.optInt("without_opening")))
                        return@onSuccess
                    }
                    export(t.optString("text"), "csv") { askWhere(it, "_openings.csv") }
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /**
     * The bill of quantities of the model or of one [storey]: a tap on a line lights up its elements, the first line
     * changes the waste, "Save as table" makes a file of it.
     */
    private fun showTakeoff(storey: IfcEditor.Storey? = null) {
        val ed = ifcEditor ?: return
        val waste = JSONObject(TakeoffPrefs.waste(this))
        showBanner(getString(R.string.takeoff_busy))
        worker.execute {
            val got = ed.read("takeoff") {
                put("elements", true)
                put("max_reply_bytes", 0)
                put("waste", waste)
                storey?.let { put("storey", it.guid) }
            }.mapCatching { r ->
                Takeoff(r, { id, args -> getString(id, *args) }) { kind -> SYSTEM_TYPES.firstOrNull { it.first == kind }?.let { getString(it.second) } ?: kind }
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { bill ->
                    binding.bannerText.visibility = View.GONE
                    val lines = bill.lines()
                    val dialog = AlertDialog.Builder(this)
                        .setTitle(listOfNotNull(getString(R.string.ifc_takeoff), storey?.let { storeyText(it) }).joinToString(" · "))
                        .setNegativeButton(R.string.s0134, null)
                    if (bill.isEmpty) dialog.setMessage(R.string.takeoff_empty) else {
                        val rows = lines.map { CadUi.headed(listOfNotNull(it.text, it.bought).joinToString("\n"), it.heading) }
                        dialog.setAdapter(CadUi.dialogItems(this, listOf(getString(R.string.takeoff_waste_change)) + rows)) { _, which ->
                            if (which == 0) askWaste(bill, storey) else lightUp(lines[which - 1].guids, lines[which - 1].text)
                        }
                        dialog.setPositiveButton(R.string.takeoff_save) { _, _ -> saveTakeoff(bill, storey) }
                    }
                    if (storeys.size > 1) {
                        dialog.setNeutralButton(R.string.ifc_f_storey) { _, _ ->
                            val names = listOf(getString(R.string.takeoff_all_storeys)) + storeys.map { storeyText(it) }
                            chooseOne(R.string.ifc_f_storey, names, storeys.indexOfFirst { it.guid == storey?.guid } + 1) { showTakeoff(storeys.getOrNull(it - 1)) }
                        }
                    }
                    dialog.show()
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** The waste of the kinds that the [bill] has; an empty box is the common number again. */
    private fun askWaste(bill: Takeoff, storey: IfcEditor.Storey?) {
        val kinds = bill.waste
        askIfc(getString(R.string.takeoff_waste_title), kinds.map { (kind, name, percent) -> FormField(kind, name, FormField.Kind.NUMBER, EditForm.fmt(percent)) }) { p ->
            val wrong = kinds.firstOrNull { (kind, _, _) -> p.has(kind) && p.optDouble(kind) !in 0.0..100.0 }
            if (wrong != null) {
                showBanner(getString(R.string.ed_bad_number, wrong.second))
                return@askIfc
            }
            TakeoffPrefs.setWaste(this, kinds.associate { (kind, _, _) -> kind to if (p.has(kind)) p.optDouble(kind) else null })
            showTakeoff(storey)
        }
    }

    /** In which format: the open one first, that of Excel, or plain text with the columns of the API. */
    private fun saveTakeoff(bill: Takeoff, storey: IfcEditor.Storey?) {
        val names = listOf(R.string.takeoff_format_ods, R.string.takeoff_format_xlsx, R.string.takeoff_format_csv).map { getString(it) }
        AlertDialog.Builder(this)
            .setTitle(R.string.takeoff_save)
            .setAdapter(CadUi.dialogItems(this, names)) { _, which ->
                val format = Table.Format.entries.getOrNull(which) ?: return@setAdapter saveTakeoffText(storey)
                val sheets = bill.sheets(getString(R.string.ifc_takeoff), (intent.getStringExtra(EXTRA_TITLE) ?: "model").substringBeforeLast('.'))
                export(format.extension, { format.write(sheets, it) }) { askWhere(it, "_quantities.${format.extension}") }
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    private fun saveTakeoffText(storey: IfcEditor.Storey?) {
        val ed = ifcEditor ?: return
        val waste = JSONObject(TakeoffPrefs.waste(this))
        worker.execute {
            val got = ed.read("takeoff") {
                put("format", "csv")
                put("max_reply_bytes", 0)
                put("waste", waste)
                storey?.let { put("storey", it.guid) }
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { t -> export(t.optString("text"), "csv") { askWhere(it, "_quantities.csv") } }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /**
     * The sheets of the walls for the factory of the panels (DXF): each wall seen from the right of its axis with its
     * openings and sleeves, marks, dimensions from the start of the wall and from the floor, and the table of marks.
     * The words of the sheet are in the language picked here, which may differ from the app's (a factory in Thailand).
     */
    private fun askWallSheets() {
        askIfc(
            getString(R.string.ifc_wall_sheets),
            listOf(
                sheetLang(),
                txt("title", R.string.ifc_f_sheet_title, ""),
                FormField("all", getString(R.string.ifc_f_sheet_all), FormField.Kind.FLAG, "false"),
            ),
            getString(R.string.ed_apply)
        ) { p ->
            saveWallSheets(p.optString("lang"), p.optString("title").trim(), p.optBoolean("all", false))
        }
    }

    /** The languages of the sheets; the one of the app stands first. */
    private fun sheetLang(): FormField {
        val langs = listOf("English" to "en", "Русский" to "ru", "ไทย" to "th", "中文" to "zh", "Español" to "es")
        return FormField(
            "lang", getString(R.string.ifc_f_sheet_lang), FormField.Kind.CHOICE,
            langs.firstOrNull { it.second == AppLanguage.current }?.second ?: "en", langs.map { it.second }, langs.map { it.first },
        )
    }

    private fun saveWallSheets(lang: String, title: String, all: Boolean) {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = ed.read("wall_sheets") {
                put("lang", lang)
                if (title.isNotEmpty()) put("title", title)
                put("all", all)
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { t -> export(t.optString("text"), "dxf") { askWhere(it, "_walls.dxf") } }
                    .onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** C13.3: a palette file of the person's own joins the built-in one. */
    private val importPalette = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@registerForActivityResult
        worker.execute {
            val done = runCatching {
                val body = contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: error(getString(R.string.ui_cannot_read))
                PaletteModel.importUser(this, body).getOrThrow()
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                done.onSuccess { n ->
                    palette = emptyList() // read again, with the new items
                    if (panelKind == PanelKind.PALETTE && binding.sidePanel.visibility == View.VISIBLE) renderPalettePanel()
                    showBanner(getString(R.string.ifc_palette_imported, n))
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    private fun steelSchedule() = SteelScreen(questionsHost, (intent.getStringExtra(EXTRA_TITLE) ?: "model").substringBeforeLast('.')) { extension, ending, write ->
        export(extension, write) { askWhere(it, ending) }
    }.ask()

    private fun onSite() = SiteScreen(questionsHost, (intent.getStringExtra(EXTRA_TITLE) ?: "model").substringBeforeLast('.')) { extension, ending, write ->
        export(extension, write) { askWhere(it, ending) }
    }

    /** What is asked of the model and answered with a list: the check of the networks, the sun, the way of a run. */
    private val questions: ModelQuestions by lazy { ModelQuestions(questionsHost) }

    private val questionsHost: ModelQuestions.Host by lazy {
        object : ModelQuestions.Host {
            override val screen get() = this@Viewer3dActivity
            override fun storeys(then: (List<IfcEditor.Storey>) -> Unit) = listed({ it.storeys() }, then)

            override fun read(op: String, build: JSONObject.() -> Unit, busy: String?, then: (JSONObject) -> Unit) {
                val ed = ifcEditor ?: return
                busy?.let(::showBanner)
                worker.execute {
                    val got = ed.read(op, build)
                    runOnUiThread {
                        if (isDestroyed) return@runOnUiThread
                        // what was said meanwhile stays
                        if (busy != null && binding.bannerText.text.toString() == busy) binding.bannerText.visibility = View.GONE
                        got.onSuccess(then).onFailure { showBanner(DrawingEditor.message(it)) }
                    }
                }
            }

            override fun lightUp(guids: List<String>, message: String) = this@Viewer3dActivity.lightUp(guids, message)
            override fun showBars(guids: List<String>, at: DoubleArray?, message: String) {
                val c = loaded?.mesh?.centre ?: return
                hideEditPanel()
                viewerLook.onlyBars(guids.toSet())
                at?.let { p -> binding.glView.lookAt(FloatArray(3) { (p[it] - c[it] - NEAR_BAR).toFloat() }, FloatArray(3) { (p[it] - c[it] + NEAR_BAR).toFloat() }) }
                showBanner(message)
            }

            override fun paint(what: String) {
                hideEditPanel()
                viewerLook.colour(what)
            }

            override fun notes(notes: List<JSONObject>) {
                val ed = ifcEditor ?: return
                worker.execute {
                    val done = notes.map { n -> ed.read("add_note") { n.keys().forEach { put(it, n.get(it)) } } }
                    val kept = done.count { it.isSuccess }
                    runOnUiThread { if (!isDestroyed) showBanner(done.firstOrNull { it.isFailure }?.exceptionOrNull()?.let { DrawingEditor.message(it) } ?: getString(R.string.barc_noted, kept)) }
                }
            }

            override fun say(text: String) = showBanner(text)
            override fun ask(title: String, fields: List<FormField>, ok: String, onOk: (JSONObject) -> Unit) = askIfc(title, fields, ok, onOk)
            override fun change(label: String, what: (IfcEditor) -> Result<JSONObject>) = runEdit(label) { what(it) }

            override fun look(colours: JSONObject?, box: List<DoubleArray>?, then: () -> Unit) {
                hideEditPanel()
                // what is hidden or lit up by something else would be in the way of the colours
                if (colours == null) viewerLook.wear(null) else showWholeModel {
                    viewerLook.wear(colours)
                    val c = loaded?.mesh?.centre
                    if (box != null && c != null) binding.glView.lookAt(FloatArray(3) { (box[0][it] - c[it]).toFloat() }, FloatArray(3) { (box[1][it] - c[it]).toFloat() })
                    then()
                }
            }

            override fun openNote(guid: String) = this@Viewer3dActivity.openNote(guid)

            override fun card(title: String, hint: String, steps: List<LivePanel.Step>, apply: String, onCancel: () -> Unit, onApply: () -> Unit) {
                binding.bannerText.visibility = View.GONE
                choosesWay = true
                livePanel().show(title, hint, emptyList(), steps, apply, getString(R.string.s0134), liveBottom(), liveEnd(), { _, _ -> }, onApply, { endCard(); onCancel() })
            }

            override fun shape(path: List<DoubleArray>?, width: Double, height: Double) {
                val c = loaded?.mesh?.centre
                val shapes = if (path == null || c == null) null else PreviewShapes().apply {
                    val local = path.map { p -> DoubleArray(3) { p[it] - c[it] } }
                    for ((a, b) in local.zipWithNext()) piece(a, b, width, height)
                }
                binding.glView.setPreview(shapes)
            }

            override fun endCard() {
                if (!choosesWay) return
                choosesWay = false
                livePanel?.hide()
                binding.glView.setPreview(null)
            }
        }
    }

    /** The card shows the ways that a run can take. */
    private var choosesWay = false

    /** The next touch of an element is the end of a run; see [findWay]. */
    private var asksForEnd: ((String) -> Unit)? = null

    /** The run that was begun is led by the app: the person touches where it ends, and takes one of the ways. */
    private fun findWay(s: Laying) {
        val p = JSONObject(s.params.toString())
        s.fromGuid?.let { p.put("from_element", it) }
        s.fromPort?.let { p.put("from", it) }
        endLaying()
        showBanner(getString(R.string.way_touch))
        showTapBar(listOf(TapBar.Button(R.string.s0134, CadUi.Look.DANGER) { stopTaps() }))
        asksForEnd = { to -> questions.askWay(s.label, p, to) }
    }

    private fun showSystems() {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = ed.read("systems") { put("members", true) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { systemsDialog(it) }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** The systems of the model: a tap lights one up, or (an element selected) puts the element into it. */
    private fun systemsDialog(data: JSONObject) {
        val arr = data.optJSONArray("systems") ?: JSONArray()
        val rows = List(arr.length()) { arr.getJSONObject(it) }
        val guid = selectedGuid()
        val b = AlertDialog.Builder(this).setTitle(R.string.ifc_systems)
        if (rows.isEmpty()) {
            b.setMessage(R.string.ifc_systems_none)
        } else {
            val labels = rows.map { getString(R.string.ifc_system_row, it.optString("name"), systemType(it.optString("predefined_type")), it.optInt("elements")) }
            b.setAdapter(CadUi.dialogItems(this, labels)) { _, which ->
                val sys = rows[which]
                if (guid != null) {
                    AlertDialog.Builder(this)
                        .setMessage(getString(R.string.ifc_add_to_system, sys.optString("name")))
                        .setPositiveButton(android.R.string.ok) { _, _ ->
                            runEdit(getString(R.string.ifc_systems)) {
                                it.edit(sys.optString("guid"), "assign_system", JSONObject().put("elements", JSONArray().put(guid)))
                            }
                        }
                        .setNegativeButton(R.string.s0134, null)
                        .show()
                } else {
                    lightUp(guidsOf(sys.optJSONArray("members")), sys.optString("name"))
                }
            }
        }
        b.setPositiveButton(R.string.ifc_new_system) { _, _ -> askNewSystem() }
        b.setNegativeButton(R.string.s0134, null)
        b.show()
    }

    /** The kind of a system in words; one that is not in the list of a house stays as the file spells it. */
    private fun systemType(code: String): String = SYSTEM_TYPES.firstOrNull { it.first == code }?.let { getString(it.second) } ?: code

    private fun askNewSystem() = askIfc(
        getString(R.string.ifc_new_system),
        listOf(
            txt("name", R.string.ed_f_name, "VRF-1"),
            choice("predefined_type", R.string.ifc_f_system_type, SYSTEM_TYPES),
            txt("long_name", R.string.ifc_f_long_name, ""),
        ),
        getString(R.string.ed_add)
    ) { p ->
        if (p.optString("long_name").isBlank()) p.remove("long_name")
        runEdit(getString(R.string.ifc_new_system)) { it.edit(null, "add_system", p) }
    }

    /** A new empty IFC4 model with its storeys, in the app's Drawings folder, opened here. */
    private fun askNewModel() = askIfc(
        getString(R.string.ifc_new_model),
        listOf(
            txt("name", R.string.ed_f_name, getString(R.string.ifc_new_name_default)),
            FormField("storeys", getString(R.string.ifc_f_storeys), FormField.Kind.INT, "1"),
            num("height", R.string.ifc_f_storey_height, "3"),
        ),
        getString(R.string.ed_add)
    ) { p ->
        val name = p.optString("name").trim().ifBlank { getString(R.string.ifc_new_name_default) }
        val levels = p.optInt("storeys", 1).coerceIn(1, 60)
        val height = p.optDouble("height", 3.0)
        guardLeave {
            worker.execute {
                val made = NewModel.create(this, name, levels, height) { getString(R.string.ifc_storey_n, it) }
                runOnUiThread {
                    if (isDestroyed) return@runOnUiThread
                    made.onSuccess { file -> openOther(Uri.fromFile(file), stored = true, name = file.name) }
                        .onFailure { showBanner(DrawingEditor.message(it)) }
                }
            }
        }
    }

    // ------------------------------------------------------------------ measuring in space

    private val steps = MeasureSteps()
    private var measureBar: MeasureBar? = null

    /** The point under the finger and the small window with its numbers (drawn over the view, see [GlOverlayView]). */
    private var aimPoint: DoubleArray? = null
    private var liveTag: OverlayItem.Tag? = null
    private var liveSeq = 0
    private var resultSeq = 0

    /** True: one finger turns the view while a measuring tool is on. */
    private var rotating = false
    private val measureExec = Executors.newSingleThreadExecutor()

    /** Metres to the millimetre, without a trailing zero. */
    private fun mm(v: Double): String = ScaleBar.format(Math.round(v * 1000.0) / 1000.0)

    /** A measuring tool of "Edit": lit while it is on, and touching it again puts it down. */
    private fun measureTool(@StringRes label: Int, mode: MeasureMode) =
        EditTool(label, if (steps.mode == mode) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) {
            if (steps.mode == mode) stopMeasure() else startMeasure(mode)
        }

    private fun startMeasure(mode: MeasureMode) {
        if (ifcEditor == null || loaded == null) return
        endLive()
        endLaying()
        stopTaps()
        hidePortMarkers()
        steps.start(mode)
        aimPoint = null
        liveTag = null
        liveSeq++
        rotating = false
        binding.glView.aimOrbit = false
        hideEditPanel()
        binding.glView.startAim(aimListener)
        showMeasureBar()
        showMeasureHint()
        drawMeasure()
        if (dockShown) renderDock()
    }

    private fun stopMeasure() {
        if (steps.mode == MeasureMode.NONE) return
        steps.start(MeasureMode.NONE)
        aimPoint = null
        liveTag = null
        liveSeq++
        rotating = false
        binding.glView.stopAim()
        binding.glView.aimOrbit = false
        binding.glView.setOverlay(emptyList())
        measureBar?.hide()
        binding.bannerText.visibility = View.GONE
        if (dockShown) renderDock()
    }

    private fun showMeasureBar() {
        val bar = measureBar ?: MeasureBar(this, binding.root as android.widget.FrameLayout, measureCallbacks).also { measureBar = it }
        bar.show(steps.mode, steps.autoClose, liveBottom(), rotating)
    }

    private fun showMeasureHint() {
        showBanner(
            getString(
                when (steps.mode) {
                    MeasureMode.DISTANCE -> R.string.s0185
                    MeasureMode.ANGLE -> R.string.s0187
                    else -> R.string.s0189
                }
            )
        )
    }

    private fun drawMeasure() {
        binding.glView.setOverlay(steps.overlay(aimPoint, liveTag))
    }

    private val measureCallbacks = object : MeasureBar.Callbacks {
        override fun onMeasureStop() = stopMeasure()

        override fun onMeasureUndo() {
            steps.undo()
            showMeasureResult()
            drawMeasure()
        }

        override fun onMeasureClear() {
            steps.clear()
            showMeasureResult()
            drawMeasure()
        }

        override fun onMeasureFinishArea() {
            steps.finishArea()
            showMeasureResult()
            drawMeasure()
        }

        override fun onMeasureToggleAutoClose() {
            steps.autoClose = !steps.autoClose
            showMeasureBar()
            showMeasureResult()
            drawMeasure()
        }

        override fun onMeasureToggleRotate() {
            rotating = !rotating
            binding.glView.aimOrbit = rotating
            aimPoint = null
            liveTag = null
            liveSeq++
            showMeasureBar()
            drawMeasure()
        }
    }

    private val aimListener = object : GlSceneView.AimListener {
        override fun onAim(point: DoubleArray?, corner: Boolean, x: Float, y: Float) {
            aimPoint = point
            requestLive(point, x, y)
            drawMeasure()
        }

        override fun onCommit(point: DoubleArray, corner: Boolean) {
            aimPoint = null
            liveTag = null
            liveSeq++
            steps.add(point)
            showMeasureResult()
            drawMeasure()
        }

        override fun onAimEnd() {
            aimPoint = null
            liveTag = null
            liveSeq++
            drawMeasure()
        }
    }

    /** The points as the core takes them: the coordinates of the model (the view works relative to its centre). */
    private fun worldPoints(points: List<DoubleArray>): JSONArray? {
        val c = loaded?.mesh?.centre ?: return null
        val arr = JSONArray()
        for (p in points) arr.put(JSONArray().put(p[0] + c[0]).put(p[1] + c[1]).put(p[2] + c[2]))
        return arr
    }

    /** The small window at the finger: where the point is, or the numbers of the measurement it would give (asked of the core). */
    private fun requestLive(point: DoubleArray?, x: Float, y: Float) {
        val seq = ++liveSeq
        val ed = ifcEditor
        val c = loaded?.mesh?.centre
        if (point == null || ed == null || c == null) {
            liveTag = null
            return
        }
        val plan = steps.live(point)
        if (plan == null) {
            liveTag = OverlayItem.Tag(getString(R.string.meas_xyz, mm(point[0] + c[0]), mm(point[1] + c[1]), mm(point[2] + c[2])), x, y)
            return
        }
        val pts = worldPoints(plan.points) ?: return
        measureExec.execute {
            val r = ed.measure(plan.kind, pts)
            runOnUiThread {
                if (isDestroyed || seq != liveSeq || steps.mode == MeasureMode.NONE) return@runOnUiThread
                liveTag = r.getOrNull()?.let { OverlayItem.Tag(liveText(plan.kind, it), x, y) }
                drawMeasure()
            }
        }
    }

    private fun liveText(kind: String, r: JSONObject): String = when (kind) {
        "angle" -> getString(R.string.meas_angle, mm(r.optDouble("degrees")))
        "area" -> getString(R.string.meas_area, mm(r.optDouble("area")), mm(r.optDouble("perimeter")))
        else -> getString(
            R.string.meas_shift3,
            mm(r.optDouble("distance")), mm(r.optDouble("dx")), mm(r.optDouble("dy")), mm(r.optDouble("dz")),
        )
    }

    /** The numbers of the measurement that is complete, in the line over the view; the hint of the tool while it is not. */
    private fun showMeasureResult() {
        val plan = steps.result()
        val ed = ifcEditor
        val pts = plan?.let { worldPoints(it.points) }
        if (plan == null || ed == null || pts == null) {
            showMeasureHint()
            return
        }
        val seq = ++resultSeq
        measureExec.execute {
            val r = ed.measure(plan.kind, pts)
            runOnUiThread {
                if (isDestroyed || steps.mode == MeasureMode.NONE || seq != resultSeq) return@runOnUiThread
                r.onSuccess { showBanner(resultText(plan.kind, it)) }
                    .onFailure { showBanner(getString(R.string.measure_failed_why, DrawingEditor.message(it))) }
            }
        }
    }

    private fun resultText(kind: String, r: JSONObject): String = when (kind) {
        "angle" -> getString(R.string.m3_result_angle, mm(r.optDouble("degrees")))
        "area" -> {
            val base = getString(R.string.m3_result_area, mm(r.optDouble("area")), mm(r.optDouble("perimeter")))
            val flat = r.optDouble("flatness", 0.0)
            // the points do not lie in one plane: the area is that of the surface they span, and it is said so
            if (flat > 0.005) base + getString(R.string.m3_not_flat, mm(flat)) else base
        }
        else -> getString(
            R.string.m3_result_distance,
            mm(r.optDouble("distance")), mm(r.optDouble("dx")), mm(r.optDouble("dy")), mm(r.optDouble("dz")),
            mm(r.optDouble("horizontal")), mm(r.optDouble("slope")),
        )
    }

    // ------------------------------------------------------------------ move, copy, turn: the ghost and live numbers

    private enum class LiveKind { MOVE, COPY, TURN }

    /**
     * A move, a copy or a turn of the element [id] that is being set: nothing is written before "Apply". [origin] is
     * where the element stands (world metres, the origin of its placement, or the middle of its box), [middle] the
     * middle of its box (centre-relative, the plane a finger carries it on). [shift] is the shift so far (lifted
     * fingers, typed numbers), [drag] the one of the finger that is down; [deg] and [pivot] (world) the turn. [lo] and
     * [hi] are the box of the element (centre-relative): the Z axis drawn through it reaches past its bottom and top.
     * [alongZ]: the finger carries it up and down that axis instead of along the floor.
     */
    private class Live(
        val kind: LiveKind,
        val guid: String,
        val id: Int,
        val origin: DoubleArray,
        val middle: DoubleArray,
        val lo: FloatArray,
        val hi: FloatArray,
    ) {
        val shift = DoubleArray(3)
        val drag = DoubleArray(3)
        var alongZ = false
        var deg = 0.0
        val pivot = doubleArrayOf(origin[0], origin[1])
        var count = 1
    }

    private var live: Live? = null
    private var livePanel: LivePanel? = null

    private fun livePanel(): LivePanel =
        livePanel ?: LivePanel(this, binding.root as android.widget.FrameLayout).also { livePanel = it }

    /** The card stands above the bottom bars and leaves room for the tool strip. */
    private fun liveBottom(): Int = binding.bottomArea.height + dp(12)

    private fun liveEnd(): Int = if (dockShown) dp(DOCK_WIDTH_DP + 16) else 0

    /** A new live move, copy or turn of the selected element; null when it has no geometry on the screen. */
    private fun newLive(kind: LiveKind, guid: String): Live? {
        val l = loaded ?: return null
        val e = l.mesh.element(selectedId) ?: return null
        val middle = DoubleArray(3) { 0.5 * (e.lo[it] + e.hi[it]) }
        val origin = selectedOrigin ?: DoubleArray(3) { middle[it] + l.mesh.centre[it] }
        stopMeasure()
        endLive()
        endLaying()
        hideEditPanel()
        return Live(kind, guid, selectedId, origin, middle, e.lo, e.hi).also { live = it }
    }

    /**
     * "Move": one finger carries the ghost on the horizontal plane through the middle of the element, a tap puts it
     * at the tapped point, the camera keeps two fingers; X, Y, Z of where the element will stand show as it goes and
     * can be typed. "Apply" moves the element (the pipes and ducts connected to it follow).
     */
    private fun startFingerMove(guid: String) {
        val s = newLive(LiveKind.MOVE, guid) ?: return askMove(guid)
        livePanel().show(
            getString(R.string.ed_move), getString(R.string.live_move_hint),
            listOf(
                LivePanel.Field("x", getString(R.string.live_x), s.origin[0]),
                LivePanel.Field("y", getString(R.string.live_y), s.origin[1]),
                LivePanel.Field("z", getString(R.string.live_z), s.origin[2]),
            ),
            axisSteps(s), getString(R.string.ed_apply), getString(R.string.s0134), liveBottom(), liveEnd(),
            onTyped = { key, v ->
                val k = "xyz".indexOf(key)
                if (v != null && k >= 0) {
                    s.shift[k] = v - s.origin[k]
                    showLive(s)
                }
            },
            onApply = { applyLive(s) },
            onCancel = { endLive() },
        )
        carryLive(s)
        showLive(s)
    }

    /**
     * The switch of a move and a copy: the finger carries the ghost along the floor, or up and down the Z axis of the
     * element (the axis is drawn all the while, lit when it is the way the finger carries).
     */
    private fun axisSteps(s: Live): List<LivePanel.Step> {
        fun pick(up: Boolean) {
            if (live !== s || s.alongZ == up) return
            s.alongZ = up
            s.drag.fill(0.0)
            livePanel?.setSteps(axisSteps(s))
            showLive(s)
        }
        return listOf(
            LivePanel.Step(getString(R.string.live_axis_floor), R.string.live_axis_floor, if (s.alongZ) CadUi.Look.NORMAL else CadUi.Look.PRIMARY) { pick(false) },
            LivePanel.Step(getString(R.string.live_axis_z), R.string.live_axis_z, if (s.alongZ) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { pick(true) },
        )
    }

    /**
     * What is drawn over the model while a move, copy or turn is set: the Z axis through the middle of the element where
     * it would stand (from under its bottom to over its top, with a "Z" at the end; lit while the finger carries along
     * it) and the way from where it stands; for a turn, the vertical line it turns about.
     */
    private fun liveGuides(s: Live, tx: Double, ty: Double, tz: Double): List<OverlayItem> {
        val c = loaded?.mesh?.centre ?: return emptyList()
        val items = ArrayList<OverlayItem>()
        val height = maxOf((s.hi[2] - s.lo[2]).toDouble(), 1.0)
        if (s.kind == LiveKind.TURN) {
            val px = s.pivot[0] + s.drag[0] - c[0]
            val py = s.pivot[1] + s.drag[1] - c[1]
            items.add(OverlayItem.Poly(listOf(doubleArrayOf(px, py, s.lo[2] - 0.5 * height), doubleArrayOf(px, py, s.hi[2] + 0.5 * height)), OverlayStyle.GUIDE))
            return items
        }
        val cx = s.middle[0] + tx
        val cy = s.middle[1] + ty
        val top = s.hi[2] + tz + 0.5 * height
        val style = if (s.alongZ) OverlayStyle.AIM else OverlayStyle.GUIDE
        items.add(OverlayItem.Poly(listOf(doubleArrayOf(cx, cy, s.lo[2] + tz - 0.5 * height), doubleArrayOf(cx, cy, top)), style))
        items.add(OverlayItem.Label(doubleArrayOf(cx, cy, top), "Z", style))
        if (tx != 0.0 || ty != 0.0 || tz != 0.0) {
            items.add(OverlayItem.Poly(listOf(s.middle.copyOf(), doubleArrayOf(cx, cy, s.middle[2] + tz)), OverlayStyle.GUIDE))
        }
        return items
    }

    /** "Copy": the same ghost as a move, one per copy; the shift and the number of copies can be typed. */
    private fun startCopy(guid: String) {
        val s = newLive(LiveKind.COPY, guid) ?: return askClone(guid)
        s.shift[0] = 1.0
        livePanel().show(
            getString(R.string.ifc_clone), getString(R.string.live_copy_hint),
            listOf(
                LivePanel.Field("dx", getString(R.string.ifc_f_dx), s.shift[0]),
                LivePanel.Field("dy", getString(R.string.ifc_f_dy), 0.0),
                LivePanel.Field("dz", getString(R.string.ifc_f_dz), 0.0),
                LivePanel.Field("count", getString(R.string.live_count), 1.0, decimals = 0),
            ),
            axisSteps(s), getString(R.string.ed_apply), getString(R.string.s0134), liveBottom(), liveEnd(),
            onTyped = { key, v ->
                when (key) {
                    "count" -> v?.let { s.count = it.toInt().coerceIn(1, 500) }
                    else -> if (v != null) s.shift[listOf("dx", "dy", "dz").indexOf(key)] = v
                }
                showLive(s)
            },
            onApply = { applyLive(s) },
            onCancel = { endLive() },
        )
        carryLive(s)
        showLive(s)
    }

    /**
     * "Rotate": the ghost turns as the angle is typed or stepped (counter-clockwise seen from above) about the vertical
     * line through the axis point, which starts at the origin of the element; a tap on the model puts it there.
     */
    private fun startTurn(guid: String) {
        val s = newLive(LiveKind.TURN, guid) ?: return askRotate(guid)
        val step = { d: Double ->
            s.deg = ((s.deg + d) * 10.0).roundToLong() / 10.0
            livePanel?.setValue("deg", s.deg)
            showLive(s)
        }
        livePanel().show(
            getString(R.string.ed_rotate), getString(R.string.live_turn_hint),
            listOf(
                LivePanel.Field("deg", getString(R.string.live_deg), 0.0, decimals = 1),
                LivePanel.Field("px", getString(R.string.live_axis_x), s.pivot[0]),
                LivePanel.Field("py", getString(R.string.live_axis_y), s.pivot[1]),
            ),
            listOf(
                LivePanel.Step("\u221290\u00b0") { step(-90.0) },
                LivePanel.Step("\u221215\u00b0") { step(-15.0) },
                LivePanel.Step("+15\u00b0") { step(15.0) },
                LivePanel.Step("+90\u00b0") { step(90.0) },
            ),
            getString(R.string.ed_apply), getString(R.string.s0134), liveBottom(), liveEnd(),
            onTyped = { key, v ->
                if (v != null) {
                    when (key) {
                        "deg" -> s.deg = v
                        "px" -> s.pivot[0] = v
                        "py" -> s.pivot[1] = v
                    }
                    showLive(s)
                }
            },
            onApply = { applyLive(s) },
            onCancel = { endLive() },
        )
        carryLive(s)
        showLive(s)
    }

    /**
     * A finger on the model while a move, copy or turn is set: for a move and a copy it carries the ghost (a tap puts
     * it at the tapped point); for a turn it carries the axis point (a tap puts the axis there).
     */
    private fun carryLive(s: Live) {
        val c = loaded?.mesh?.centre ?: return
        binding.glView.startMove(object : GlSceneView.MoveListener {
            override fun planeZ(): Double = s.middle[2] + if (s.kind == LiveKind.TURN) 0.0 else s.shift[2]

            override fun centreXY(): DoubleArray = if (s.kind == LiveKind.TURN) {
                doubleArrayOf(s.pivot[0] - c[0], s.pivot[1] - c[1])
            } else {
                doubleArrayOf(s.middle[0] + s.shift[0], s.middle[1] + s.shift[1])
            }

            override fun onMoveProgress(dx: Double, dy: Double) {
                if (live !== s) return
                livePanel?.stopTyping()
                s.drag[0] = dx
                s.drag[1] = dy
                showLive(s)
            }

            override fun alongZ(): Boolean = s.alongZ && s.kind != LiveKind.TURN

            override fun onLiftProgress(dz: Double) {
                if (live !== s) return
                livePanel?.stopTyping()
                s.drag[2] = dz
                showLive(s)
            }

            override fun onLiftBy(dz: Double) {
                if (live !== s) return
                livePanel?.stopTyping()
                s.drag[2] = 0.0
                s.shift[2] += dz
                showLive(s)
            }

            override fun onLiftBlocked() {
                if (live === s) showBanner(getString(R.string.live_z_from_side))
            }

            override fun onMoveBy(dx: Double, dy: Double) {
                if (live !== s) return
                livePanel?.stopTyping()
                s.drag[0] = 0.0
                s.drag[1] = 0.0
                if (s.kind == LiveKind.TURN) {
                    s.pivot[0] += dx
                    s.pivot[1] += dy
                    livePanel?.setValue("px", s.pivot[0])
                    livePanel?.setValue("py", s.pivot[1])
                } else {
                    s.shift[0] += dx
                    s.shift[1] += dy
                }
                showLive(s)
            }
        })
    }

    /** The ghost and the numbers of the card as they are now. */
    private fun showLive(s: Live) {
        val l = loaded ?: return
        val p = livePanel ?: return
        val c = l.mesh.centre
        val tx = s.shift[0] + s.drag[0]
        val ty = s.shift[1] + s.drag[1]
        val tz = s.shift[2] + s.drag[2]
        fun m(v: Double) = LivePanel.format(v, 3)
        binding.glView.setOverlay(liveGuides(s, tx, ty, tz))
        when (s.kind) {
            LiveKind.MOVE -> {
                p.setValue("x", s.origin[0] + tx)
                p.setValue("y", s.origin[1] + ty)
                p.setValue("z", s.origin[2] + tz)
                p.setInfo(getString(R.string.live_shift, m(tx), m(ty), m(tz)))
                binding.glView.setGhost(Ghost(s.id, tx, ty, tz))
            }
            LiveKind.COPY -> {
                p.setValue("dx", tx)
                p.setValue("dy", ty)
                p.setValue("dz", tz)
                p.setInfo(getString(R.string.live_copy_info, s.count, m(sqrt(tx * tx + ty * ty + tz * tz))))
                binding.glView.setGhost(Ghost(s.id, tx, ty, tz, count = s.count))
            }
            LiveKind.TURN -> {
                val px = s.pivot[0] + s.drag[0]
                val py = s.pivot[1] + s.drag[1]
                p.setValue("px", px)
                p.setValue("py", py)
                val now = selectedAngle?.let { a -> LivePanel.format(((a + s.deg) % 360.0 + 360.0) % 360.0, 1) } ?: "?"
                p.setInfo(getString(R.string.live_turn_info, LivePanel.format(s.deg, 1), now))
                binding.glView.setGhost(Ghost(s.id, 0.0, 0.0, 0.0, deg = s.deg, pivotX = px - c[0], pivotY = py - c[1]))
            }
        }
    }

    /** "Apply": the move, the copies or the turn reach the model (one step back undoes it). */
    private fun applyLive(s: Live) {
        endLive()
        val zero = abs(s.shift[0]) < 1e-9 && abs(s.shift[1]) < 1e-9 && abs(s.shift[2]) < 1e-9
        when (s.kind) {
            LiveKind.MOVE -> if (!zero) {
                val p = JSONObject().put("dx", s.shift[0]).put("dy", s.shift[1]).put("dz", s.shift[2])
                runEdit(getString(R.string.ed_move)) { it.edit(s.guid, "move", p) }
            }
            LiveKind.COPY -> if (!zero) {
                val p = JSONObject().put("dx", s.shift[0]).put("dy", s.shift[1]).put("dz", s.shift[2]).put("count", s.count)
                runEdit(getString(R.string.ifc_clone)) { it.edit(s.guid, "clone", p) }
            }
            LiveKind.TURN -> if (abs(s.deg) > 1e-9) {
                val p = JSONObject().put("deg", s.deg).put("about", JSONArray().put(s.pivot[0]).put(s.pivot[1]))
                runEdit(getString(R.string.ed_rotate)) { it.edit(s.guid, "rotate", p) }
            }
        }
    }

    /** Ends a move, copy or turn that is being set, writing nothing: the ghost and the card go. */
    private fun endLive() {
        val had = live != null
        live = null
        binding.glView.stopMove()
        binding.glView.setGhost(null)
        if (had) binding.glView.setOverlay(emptyList()) // the Z axis and the way; a measurement draws its own again
        livePanel?.hide()
        binding.bannerText.visibility = View.GONE
    }

    /** The same Settings as the drawing screen: the language, the inbox, the API for agents, the README and the links. */
    private fun renderSettingsPanel() {
        val sc = binding.sideContent
        sc.removeAllViews()
        sc.newGroup()
        val codes = arrayOf("en", "ru", "zh", "es", "th", "")
        val names = arrayOf("English", "Русский", "中文", "Español (México)", "ไทย", "System")
        val current = AppLanguageContext.saved(this)
        val currentIndex = codes.indexOf(current).coerceAtLeast(0)
        names.forEachIndexed { index, label ->
            val selected = index == currentIndex
            val glyph = if (selected) Glyph(R.drawable.ic_check, R.string.tip_language) else null
            val row = CadUi.pill(this, label, CadUi.Look.NORMAL, glyph) {
                if (codes[index] != current) {
                    // the screen is made again in the new language and takes the open model over, edits and all (ViewerMemory)
                    AppLanguageContext.save(this, codes[index])
                    recreate()
                }
            }
            row.isSelected = selected
            sc.addView(row)
        }
        sc.newGroup()
        sc.addView(settingsRow(R.string.inbox_title) { startActivity(android.content.Intent(this, InboxActivity::class.java)) })
        sc.addView(settingsRow(R.string.api_menu_row) { startActivity(android.content.Intent(this, ApiActivity::class.java)) })
        sc.newGroup()
        sc.addView(settingsRow(R.string.ui_view_readme) { AppInfoUi.showReadme(this) })
        sc.addView(settingsRow(R.string.ui_link_github) { link(AppInfoUi.GITHUB) })
        sc.addView(settingsRow(R.string.ui_link_tg_channel) { link(AppInfoUi.TG_CHANNEL) })
        sc.addView(settingsRow(R.string.ui_link_tg_chat) { link(AppInfoUi.TG_CHAT) })
        sc.newGroup()
        sc.addView(CadUi.pill(this, AppInfoUi.buildLine(this), CadUi.Look.NORMAL, Glyph(R.drawable.ic_copy, R.string.build_tip)) {
            showBanner(AppInfoUi.copyBuild(this))
        })
    }

    private fun settingsRow(@StringRes label: Int, block: () -> Unit) =
        CadUi.pill(this, getString(label), CadUi.Look.NORMAL, ButtonGlyphs.of(label), block)

    private fun link(url: String) {
        if (!AppInfoUi.openLink(this, url)) showBanner(getString(R.string.link_open_failed, url))
    }

    // The texts: the same flow as for a drawing (extract, translation file in and out, languages, a copy per language),
    // for the names, descriptions and text properties of a model.

    private fun renderTextsPanel() {
        val sc = binding.sideContent
        sc.removeAllViews()
        sc.newGroup()
        sc.addView(tool(R.string.ifc_extract_texts, CadUi.Look.PRIMARY) { extractTexts() })
        sc.addView(tool(R.string.ui_load_json) { loadTranslations.launch(arrayOf("application/json", "text/plain", "*/*")) })
        sc.addView(tool(R.string.ui_export_json) { exportTranslationJson() })
        sc.addView(tool(R.string.ui_add_lang) { askLanguage() })
        sc.newGroup()
        texts.languages.toList().forEachIndexed { index, lang ->
            val look = if (index == 0) CadUi.Look.PRIMARY else CadUi.Look.NORMAL
            sc.addView(
                CadUi.pill(this, getString(R.string.ifc_save_lang, lang.uppercase()), look, ButtonGlyphs.saveTranslatedIfc) {
                    if (binding.actionIfcEdit.isEnabled) saveTranslatedIfc(lang)
                }
            )
        }
        val rows = texts.entries.toList()
        GrowingRows(sc, rows.size) { textRow(rows[it]) }
    }

    private fun textRow(item: TextTranslations.Entry): View {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(12), dp(10), dp(12), dp(10))
            background = getDrawable(R.drawable.bg_info_card)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { bottomMargin = dp(8) }
        }
        row.addView(TextView(this).apply {
            text = "${item.type} · ${item.layer.ifBlank { "-" }}"
            textSize = 10f
            setTextColor(getColor(R.color.panelTextSecondary))
        })
        row.addView(TextView(this).apply {
            text = item.text
            textSize = 13f
            setTextColor(getColor(R.color.panelTextPrimary))
            setPadding(0, dp(2), 0, dp(6))
        })
        val store = texts.of(item.id)
        texts.languages.forEach { lang ->
            row.addView(TextView(this).apply {
                text = lang.uppercase()
                textSize = 10f
                setTextColor(getColor(R.color.panelTextSecondary))
                setPadding(0, dp(4), 0, dp(1))
            })
            row.addView(EditText(this).apply {
                setText(store[lang].orEmpty())
                hint = getString(R.string.ui_no_translation)
                textSize = 13f
                setTextColor(getColor(R.color.textPrimary))
                setHintTextColor(getColor(R.color.textSecondary))
                background = getDrawable(R.drawable.bg_panel)
                setPadding(dp(12), dp(8), dp(12), dp(8))
                addTextChangedListener { store[lang] = it?.toString().orEmpty() }
            })
        }
        return row
    }

    /** What the panel shows is out of date (the model changed): the list is read again when the person asks. */
    private fun textsOutOfDate() {
        if (texts.entries.isEmpty()) return
        texts.setEntries(emptyList())
        if (panelKind == PanelKind.TEXTS && binding.sidePanel.visibility == View.VISIBLE) renderTextsPanel()
    }

    private fun extractTexts() {
        val ed = ifcEditor ?: return
        showBanner(getString(R.string.ui_extracting))
        setControlsEnabled(false)
        worker.execute {
            val read = ed.extractTexts()
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                setControlsEnabled(true)
                read.onSuccess { list ->
                    texts.setEntries(list)
                    if (panelKind == PanelKind.TEXTS && binding.sidePanel.visibility == View.VISIBLE) renderTextsPanel()
                    showBanner(getString(R.string.texts_found, list.size))
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    private val loadTranslations = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@registerForActivityResult
        worker.execute {
            val read = runCatching {
                val body = contentResolver.openInputStream(uri)?.use { it.readBytes() }
                    ?: error(getString(R.string.ui_cannot_read))
                CadBridge.parseTranslationJson(String(body, Charsets.UTF_8))
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                read.onSuccess { rows ->
                    val count = texts.merge(rows)
                    if (panelKind == PanelKind.TEXTS && binding.sidePanel.visibility == View.VISIBLE) renderTextsPanel()
                    showBanner(getString(R.string.ui_translation_loaded, count))
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    private fun exportTranslationJson() {
        if (texts.entries.isEmpty()) {
            showBanner(getString(R.string.ui_extract_first))
            return
        }
        val rows = texts.entries.map {
            CadBridge.TranslationRowJson(id = it.id, type = it.type, text = it.text, layer = it.layer, tr = texts.translationsOf(it.id))
        }
        export(CadBridge.buildTranslationJson(rows), "json") {
            pendingExport = it
            saveModel.launch("translations.json")
        }
    }

    private fun askLanguage() {
        val input = EditText(this).apply {
            hint = getString(R.string.ui_lang_code_hint)
            textSize = 14f
            setTextColor(getColor(R.color.textPrimary))
            setHintTextColor(getColor(R.color.textSecondary))
            background = getDrawable(R.drawable.bg_panel)
            setPadding(dp(12), dp(8), dp(12), dp(8))
            inputType = android.text.InputType.TYPE_CLASS_TEXT
        }
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.ui_add_lang))
            .setView(input)
            .setPositiveButton(android.R.string.ok) { _, _ ->
                val code = input.text.toString()
                when (texts.addLanguage(code)) {
                    TextTranslations.Added.EMPTY -> showBanner(getString(R.string.ui_lang_code_empty))
                    TextTranslations.Added.DUPLICATE -> showBanner(getString(R.string.ui_lang_already, code.trim().uppercase()))
                    TextTranslations.Added.ADDED -> {
                        renderTextsPanel()
                        showBanner(getString(R.string.ui_lang_added, code.trim().uppercase()))
                    }
                }
            }
            .setNegativeButton(android.R.string.cancel, null)
            .show()
    }

    /**
     * A copy of the model with the texts in [lang]: they go into the file, the model on the screen keeps its own words and
     * its history; then the person chooses where the copy goes. An empty translation keeps the original words.
     */
    private fun saveTranslatedIfc(lang: String) {
        val ed = ifcEditor ?: return
        if (texts.entries.isEmpty()) {
            showBanner(getString(R.string.ui_extract_first))
            return
        }
        val words = texts.edits(lang)
        val out = PendingExport.file(this, "$EXPORT_NAME.ifc")
        setControlsEnabled(false)
        worker.execute {
            val saved = ed.save(out.absolutePath, texts = words)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                setControlsEnabled(true)
                saved.onSuccess { reply ->
                    val put = reply.optJSONObject("texts")
                    val failed = put?.optJSONArray("failed")?.length() ?: 0
                    showBanner(
                        if (failed > 0) getString(R.string.ifc_texts_failed_some, failed)
                        else getString(R.string.ifc_texts_applied, lang.uppercase(), put?.optInt("applied") ?: 0)
                    )
                    askWhere(PendingExport(out), "_$lang.ifc")
                }.onFailure { showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    private fun askStorey() = askIfc(
        getString(R.string.ifc_add_storey),
        listOf(txt("name", R.string.ed_f_name, getString(R.string.ifc_storey_n, storeys.size + 1)), num("elevation", R.string.ifc_f_elev, "3")),
        getString(R.string.ed_add)
    ) { p -> runEdit(getString(R.string.ifc_add_storey)) { it.edit(null, "add_storey", p) } }

    /** The wall types (built-in and the person's own) and the materials of the palette, in the language of the app. */
    private class WallPalette(val types: List<JSONObject>, val materials: List<String>, val airGaps: Set<String>)

    private fun readWallPalette(): WallPalette {
        val p = runCatching {
            ApiReply.data(CadBridge.api(JSONObject().put("op", "palette").put("lang", AppLanguage.current).toString(), false))
        }.getOrNull() ?: JSONObject()
        val types = p.optJSONArray("wall_types") ?: JSONArray()
        val mats = p.optJSONArray("materials") ?: JSONArray()
        val names = List(mats.length()) { mats.getJSONObject(it) }
        return WallPalette(
            List(types.length()) { types.getJSONObject(it) },
            names.map { it.optString("name") },
            names.filter { it.optBoolean("ventilated") }.map { it.optString("name") }.toSet(),
        )
    }

    /**
     * C14.2: a wall by its thickness, or by layers: a wall type of the palette (built-in or the person's own) or layers
     * from nothing, edited in millimetres before the wall is made; and which line is drawn.
     */
    private fun askWall() {
        // the person's own palette is added to the core before its wall types are read
        worker.execute {
            PaletteModel.load(this, AppLanguage.current)
            val pal = readWallPalette()
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                val byThickness = getString(R.string.ifc_wall_type_none)
                val custom = getString(R.string.ifc_layers_custom)
                val names = listOf(byThickness) + pal.types.map { it.optString("name") } + custom
                val lines = WALL_LINES.map { it.first to getString(it.second) }
                askIfc(
                    getString(R.string.ifc_add_wall),
                    listOf(
                        pt("start", R.string.ifc_f_p1, "0, 0"), pt("end", R.string.ifc_f_p2, "5, 0"),
                        FormField("type", getString(R.string.ifc_f_wall_type), FormField.Kind.CHOICE, byThickness, names),
                        num("thickness", R.string.ifc_f_thickness, "0.2"), num("height", R.string.ifc_f_height, "3"),
                        FormField("justify", getString(R.string.ifc_f_justify), FormField.Kind.CHOICE, lines[0].second, lines.map { it.second }),
                    ),
                    getString(R.string.ed_add)
                ) { p ->
                    p.put("justify", lines.firstOrNull { it.second == p.optString("justify") }?.first ?: "axis")
                    val chosen = p.optString("type")
                    p.remove("type")
                    if (chosen == byThickness) {
                        runEdit(getString(R.string.ifc_add_wall)) { it.edit(null, "add_wall", p) }
                        return@askIfc
                    }
                    // a type is a start: its layers are shown in millimetres and can be changed before the wall is made
                    val type = pal.types.firstOrNull { it.optString("name") == chosen }
                    val start = type?.let { WallLayers.fromType(it) } ?: emptyList()
                    editLayers(getString(R.string.ifc_add_wall), start, pal) { layers ->
                        p.remove("thickness")
                        p.put("layers", WallLayers.toParams(layers))
                        type?.optString("name")?.let { p.put("layers_name", it) }
                        runEdit(getString(R.string.ifc_add_wall)) { it.edit(null, "add_wall", p) }
                    }
                }
            }
        }
    }

    /** The layer editor; with "save as my wall type" the layers also go into the person's own palette. */
    private fun editLayers(title: String, start: List<WallLayer>, pal: WallPalette, onOk: (List<WallLayer>) -> Unit) {
        WallLayersDialog(this, title, start, pal.materials, pal.airGaps, allowSave = true, onError = { showBanner(it) }) { layers, saveAs ->
            if (saveAs != null) saveWallType(saveAs, layers)
            onOk(layers)
        }.show()
    }

    /** C14.2: a wall type of the person's own, kept in `palette.user.json` with the rest of their palette. */
    private fun saveWallType(name: String, layers: List<WallLayer>) {
        worker.execute {
            val file = PaletteModel.userFile(this)
            val done = runCatching {
                val text = WallLayers.putUserType(if (file.isFile) file.readText() else null, name, layers)
                PaletteModel.importUser(this, text.toByteArray(Charsets.UTF_8)).getOrThrow()
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                done.onSuccess { showBanner(getString(R.string.ifc_layers_saved, name)) }
                    .onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** C14.2: new layers (or a new thickness) for the selected wall; its joins and openings follow. */
    private fun askWallLayers(guid: String) {
        val ed = ifcEditor ?: return
        worker.execute {
            PaletteModel.load(this, AppLanguage.current)
            val pal = readWallPalette()
            val got = ed.read("quick_report") { put("guid", guid) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { q ->
                    editLayers(getString(R.string.ifc_wall_layers), WallLayers.fromReport(q), pal) { layers ->
                        val p = JSONObject().put("layers", WallLayers.toParams(layers))
                        runEdit(getString(R.string.ifc_wall_layers)) { it.edit(guid, "set_wall_layers", p) }
                    }
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** C14.4: rooms from the walls of a storey; rooms of another program are taken over only when the person says so. */
    private fun askSpaces() {
        val guids = storeys.map { it.guid }
        if (guids.isEmpty()) {
            makeSpaces(null, false)
            return
        }
        askIfc(
            getString(R.string.ifc_spaces),
            listOf(FormField("storey", getString(R.string.ifc_f_storey), FormField.Kind.CHOICE, guids[0], guids, storeys.map { storeyText(it) })),
            getString(R.string.ed_add)
        ) { p -> makeSpaces(p.optString("storey"), false) }
    }

    private fun makeSpaces(storey: String?, adopt: Boolean) {
        val p = JSONObject().put("lang", AppLanguage.current).put("adopt", adopt)
        if (storey != null) p.put("storey", storey)
        val ed = ifcEditor ?: return
        if (adopt || storey == null) {
            runEdit(getString(R.string.ifc_spaces)) { it.edit(null, "add_spaces", p) }
            return
        }
        worker.execute {
            // spaces of another program on the storey: their number is the spaces less the derived ones
            val foreign = ed.read("spaces_detect") { put("storey", storey) }.getOrNull()?.let { it.optInt("spaces") - it.optInt("derived") } ?: 0
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                if (foreign > 0) {
                    AlertDialog.Builder(this)
                        .setMessage(R.string.ifc_spaces_adopt)
                        .setPositiveButton(R.string.ifc_spaces_adopt_ok) { _, _ -> makeSpaces(storey, true) }
                        .setNegativeButton(R.string.s0134, null)
                        .show()
                } else {
                    runEdit(getString(R.string.ifc_spaces)) { it.edit(null, "add_spaces", p) }
                }
            }
        }
    }

    private fun askBoundary() = askIfc(
        getString(R.string.ifc_boundary),
        listOf(pt("start", R.string.ifc_f_p1, "0, 0"), pt("end", R.string.ifc_f_p2, "3, 0")),
        getString(R.string.ed_add)
    ) { p -> runEdit(getString(R.string.ifc_boundary)) { it.edit(null, "add_boundary", p) } }

    private fun askSplit(wall: String) = askIfc(
        getString(R.string.ifc_split_wall),
        listOf(num("at", R.string.ifc_f_split_at, "1")),
        getString(R.string.ed_apply)
    ) { p -> runEdit(getString(R.string.ifc_split_wall)) { it.edit(wall, "split_wall", p) } }

    /** C14.7: the storey that new elements go on, copied above (or under) with its elements and rooms. */
    private fun askDuplicateStorey() {
        val st = storeyGuid() ?: return
        askIfc(
            getString(R.string.ifc_duplicate_storey),
            listOf(
                FormField("above", getString(R.string.ifc_f_above), FormField.Kind.FLAG, "true"),
                FormField("shift_above", getString(R.string.ifc_f_shift_above), FormField.Kind.FLAG, "true"),
                choice("systems", R.string.ifc_f_systems_copy, listOf("same" to R.string.list_systems_same, "new" to R.string.list_systems_new)),
            ),
            getString(R.string.ed_apply)
        ) { p -> runEdit(getString(R.string.ifc_duplicate_storey)) { it.edit(st, "duplicate_storey", p) } }
    }

    private fun askRoomSlab(space: String) {
        val outlines = listOf("inner" to R.string.list_outline_inner, "axes" to R.string.list_outline_axes, "outer" to R.string.list_outline_outer)
        askIfc(
            getString(R.string.ifc_room_slab),
            listOf(
                choice("outline", R.string.ifc_f_outline_pick, outlines, "outer"),
                choice("at", R.string.ifc_f_slab_at, listOf("floor" to R.string.list_at_floor, "ceiling" to R.string.list_at_ceiling)),
                num("thickness", R.string.ifc_f_thickness, "0.2"),
            ),
            getString(R.string.ed_apply)
        ) { p -> runEdit(getString(R.string.ifc_room_slab)) { it.edit(null, "add_slab", p.put("space", space)) } }
    }

    private fun askRoomCovering(space: String) {
        askIfc(
            getString(R.string.ifc_room_covering),
            listOf(choice("kind", R.string.ifc_f_covering_kind, listOf("FLOORING" to R.string.list_flooring, "CEILING" to R.string.list_ceiling))),
            getString(R.string.ed_apply)
        ) { p -> runEdit(getString(R.string.ifc_room_covering)) { it.edit(null, "add_covering", p.put("space", space)) } }
    }

    /** C15.3: the numbers of a stair against the norms (Thailand or Russia), in a short list. */
    private fun showStairMeasure(guid: String, norms: String? = null) {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = ed.read("stair_measure") {
                put("target", guid)
                norms?.let { put("norms", it) }
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { r ->
                    if (!r.optBoolean("measured", false)) {
                        showBanner(getString(R.string.ifc_stair_not_measured))
                        return@onSuccess
                    }
                    val lines = ArrayList<String>()
                    lines += getString(R.string.ifc_stair_numbers, r.optInt("risers"), r.optInt("treads"),
                        DrawingUnits.number(r.optJSONArray("riser_heights")?.optDouble(0) ?: 0.0, 3), DrawingUnits.number(r.optDouble("going"), 3),
                        DrawingUnits.number(r.optDouble("width"), 2))
                    // a model of Sikkatu, or of another program: the steps were found in the body of the stair
                    if (r.optString("from") == "body") lines += getString(R.string.ifc_stair_from_body)
                    if (r.optString("layout") == "winding") lines += getString(R.string.ifc_stair_winding)
                    r.optJSONObject("headroom")?.let { lines += getString(R.string.ifc_stair_headroom, DrawingUnits.number(it.optDouble("least"), 2)) }
                    val arr = r.optJSONObject("arrival")
                    if (arr != null && arr.optBoolean("storey_above")) {
                        lines += getString(if (arr.optBoolean("free") && arr.optBoolean("slab_opening")) R.string.ifc_stair_arrival_ok else R.string.ifc_stair_arrival_bad)
                    }
                    if (r.optBoolean("targets_not_set")) {
                        lines += getString(R.string.ifc_stair_no_norms)
                    } else {
                        val country = mapOf("th" to R.string.list_norms_th, "ru" to R.string.list_norms_ru)[r.optString("norms")]
                        if (country != null) lines += getString(R.string.ifc_stair_norms, getString(country))
                        val bad = r.optJSONArray("not_met") ?: JSONArray()
                        if (bad.length() == 0) lines += getString(R.string.ifc_stair_norms_met)
                        for (i in 0 until bad.length()) lines += "\u26A0 " + normText(bad.getJSONObject(i))
                    }
                    AlertDialog.Builder(this)
                        .setTitle(R.string.ifc_stair_measure)
                        .setMessage(lines.joinToString("\n"))
                        .setPositiveButton(android.R.string.ok, null)
                        .setNeutralButton(getString(R.string.ifc_stair_norms_th)) { _, _ -> showStairMeasure(guid, "th") }
                        .setNegativeButton(getString(R.string.ifc_stair_norms_ru)) { _, _ -> showStairMeasure(guid, "ru") }
                        .show()
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** What a norm asks and what the stair has (`{target, value, limit}` of `stair_measure`), in words. */
    private fun normText(b: JSONObject): String {
        val value = b.optDouble("value")
        val limit = b.optDouble("limit")
        val label = when (b.optString("target")) {
            "max_riser" -> R.string.stair_max_riser
            "max_riser_spread" -> R.string.stair_max_riser_spread
            "min_going" -> R.string.stair_min_going
            "min_width" -> R.string.stair_min_width
            "max_flight_rise" -> R.string.stair_max_flight_rise
            "min_headroom" -> R.string.stair_min_headroom
            // the core has the slope as rise over run, a person reads it as 1:1.25
            "max_slope" -> return getString(R.string.stair_max_slope, "1:" + DrawingUnits.number(1.0 / value, 2), "1:" + DrawingUnits.number(1.0 / limit, 2))
            else -> return "${b.optString("target")}: ${b.opt("value")} / ${b.opt("limit")}"
        }
        return getString(label, DrawingUnits.number(value, 3), DrawingUnits.number(limit, 3))
    }

    /** C15.4: equal risers for the storey and the norms of a country, a layout; a stair that does not fit says why. */
    private fun askStairFit(guid: String) {
        val layouts = listOf("straight" to R.string.list_stair_straight, "l" to R.string.list_stair_l, "u" to R.string.list_stair_u)
        askIfc(
            getString(R.string.ifc_stair_fit),
            listOf(
                choice("norms", R.string.ifc_f_norms, listOf("th" to R.string.list_norms_th, "ru" to R.string.list_norms_ru)),
                choice("layout", R.string.ifc_f_layout, layouts),
                choice("turn", R.string.ifc_f_turn, listOf("left" to R.string.list_turn_left, "right" to R.string.list_turn_right)),
                num("width", R.string.ifc_f_width, "1.0"),
                FormField("max_length", getString(R.string.ifc_f_max_length), FormField.Kind.TEXT, ""),
            ),
            getString(R.string.ed_apply)
        ) { p ->
            val ml = p.optString("max_length").replace(',', '.').toDoubleOrNull()
            p.remove("max_length")
            if (ml != null) p.put("max_length", ml)
            runEdit(getString(R.string.ifc_stair_fit)) { it.edit(guid, "stair_fit", p) }
        }
    }

    /** The notes of the model lie beside its file, and not beside the copy that this screen has opened. */
    private fun noteBook(): NoteBook? = intent.data?.let { NoteBook(session, NoteBook.fileOf(this, it, binding.titleText.text.toString()), unit = null) }

    /** C19: a note on the element [guid], kept beside the model (BCF), with a picture of the element. */
    private fun askNote(guid: String) {
        val book = noteBook() ?: return
        noteOpened = true
        startActivity(NoteActivity.of(this, book, JSONObject().put("guids", JSONArray().put(guid)).put("snapshot", true)))
    }

    private fun openNote(guid: String) {
        noteOpened = true
        startActivity(NoteActivity.open(this, noteBook() ?: return, guid))
    }

    /** The person has gone to the screen of a note from here. */
    private var noteOpened = false

    /** The next tap says which element a new note is about. */
    private var asksForNote = false

    /** A new note from the list: on the selected element, or on the one that is touched next. */
    private fun newNote() {
        selectedGuid()?.let { return askNote(it) }
        stopMeasure()
        endLive()
        endLaying()
        hideEditPanel()
        asksForNote = true
        binding.glView.throughPins = true
        showBanner(getString(R.string.nt_touch_element))
        showTapBar(listOf(TapBar.Button(R.string.s0134, CadUi.Look.DANGER) { stopTaps() }))
    }

    private fun noteOn(id: Int) {
        val guid = loaded?.mesh?.guidOf(id) ?: return // beside the model: the person tries again
        stopTaps()
        askNote(guid)
    }

    /** The notes that are done are in the list too. */
    private var allNotes = false

    private fun renderNotesPanel() {
        val sc = binding.sideContent
        sc.removeAllViews()
        NoteList(this, go = { n -> showNote(n.guid) }, open = { n -> openNote(n.guid) })
            .fill(sc, notes.map { SheetNote.of(it) }, allNotes, R.string.ifc_notes_none, ::newNote) {
                allNotes = it
                renderNotesPanel()
            }
        val book = noteBook() ?: return
        if (notes.isEmpty()) return
        sc.newGroup()
        sc.addView(tool(R.string.nt_share) { NotesOut.ask(this, worker, book, { file, _ -> askWhere(file, ".bcf") }) { showBanner(DrawingEditor.message(it)) } })
    }

    /** The element of a note is selected, whatever was hidden before; a note on nothing that is here is opened. */
    private fun showNote(guid: String) {
        val on = guidsOf(notes.firstOrNull { it.optString("guid") == guid }?.optJSONArray("guids"))
        val id = on.firstNotNullOfOrNull { loaded?.mesh?.idOf(it) } ?: return openNote(guid)
        viewerLook.reveal(on)
        select(id)
        if (freeWidth() < dp(LEAST_FREE_DP)) hideEditPanel()
        loaded?.mesh?.element(id)?.let { e -> binding.glView.keepInSight(DoubleArray(3) { 0.5 * (e.lo[it] + e.hi[it]) }) }
    }

    /** The notes of the model as they were last read, and what the core calls that state of their file. */
    private var notes: List<JSONObject> = emptyList()
    private var notesStamp: String? = null

    /** Reads the notes if somebody has changed them: an agent, the screen of a note that the person comes [back] from. */
    private fun readNotes(back: Boolean = false) {
        val ed = ifcEditor ?: return
        val had = notesStamp
        worker.execute {
            val got = ed.read("notes") { had?.let { put("stamp", it) } }
            runOnUiThread {
                if (isDestroyed || ifcEditor !== ed) return@runOnUiThread
                val listed = panelKind == PanelKind.NOTES && binding.sidePanel.visibility == View.VISIBLE
                got.onSuccess { r ->
                    if (r.optBoolean("same")) return@onSuccess
                    notes = r.optJSONArray("notes")?.let { a -> List(a.length()) { a.getJSONObject(it) } }.orEmpty()
                    notesStamp = r.optString("stamp")
                    pinNotes()
                    // the note is written or deleted: the red of its element would look like a mark of it
                    if (back) clearSelection()
                    if (listed) renderNotesPanel()
                }.onFailure { if (listed) showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** C14.2: the layers of walls as bands of the cut of the section, from the core. */
    private fun loadBands(l: Viewer3dLoader.Loaded) {
        val ed = ifcEditor
        if (l.kind != "ifc" || ed == null) {
            binding.glView.setBands(null)
            return
        }
        worker.execute {
            val packed = ed.read("section_bands").getOrNull()?.let { r -> SectionBands.pack(r, l.mesh.centre) { g -> l.mesh.idOf(g) } }
            runOnUiThread { if (!isDestroyed && loaded === l) binding.glView.setBands(packed) }
        }
    }

    /** What a program asked to see of the loads or of the results (`loads` and `results` of `show`), until the model is there. */
    private var askedBeside: Pair<String, String>? = null

    /** The screen of the `loads` or of the `results` that SIKKATU writes beside a model. */
    private fun showBeside(what: String, asked: String? = null) =
        HouseFileActivity.start(this, what, session, intent.getStringExtra(EXTRA_TITLE).orEmpty(), intent.data, asked)

    /** The button of each is there when its file lies beside the model, one that cannot be read or that SIKKATU left out too: its screen says why. */
    private fun findBeside(l: Viewer3dLoader.Loaded) {
        if (l.kind != "ifc" || l.mesh.isEmpty) return
        askedBeside?.let { (what, asked) -> showBeside(what, asked) }
        askedBeside = null
        val id = session
        worker.execute {
            val there = listOf("loads", "results").filter { what -> CadBridge.call(id, JSONObject().put("op", what)).fold({ true }, { "code=not_found" !in it.message.orEmpty() || LEFT_OUT in it.message.orEmpty() }) }
            runOnUiThread {
                if (isDestroyed || loaded !== l) return@runOnUiThread
                beside = there
                showBesideButtons()
            }
        }
    }

    private var beside: List<String> = emptyList()

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        showBesideButtons()
    }

    /** A phone held upright has no room for both: the results stand there, and their screen leads on to the loads. */
    private fun showBesideButtons() {
        val both = beside.size < 2 || resources.configuration.screenWidthDp >= 600
        binding.btnLoads.visibility = if ("loads" in beside && both) View.VISIBLE else View.GONE
        binding.btnResults.visibility = if ("results" in beside) View.VISIBLE else View.GONE
    }

    /** C19: a numbered pin on the elements of each open note, like on a drawing; a tap opens the note. */
    private fun pinNotes() {
        val l = loaded ?: return
        val pins = notes.filter { it.optString("status") != "resolved" }.groupBy { guidsOf(it.optJSONArray("guids")).toSet() }.flatMap { (guids, same) ->
            val on = guids.mapNotNull { g -> l.mesh.idOf(g)?.let { l.mesh.element(it) } }
            if (on.isEmpty()) return@flatMap emptyList()
            // the boxes of the elements are in the frame of the mesh (its centre at 0), as the pins are
            val lo = DoubleArray(3) { k -> on.minOf { it.lo[k].toDouble() } }
            val hi = DoubleArray(3) { k -> on.maxOf { it.hi[k].toDouble() } }
            // one stands in the middle, several of one element beside each other along it
            val along = (0..2).maxBy { hi[it] - lo[it] }
            same.mapIndexed { i, n ->
                OverlayItem.Pin(DoubleArray(3) { k -> lo[k] + (hi[k] - lo[k]) * if (k == along) (i + 1.0) / (same.size + 1) else 0.5 }, n.optInt("n"), n.optString("guid"))
            }
        }
        binding.glView.setPins(pins, ::openNote)
    }

    /** C14.6: the numbers of the selected element in a short list. */
    private fun showQuickReport(guid: String) {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = ed.read("quick_report") { put("guid", guid) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { q ->
                    AlertDialog.Builder(this)
                        .setTitle(q.optString("name").ifEmpty { q.optString("class") })
                        .setMessage(QuickReport.lines(q) { id, args -> getString(id, *args) }.joinToString("\n"))
                        .setPositiveButton(android.R.string.ok, null)
                        .show()
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    private fun askSlab() = askIfc(
        getString(R.string.ifc_add_slab),
        listOf(
            FormField("points", getString(R.string.ifc_f_outline), FormField.Kind.POINTS, "0, 0\n5, 0\n5, 4\n0, 4"),
            num("thickness", R.string.ifc_f_thickness, "0.2")
        ),
        getString(R.string.ed_add)
    ) { p -> runEdit(getString(R.string.ifc_add_slab)) { it.edit(null, "add_slab", p) } }

    private fun askColumn() = askIfc(
        getString(R.string.ifc_add_column),
        listOf(
            pt("at", R.string.ifc_f_at, "0, 0"), num("width", R.string.ifc_f_width, "0.3"),
            num("depth", R.string.ifc_f_depth, "0.3"), num("height", R.string.ifc_f_height, "3"),
            FormField("round", getString(R.string.ifc_f_round), FormField.Kind.FLAG, "false")
        ),
        getString(R.string.ed_add)
    ) { p -> runEdit(getString(R.string.ifc_add_column)) { it.edit(null, "add_column", p) } }

    private fun askBeam() = askIfc(
        getString(R.string.ifc_add_beam),
        listOf(
            pt3("start", R.string.ifc_f_b1, "0, 0, 3"), pt3("end", R.string.ifc_f_b2, "5, 0, 3"),
            num("width", R.string.ifc_f_width, "0.2"), num("depth", R.string.ifc_f_depth, "0.4")
        ),
        getString(R.string.ed_add)
    ) { p -> runEdit(getString(R.string.ifc_add_beam)) { it.edit(null, "add_beam", p) } }

    private fun askOpening(wall: String, action: String, title: Int) {
        val fields = mutableListOf(
            num("at", R.string.ifc_f_offset, "1"), num("width", R.string.ifc_f_width, "0.9"),
            num("height", R.string.ifc_f_height, "2.1"), num("sill", R.string.ifc_f_sill, if (action == "add_window") "0.9" else "0")
        )
        // C15.2: how the door opens; the first (empty) choice writes nothing
        val kinds = DoorKinds.labels(this)
        if (action == "add_door") {
            fields.add(FormField("kind", getString(R.string.ifc_f_door_kind), FormField.Kind.CHOICE, "", listOf("") + kinds.map { it.second }))
            fields.add(txt("kind_name", R.string.ifc_f_door_kind_name, ""))
        }
        askIfc(getString(title), fields, getString(R.string.ed_add)) { p ->
            if (action == "add_door") {
                val shown = p.optString("kind")
                val kind = kinds.firstOrNull { it.second == shown }?.first
                if (kind == null) p.remove("kind") else p.put("kind", kind)
                if (kind != "userdefined" || p.optString("kind_name").isBlank()) p.remove("kind_name")
            }
            runEdit(getString(title)) { it.edit(wall, action, p) }
        }
    }

    private fun askSlide(guid: String) = askIfc(
        getString(R.string.ifc_slide),
        listOf(num("along", R.string.ifc_f_along, "0.5"))
    ) { p -> runEdit(getString(R.string.ifc_slide)) { it.edit(guid, "slide", p) } }

    /** An empty field keeps that size as it is. */
    private fun askResize(guid: String) = askIfc(
        getString(R.string.ifc_resize_opening),
        listOf(
            num("width", R.string.ifc_f_width, ""), num("height", R.string.ifc_f_height, ""), num("sill", R.string.ifc_f_sill, "")
        )
    ) { p -> runEdit(getString(R.string.ifc_resize_opening)) { it.edit(guid, "resize_opening", p) } }

    private fun askAcross(guid: String) = askIfc(
        getString(R.string.ifc_move_normal),
        listOf(num("by", R.string.ifc_f_across, "0.1"))
    ) { p -> runEdit(getString(R.string.ifc_move_normal)) { it.edit(guid, "move_normal", p) } }

    private fun askMove(guid: String) = askIfc(
        getString(R.string.ed_move),
        listOf(num("dx", R.string.ifc_f_dx, "0"), num("dy", R.string.ifc_f_dy, "0"), num("dz", R.string.ifc_f_dz, "0"))
    ) { p -> runEdit(getString(R.string.ed_move)) { it.edit(guid, "move", p) } }

    private fun askRotate(guid: String) = askIfc(
        getString(R.string.ed_rotate),
        listOf(num("deg", R.string.ed_deg, "90"), pt("about", R.string.ed_about, ""))
    ) { p -> runEdit(getString(R.string.ed_rotate)) { it.edit(guid, "rotate", p) } }

    private fun askClone(guid: String) = askIfc(
        getString(R.string.ifc_clone),
        listOf(
            num("dx", R.string.ifc_f_dx, "1"), num("dy", R.string.ifc_f_dy, "0"), num("dz", R.string.ifc_f_dz, "0"),
            FormField("count", getString(R.string.ed_count), FormField.Kind.INT, "1")
        )
    ) { p -> runEdit(getString(R.string.ifc_clone)) { it.edit(guid, "clone", p) } }

    private fun askRename(guid: String) = askIfc(
        getString(R.string.ifc_set_name),
        listOf(txt("value", R.string.ed_f_name, ""))
    ) { p -> runEdit(getString(R.string.ifc_set_name)) { it.edit(guid, "set_attr", p.put("name", "Name")) } }

    /**
     * A new property (or a new value of one, by its set and name): the type of the value is chosen in the form. The
     * default set has no standard name (Pset_*), so a new property can go into it (see [PropertyText.standardSet]).
     */
    private fun askProp(guid: String, pset: String = "Custom_Properties") = askIfc(
        getString(R.string.ifc_set_prop),
        listOf(
            txt("pset", R.string.ifc_f_pset, pset),
            txt("name", R.string.ifc_f_prop, ""),
            FormField(
                "type", getString(R.string.ifc_f_value_type), FormField.Kind.CHOICE, NEW_PROP_TYPES[0].first,
                NEW_PROP_TYPES.map { it.first }, NEW_PROP_TYPES.map { (type, word) -> "${getString(word)} ($type)" },
            ),
            txt("value", R.string.ifc_f_value, ""),
        )
    ) { p ->
        val type = p.optString("type", NEW_PROP_TYPES[0].first).uppercase(Locale.ROOT)
        val input = PropertyText.inputOf(type) ?: PropertyText.Input.TEXT
        val value = PropertyText.valueOf(input, p.optString("value"))
        when {
            p.optString("name").isBlank() || p.optString("pset").isBlank() -> showBanner(getString(R.string.prop_name_needed))
            value == null -> showBanner(getString(R.string.prop_value_not_of, p.optString("value"), p.optString("type")))
            else -> {
                p.put("type", type).put("value", value)
                runEdit(getString(R.string.ifc_set_prop)) { it.edit(guid, "set_prop", p) }
            }
        }
    }

    /**
     * A value of a standard set of IFC (`Pset_*`, `Qto_*`): the set (all that apply to the element, or [only] that one),
     * then its property, then the value in the box its kind asks for: one of the allowed values, yes or no, a number,
     * a range, a list or text. The core checks it against the definition of the set.
     */
    private fun askStandardProp(guid: String, only: String? = null) {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = ed.read("standard_sets") { put("guid", guid) }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onFailure { showBanner(DrawingEditor.message(it)) }.onSuccess { d ->
                    val arr = d.optJSONArray("sets") ?: JSONArray()
                    val sets = List(arr.length()) { arr.getJSONObject(it) }.filter { only == null || it.optString("name") == only }
                    when {
                        sets.isEmpty() -> showBanner(getString(R.string.prop_std_none, only ?: ""))
                        sets.size == 1 -> askStandardProperty(guid, sets[0])
                        else -> {
                            val names = sets.map { it.optString("name") }
                            askIfc(getString(R.string.ifc_std_prop), listOf(FormField("set", getString(R.string.ifc_f_std_set), FormField.Kind.CHOICE, names[0], names)), getString(R.string.ed_next)) { p ->
                                sets.firstOrNull { it.optString("name") == p.optString("set") }?.let { askStandardProperty(guid, it) }
                            }
                        }
                    }
                }
            }
        }
    }

    private fun askStandardProperty(guid: String, set: JSONObject) {
        val all = set.optJSONArray("properties") ?: JSONArray()
        val props = List(all.length()) { all.getJSONObject(it) }.filter { it.optString("kind") !in setOf("table", "reference", "complex") }
        if (props.isEmpty()) return
        val label = { p: JSONObject -> listOfNotNull(p.optString("name"), p.optString("type").ifEmpty { null } ?: p.optString("kind")).joinToString(" · ") }
        val labels = props.map(label)
        val setName = set.optString("name")
        askIfc(setName, listOf(FormField("prop", getString(R.string.ifc_f_std_prop), FormField.Kind.CHOICE, labels[0], labels)), getString(R.string.ed_next)) { p ->
            val prop = props.getOrNull(labels.indexOf(p.optString("prop"))) ?: return@askIfc
            askStandardValue(guid, setName, prop)
        }
    }

    private fun askStandardValue(guid: String, setName: String, prop: JSONObject) {
        val name = prop.optString("name")
        val kind = prop.optString("kind")
        val measure = prop.optString("type").ifEmpty { PropertyText.quantityMeasure(kind) ?: "IFCLABEL" }
        val input = PropertyText.inputOf(measure) ?: PropertyText.Input.TEXT
        val values = prop.optJSONArray("values")?.let { a -> List(a.length()) { a.optString(it) } } ?: emptyList()
        val fields = when {
            kind == "enumerated" && values.isNotEmpty() -> listOf(FormField("value", name, FormField.Kind.CHOICE, values[0], values))
            kind == "bounded" -> listOf(txt("lower", R.string.ifc_f_lower, ""), txt("upper", R.string.ifc_f_upper, ""))
            input == PropertyText.Input.FLAG -> listOf(FormField("value", name, FormField.Kind.FLAG, "false"))
            else -> listOf(txt("value", R.string.ifc_f_value, ""))
        }
        askIfc("$setName · $name", fields, getString(R.string.ed_apply)) { p ->
            val value: Any? = when {
                kind == "enumerated" -> p.optString("value")
                kind == "bounded" -> JSONObject().apply {
                    PropertyText.valueOf(input, p.optString("lower"))?.takeIf { p.optString("lower").isNotBlank() }?.let { put("lower", it) }
                    PropertyText.valueOf(input, p.optString("upper"))?.takeIf { p.optString("upper").isNotBlank() }?.let { put("upper", it) }
                }
                kind == "list" -> JSONArray().apply { p.optString("value").split(';').map { it.trim() }.filter { it.isNotEmpty() }.forEach { v -> PropertyText.valueOf(input, v)?.let { put(it) } } }
                input == PropertyText.Input.FLAG -> p.optBoolean("value", false)
                else -> PropertyText.valueOf(input, p.optString("value"))
            }
            if (value == null) {
                showBanner(getString(R.string.prop_value_not_of, p.optString("value"), measure))
                return@askIfc
            }
            val q = JSONObject().put("pset", setName).put("name", name).put("value", value)
            runEdit(getString(R.string.prop_change_of, name)) { it.edit(guid, "set_prop", q) }
        }
    }

    /** Another type for the element: one of those that the model has for its class, by their names. */
    private fun askRetype(guid: String) {
        val cls = selectedClass
        val now = selectedType
        listed({ it.types() }) { all ->
            val types = IfcEditor.typesFor(cls, all)
            val at = types.indexOfFirst { it.guid == now }
            if (types.size <= (if (at < 0) 0 else 1)) showBanner(getString(R.string.ifc_no_other_type))
            else chooseOne(R.string.ifc_retype, IfcEditor.namesOf(types), at) { i ->
                runEdit(getString(R.string.ifc_retype)) { it.edit(guid, "retype", JSONObject().put("type_guid", types[i].guid)) }
            }
        }
    }

    /** Another storey for the element, from the list of the storeys of the model. */
    private fun askStoreyOf(guid: String) {
        val now = selectedStorey
        listed({ it.storeys() }) { all ->
            val at = all.indexOfFirst { it.guid == now }
            if (all.size <= (if (at < 0) 0 else 1)) showBanner(getString(R.string.ifc_no_other_storey))
            else chooseOne(R.string.ifc_assign_storey, all.map { storeyText(it) }, at) { i ->
                runEdit(getString(R.string.ifc_assign_storey)) { it.edit(guid, "assign_storey", JSONObject().put("storey_guid", all[i].guid)) }
            }
        }
    }

    /** Asks the model for a list ([read], on the worker) and goes on with it on the screen. */
    private fun <T> listed(read: (IfcEditor) -> Result<List<T>>, then: (List<T>) -> Unit) {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = read(ed)
            runOnUiThread {
                if (isDestroyed || ifcEditor !== ed) return@runOnUiThread
                got.onSuccess(then).onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
    }

    /** Write the model from the session to a file of the app (the library reads it back and compares), then the user chooses where it goes. */
    private fun saveIfc(ed: IfcEditor) {
        val out = PendingExport.file(this, "$EXPORT_NAME.ifc")
        setControlsEnabled(false)
        worker.execute {
            val holds = revisionOf(ed)
            val saved = ed.save(out.absolutePath)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                setControlsEnabled(true)
                saved.onSuccess { reply ->
                    showBanner(getString(R.string.ifc_saved_ok, reply.optInt("entities_after"), reply.optInt("guids")))
                    askWhere(PendingExport(out, holds), ".ifc")
                }.onFailure { showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    /** The state that a file written next will hold. Asked before the file is: an edit that comes between is not taken for saved. */
    private fun revisionOf(ed: IfcEditor): PendingExport.Revision? =
        ed.status().getOrNull()?.let { PendingExport.Revision(ed.session, it.rev) }

    /**
     * The file of a model of the app's own: one that "New 3D model" made in the app's Drawings folder (opened from the
     * recent list as a file). Its edits are written back into it ("Save", leaving the viewer, the viewer going to the
     * background); any other file is only written where the person chooses ("Save as IFC").
     */
    private fun ownModel(): File? {
        val u = uriText?.let { android.net.Uri.parse(it) } ?: return null
        if (u.scheme != "file" || apiFile != null) return null
        val f = u.path?.let { File(it) } ?: return null
        if (!f.name.endsWith(".ifc", ignoreCase = true) || !f.isFile) return null
        return runCatching {
            val dir = FileLibraryStore(this).drawingsDirectory().canonicalPath + File.separator
            f.canonicalFile.takeIf { it.path.startsWith(dir) }
        }.getOrNull()
    }

    /** The person asked for the write into the model's own file, and hears of it. */
    private var tellSaved = false

    /**
     * Writes the edits into the model's own file (see [ownModel]). The person goes on meanwhile: the writer takes the model as
     * it is when its turn comes ([Keeper]), so of several writes that wait only one is made.
     */
    private fun saveOwn(quiet: Boolean) {
        val ed = ifcEditor
        val file = ownModel()
        if (ed == null || file == null || !dirty) return
        if (!quiet) tellSaved = true
        Keeper.write("own:${file.path}") {
            val holds = revisionOf(ed)
            val saved = ed.save(file.absolutePath)
            runOnUiThread {
                saved.onSuccess {
                    heldByFile(holds)
                    if (tellSaved && !isDestroyed) showBanner(getString(R.string.ifc_saved_here, file.name))
                }.onFailure {
                    if (!isDestroyed) showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it)))
                }
                tellSaved = false
            }
        }
    }

    /**
     * "Save" for a model that came from an exchange folder: next to the source as `NAME.edited.ifc`, with the passport
     * `NAME.edited.json`. The source stays as it was, and so do edits saved another day: these go beside them under the
     * next number ([ExchangeInbox.saveName]).
     */
    private fun saveIfcNext(ed: IfcEditor) {
        val dir = ApiRuntime.apiDir(this)
        val before = known ?: return
        val version = ApiRuntime.appVersion(this)
        setControlsEnabled(false)
        worker.execute {
            val name = ExchangeInbox.saveName(dir, before)
            val target = File(dir, name)
            target.parentFile?.mkdirs() // the folder may be gone by now: the edits are not
            val holds = revisionOf(ed)
            val saved = ed.save(target.absolutePath, passport = true, appVersion = version)
            if (saved.isSuccess) {
                known = ExchangeInbox.Known.of(dir, name)
                ExchangeInbox.markSeen(dir, name, ApiRuntime.seen(this)) // the person's own file is not "new"
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                setControlsEnabled(true)
                saved.onSuccess { reply ->
                    heldByFile(holds)
                    // a house of SIKKATU: which edits it makes again by itself, and which it only lists
                    EditOutcome.fate(reply) { id, args -> getString(id, *args) }?.let { AlertDialog.Builder(this).setTitle(R.string.cc_fate).setMessage(it).setPositiveButton(android.R.string.ok, null).show() }
                    val earlier = ExchangeInbox.earlierEdits(dir, name, before)
                    showBanner(if (earlier == null) getString(R.string.save_next_done, name) else getString(R.string.save_next_beside, name, earlier))
                }.onFailure { showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    private fun guardLeave(proceed: () -> Unit) {
        if (!dirty) {
            proceed()
            return
        }
        // a model of the app's own is saved where it lies, then the viewer goes; if that fails the question comes
        if (ownModel() != null && ifcEditor != null) {
            saveOwn(quiet = false)
            Keeper.after { runOnUiThread { if (!isDestroyed) if (dirty) askLeave(proceed) else proceed() } }
            return
        }
        askLeave(proceed)
    }

    private fun askLeave(proceed: () -> Unit) {
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.ed_unsaved_title))
            .setMessage(getString(R.string.ed_unsaved_text))
            .setPositiveButton(getString(R.string.ed_leave)) { _, _ ->
                uriText?.let { Backups.drop(this, it) } // the person gave the edits up
                proceed()
            }
            .setNegativeButton(getString(R.string.ed_stay), null)
            .show()
    }

    // ------------------------------------------------------------------ agent view and frame rate

    /** [asScreen]: render from the camera on the screen; otherwise the agent's usual isometric view. */
    private fun showAgentView(asScreen: Boolean = false) {
        val l = loaded ?: return
        val sid = session
        val look = viewerLook.forView()
        val guid = if (l.kind == "ifc") l.mesh.guidOf(selectedId) else null
        setControlsEnabled(false)
        binding.statsText.text = getString(R.string.viewer_agent_busy)
        fun render(camera: CameraView?) {
            worker.execute {
                val r = Viewer3dLoader.agentView(sid, look, guid, camera)
                runOnUiThread {
                    if (isDestroyed) return@runOnUiThread
                    setControlsEnabled(true)
                    updateStats()
                    r.onSuccess { showAgentDialog(it, asScreen) }
                        .onFailure { showBanner(getString(R.string.agent_view_failed, DrawingEditor.message(it))) }
                }
            }
        }
        if (asScreen) binding.glView.cameraWorld(l.mesh.centre) { render(it) } else render(null)
    }

    private fun showAgentDialog(v: Viewer3dLoader.AgentView, asScreen: Boolean) {
        val bitmap = BitmapFactory.decodeByteArray(v.png, 0, v.png.size)
        if (bitmap == null) {
            showBanner(getString(R.string.agent_view_failed, "PNG"))
            return
        }
        val image = ImageView(this).apply {
            setImageBitmap(bitmap)
            adjustViewBounds = true
            scaleType = ImageView.ScaleType.FIT_CENTER
        }
        val kind = getString(if (asScreen) R.string.agent_view_kind_screen else R.string.agent_view_kind_iso)
        val info = TextView(this).apply {
            text = getString(R.string.agent_view_info, "${v.width} x ${v.height}", v.ms) + " · " + kind
            setTextColor(getColor(R.color.panelTextSecondary))
            setPadding(0, dp(8), 0, 0)
        }
        var dialog: AlertDialog? = null
        // The other view: the agent's own (isometric) or the one the person is looking at.
        val otherLabel = if (asScreen) R.string.agent_view_iso else R.string.agent_view_screen
        val other = CadUi.pill(this, getString(otherLabel), CadUi.Look.NORMAL, ButtonGlyphs.of(otherLabel)) {
            dialog?.dismiss()
            showAgentView(!asScreen)
        }
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(8), dp(16), 0)
            addView(image, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(info)
            addView(other, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).also { it.topMargin = dp(8) })
        }
        dialog = AlertDialog.Builder(this)
            .setTitle(R.string.agent_view_title)
            .setView(box)
            .setPositiveButton(android.R.string.ok, null)
            .show()
    }

    private fun runFpsTest() {
        val l = loaded ?: return
        setControlsEnabled(false)
        binding.statsText.text = getString(R.string.viewer_fps_running)
        binding.glView.runBenchmark(BENCH_MS) { r ->
            if (isDestroyed) return@runBenchmark
            setControlsEnabled(true)
            updateStats()
            val device = "${Build.MANUFACTURER} ${Build.MODEL} - Android ${Build.VERSION.RELEASE}"
            val model = "${l.mesh.elements.size} el / ${l.mesh.triangleCount} tri / load ${l.loadMs} ms"
            // С28: the time to the first frame and the peak of memory go with the frames, into a file for NOTES.md
            val firstFrameMs = firstFrameMs
            val peak = Measurements.peakMemoryMb()
            val data = org.json.JSONObject()
                .put("file", intent.getStringExtra(EXTRA_TITLE) ?: "")
                .put("elements", l.mesh.elements.size)
                .put("triangles", l.mesh.triangleCount)
                .put("load_ms", l.loadMs)
                .put("first_frame_ms", firstFrameMs)
                .put("peak_memory_mb", peak)
                .put("frames", org.json.JSONObject().put("n", r.frames).put("avg_fps", Math.round(r.averageFps * 10.0) / 10.0)
                    .put("p95_ms", Math.round(r.p95Ms * 10.0) / 10.0).put("max_ms", Math.round(r.worstMs * 10.0) / 10.0))
            val file = runCatching { Measurements.write(File(getExternalFilesDir(null) ?: filesDir, "measurements"), "model", data, device) }
            val text = getString(R.string.fps_result, r.averageFps, r.p95Ms, r.worstMs, r.frames) + "\n" +
                getString(R.string.c28_first_frame, firstFrameMs) + "\n" + getString(R.string.c28_memory, peak) + "\n\n" + device + "\n" + model + "\n" +
                (file.getOrNull()?.let { getString(R.string.c28_written, it.absolutePath) } ?: getString(R.string.c28_not_written))
            AlertDialog.Builder(this)
                .setTitle(R.string.viewer_fps_test)
                .setMessage(text)
                .setPositiveButton(android.R.string.ok, null)
                .show()
        }
    }

    companion object {
        /** A place among the bars is looked at from as near as this, metres. */
        private const val NEAR_BAR = 0.5

        /** How the core begins when the manifest beside the model says why there is no file (`beside.rs`). */
        private const val LEFT_OUT = "msg=SIKKATU left the "

        /** C14.2: which line of a wall is the one drawn, as the core names it, and its label. */
        private val WALL_LINES = listOf(
            "axis" to R.string.ifc_justify_axis,
            "left" to R.string.ifc_justify_left,
            "right" to R.string.ifc_justify_right,
        )

        /** So far above its floor a storey is cut when the section is asked for by a storey, m. */
        private const val PLAN_ABOVE_FLOOR = 1.2

        /** The width of the panel "View", dp. */
        private const val LOOK_WIDTH_DP = 344

        /** Less than this beside a panel is no room for the model or for words. */
        private const val LEAST_FREE_DP = 240
        private const val WALK_BUTTON_DP = 600

        /** The width of the strip of the tools of "Edit" on the right, dp. */
        private const val DOCK_WIDTH_DP = 58

        /** The types a new property may have (the first is the default); the value is typed in as text and converted. */
        private val NEW_PROP_TYPES = listOf(
            "IfcLabel" to R.string.value_label,
            "IfcText" to R.string.value_text,
            "IfcIdentifier" to R.string.value_identifier,
            "IfcReal" to R.string.value_real,
            "IfcInteger" to R.string.value_integer,
            "IfcBoolean" to R.string.value_boolean,
            "IfcLengthMeasure" to R.string.q_length,
            "IfcAreaMeasure" to R.string.q_area,
            "IfcVolumeMeasure" to R.string.q_volume,
            "IfcMassMeasure" to R.string.value_mass,
        )

        /** The classes of a straight piece of a run, which `split_run` cuts for a tee. */
        private val RUN_SEGMENTS = setOf(
            "IfcPipeSegment", "IfcDuctSegment", "IfcCableCarrierSegment", "IfcCableSegment", "IfcFlowSegment",
        )

        /** The kinds of system a new one may be (`IfcDistributionSystemEnum`), the usual ones of a house first. */
        private val SYSTEM_TYPES = listOf(
            "REFRIGERATION" to R.string.sys_refrigeration,
            "DOMESTICCOLDWATER" to R.string.sys_cold_water,
            "DOMESTICHOTWATER" to R.string.sys_hot_water,
            "SEWAGE" to R.string.sys_sewage,
            "DRAINAGE" to R.string.sys_drainage,
            "VENTILATION" to R.string.sys_ventilation,
            "EXHAUST" to R.string.sys_exhaust,
            "AIRCONDITIONING" to R.string.sys_air_conditioning,
            "HEATING" to R.string.sys_heating,
            "ELECTRICAL" to R.string.sys_electrical,
            "LIGHTING" to R.string.sys_lighting,
            "FIREPROTECTION" to R.string.sys_fire_protection,
            "GAS" to R.string.sys_gas,
            "RAINWATER" to R.string.sys_rainwater,
            "DATA" to R.string.sys_data,
        )

        const val EXTRA_TITLE = "com.sikkatu.sikkatucad.viewer3d.TITLE"

        /** The person has already said that the edits of this model that were not saved come back (see [Backups]). */
        const val EXTRA_TAKE_COPY = "com.sikkatu.sikkatucad.viewer3d.TAKE_COPY"
        private const val STATE_POSE = "viewer3d.pose"
        private const val STATE_SELECTED = "viewer3d.selected"
        private const val STATE_SECTION = "viewer3d.section"
        private const val STATE_DIRTY = "viewer3d.dirty"
        private const val STATE_EXPORT = "viewer3d.export"

        /** The name of the files that wait for "Save as" of this screen (see [PendingExport]). */
        private const val EXPORT_NAME = "model"
        private const val STATE_HIGHLIGHT = "viewer3d.highlight"
        private const val STATE_ISOLATE = "viewer3d.isolate"
        private const val STATE_LOOK = "viewer3d.look"

        /** Whether the copies that an earlier process left in the cache are gone (see [openSession]). */
        private val swept = AtomicBoolean()

        /** A parked session nobody took. The copy of its unsaved edits stays: the person is asked when the file is opened again. */
        private fun closeParked(p: ViewerMemory.Parked) {
            Keeper.hurry()
            closeBehind(p.session, p.tempPath?.let { File(it) })
        }

        /** Closes [session] when its files are written, and takes its copy in the cache away. */
        private fun closeBehind(session: Long, copy: File?) = Keeper.after {
            if (session > 0L) CadBridge.close(session)
            copy?.parentFile?.deleteRecursively()
        }

        private const val BENCH_MS = 5000L

        /** Recent files shown in the Files panel. */
        private const val MAX_RECENT_ROWS = 8
    }
}
