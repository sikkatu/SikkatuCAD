// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.graphics.BitmapFactory
import android.os.Build
import android.os.Bundle
import org.json.JSONObject
import androidx.annotation.StringRes
import androidx.activity.result.contract.ActivityResultContracts
import android.os.Looper
import android.os.Handler
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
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
import java.text.NumberFormat
import java.util.Locale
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
    private var tempFile: File? = null
    /** The file when it lies in the API directory (opened in place, no copy): "Save" goes next to it. */
    private var apiFile: File? = null
    private var loaded: Viewer3dLoader.Loaded? = null

    /** What a `show` asked to highlight or isolate; part of the mesh, so every reload passes it (until "whole model"). */
    @Volatile private var viewFilter = ViewFilter.NONE

    private var selectedId = 0
    /** The selected element is pinned in the SIKKATU project (`SKT_Element.locked`): the editor warns before a change. */
    private var selectedLocked = false
    private var propertySeq = 0

    private var sectionEnabled = false
    private var sectionZRel = 0f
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
        val title = intent.getStringExtra(EXTRA_TITLE) ?: uri?.lastPathSegment?.substringAfterLast('/') ?: ""
        apiFile = uri?.let { SceneLoader.apiFileOf(this, it) }
        binding.titleText.text = title
        binding.statsText.text = ""
        binding.glView.listener = this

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
        CadUi.tooltipsIn(binding.root)
        CadUi.tip(binding.btnFit, getString(R.string.tip_bar_fit))
        CadUi.tip(binding.btnFitAll, getString(R.string.tip_bar_fit_all))
        CadUi.tip(binding.btnShowAll, getString(R.string.tip_bar_show_all))
        CadUi.tip(binding.btnAgentView, getString(R.string.tip_bar_agent))
        CadUi.tip(binding.btnFps, getString(R.string.tip_bar_fps))
        CadUi.tip(binding.actionIfcEdit, getString(R.string.tip_bar_edit))
        binding.actionIfcEdit.setOnClickListener { togglePanel(PanelKind.EDIT) }
        CadUi.tip(binding.btnTexts, getString(R.string.tip_bar_texts))
        binding.btnTexts.setOnClickListener { togglePanel(PanelKind.TEXTS) }
        CadUi.tip(binding.btnSettings, getString(R.string.tip_nav_settings))
        binding.btnSettings.setOnClickListener { togglePanel(PanelKind.SETTINGS) }
        binding.panelClose.setOnClickListener { hideEditPanel() }
        binding.bottomArea.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
            if (binding.sidePanel.visibility == View.VISIBLE) layoutEditPanel()
        }
        binding.btnCloseProps.setOnClickListener { clearSelection() }
        binding.sectionSeek.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar, progress: Int, fromUser: Boolean) {
                applySection(progress)
            }

            override fun onStartTrackingTouch(seekBar: SeekBar) {}

            override fun onStopTrackingTouch(seekBar: SeekBar) {}
        })
        onBackPressedDispatcher.addCallback(this) {
            when {
                binding.sidePanel.visibility == View.VISIBLE -> hideEditPanel()
                binding.propertyPanel.visibility == View.VISIBLE -> clearSelection()
                else -> leave()
            }
        }

        setControlsEnabled(false)
        binding.sectionBar.visibility = View.GONE
        if (uri == null) {
            fail(getString(R.string.viewer_no_source))
            return
        }
        worker.execute {
            val result = runCatching {
                val sid = openSession(uri, title)
                Viewer3dLoader.load(sid, viewFilter).getOrThrow()
            }
            runOnUiThread { if (!isDestroyed) onLoaded(result) }
        }
    }

    override fun onResume() {
        super.onResume()
        binding.glView.onResume()
    }

    override fun onPause() {
        binding.glView.onPause()
        super.onPause()
    }

    override fun onDestroy() {
        super.onDestroy()
        pollHandler.removeCallbacks(pollAgent)
        // Closed on the worker, behind anything still running with the session.
        val sid = session
        val tmp = tempFile
        worker.execute {
            if (sid > 0L) CadBridge.close(sid)
            tmp?.delete()
        }
        worker.shutdown()
    }

    // ------------------------------------------------------------------ loading

    /** Worker thread: copies the file into the cache and opens a session on it. */
    private fun openSession(uri: android.net.Uri, title: String): Long {
        apiFile?.let { f -> // an exchange file: opened where it lies, so the passport names the real file
            val sid = CadBridge.open(f.absolutePath).getOrThrow()
            session = sid
            return sid
        }
        val ext = title.substringAfterLast('.', "").lowercase(Locale.ROOT).ifEmpty { "ifc" }
        val tmp = File(cacheDir, "viewer3d_src.$ext")
        tempFile = tmp
        contentResolver.openInputStream(uri)?.use { input ->
            tmp.outputStream().use { output -> input.copyTo(output) }
        } ?: error(getString(R.string.ui_cannot_read))
        val sid = CadBridge.open(tmp.absolutePath).getOrThrow()
        session = sid
        return sid
    }

    private fun onLoaded(result: Result<Viewer3dLoader.Loaded>) {
        binding.loadingPanel.visibility = View.GONE
        val l = result.getOrElse {
            fail(getString(R.string.viewer_load_failed, it.message ?: it.javaClass.simpleName))
            return
        }
        loaded = l
        if (l.kind == "ifc") attachEditor()
        binding.glView.setModel(l.mesh)
        binding.btnFitAll.visibility = if (l.mesh.hasOutliers) View.VISIBLE else View.GONE
        binding.btnShowAll.visibility = if (viewFilter.isEmpty) View.GONE else View.VISIBLE
        updateStats()
        when {
            l.mesh.isEmpty && !viewFilter.isEmpty -> showBanner(getString(R.string.inbox_missing))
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
        setControlsEnabled(!l.mesh.isEmpty)
        // the element a program asked to show (`show`)
        intent.getStringExtra(ShowRequest.EXTRA_SELECT)?.let { guid ->
            val id = l.mesh.idOf(guid)
            if (id != null) select(id) else showBanner(getString(R.string.inbox_missing))
        }
    }

    private fun updateStats() {
        val l = loaded ?: return
        val nf = NumberFormat.getIntegerInstance()
        binding.statsText.text = getString(R.string.viewer_stats, l.mesh.elements.size, nf.format(l.mesh.triangleCount))
    }

    private fun fail(message: String) {
        binding.loadingPanel.visibility = View.GONE
        setControlsEnabled(false)
        showBanner(message)
    }

    /** The user leaves the viewer himself: the main screen must not bring it back (see [ViewerMemory]). */
    private fun leave() = guardLeave { leaveNow() }

    private fun leaveNow() {
        ViewerMemory.closedByUser()
        finish()
    }

    private fun showBanner(message: String) {
        binding.bannerText.text = message
        binding.bannerText.visibility = View.VISIBLE
    }

    private fun setControlsEnabled(enabled: Boolean) {
        binding.btnFit.isEnabled = enabled
        binding.btnFitAll.isEnabled = enabled
        binding.btnShowAll.isEnabled = enabled || !viewFilter.isEmpty
        binding.btnAgentView.isEnabled = enabled
        binding.btnFps.isEnabled = enabled
        binding.actionIfcEdit.isEnabled = enabled
        binding.btnTexts.isEnabled = enabled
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
            val unit = if (l.kind == "ifc") " m" else ""
            binding.sectionLabel.text = getString(R.string.section_height, String.format(Locale.ROOT, "%.2f", zWorld) + unit)
        }
        binding.glView.setSection(sectionEnabled, sectionZRel)
    }

    // ------------------------------------------------------------------ selection and properties

    override fun onPicked(id: Int) {
        if (isDestroyed) return
        if (id == 0) clearSelection() else select(id)
    }

    private fun select(id: Int) {
        val l = loaded ?: return
        val guid = l.mesh.guidOf(id)
        if (guid == null) {
            clearSelection()
            return
        }
        selectedId = id
        selectedLocked = false
        binding.glView.setSelected(id)
        refreshEditPanel()
        val seq = ++propertySeq
        if (l.kind != "ifc") {
            showPanel(PropertyText.fromHandle(guid, labels))
            return
        }
        showPanel(PropertyText.Panel(guid, "", emptyList()))
        val sid = session
        worker.execute {
            val reply = Viewer3dLoader.properties(sid, guid)
            runOnUiThread {
                if (isDestroyed || seq != propertySeq) return@runOnUiThread
                reply.onSuccess {
                    selectedLocked = PropertyText.isLocked(it)
                    showPanel(PropertyText.fromIfc(it, labels))
                }
                    .onFailure { showPanel(PropertyText.Panel(guid, getString(R.string.prop_load_failed, it.message ?: ""), emptyList())) }
            }
        }
    }

    private fun clearSelection() {
        selectedId = 0
        selectedLocked = false
        propertySeq++
        binding.glView.setSelected(0)
        binding.propertyPanel.visibility = View.GONE
        refreshEditPanel()
    }

    private fun showPanel(panel: PropertyText.Panel) {
        binding.propTitle.text = panel.title
        binding.propSubtitle.text = panel.subtitle
        binding.propSubtitle.visibility = if (panel.subtitle.isEmpty()) View.GONE else View.VISIBLE
        val rows = binding.propRows
        rows.removeAllViews()
        for (r in panel.rows) {
            when (r) {
                is PropertyText.Row.Section -> rows.addView(TextView(this).apply {
                    text = r.title
                    textSize = 12f
                    setTextColor(getColor(R.color.accent))
                    setPadding(0, dp(10), 0, dp(2))
                })
                is PropertyText.Row.Item -> rows.addView(LinearLayout(this).apply {
                    orientation = LinearLayout.HORIZONTAL
                    addView(TextView(context).apply {
                        text = r.name
                        textSize = 13f
                        setTextColor(getColor(R.color.panelTextSecondary))
                    }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    addView(TextView(context).apply {
                        text = r.value
                        textSize = 13f
                        setTextColor(getColor(R.color.panelTextPrimary))
                        setTextIsSelectable(true)
                    }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                })
            }
        }
        binding.propertyPanel.visibility = View.VISIBLE
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density + 0.5f).toInt()

    // ------------------------------------------------------------------ editing of the model (phase 6A)
    // Every change is an `edit` request on the session (IfcEditor); the 3D model is rebuilt from it afterwards.

    private var ifcEditor: IfcEditor? = null

    /** Changed here (or by an agent) and not yet written to a file the user chose. */
    private var dirty = false

    /** The bytes written to the cache are the model: a successful write by the user clears [dirty]. */
    private var savingModel = false

    @Volatile private var lastRev = 0L
    private val pollHandler = Handler(Looper.getMainLooper())
    private val pollAgent = object : Runnable {
        override fun run() {
            val ed = ifcEditor ?: return
            worker.execute {
                val st = ed.status().getOrNull()
                if (st != null && ifcEditor === ed && st.rev != lastRev) {
                    lastRev = st.rev
                    val fresh = Viewer3dLoader.load(session, viewFilter).getOrNull()
                    if (fresh != null) {
                        runOnUiThread {
                            if (!isDestroyed) {
                                dirty = true
                                textsOutOfDate()
                                applyEdited(fresh)
                                showBanner(getString(R.string.ed_agent_changed))
                            }
                        }
                    }
                }
            }
            pollHandler.postDelayed(this, 1000)
        }
    }

    private val saveModel = registerForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { uri ->
        val bytes = pendingModelBytes
        if (uri == null || bytes == null) return@registerForActivityResult
        worker.execute {
            val done = runCatching {
                contentResolver.openOutputStream(uri).use { out ->
                    requireNotNull(out) { getString(R.string.ui_cannot_read) }
                    out.write(bytes)
                }
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                done.onSuccess {
                    if (savingModel) {
                        dirty = false
                        savingModel = false
                    }
                    pendingModelBytes = null
                    showBanner(getString(R.string.s0039))
                }.onFailure { showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }
    private var pendingModelBytes: ByteArray? = null

    /** An IFC model is on the screen: the edit button appears, agents may see the session, their edits are watched. */
    private fun attachEditor() {
        val sid = session
        if (sid <= 0L) return
        val ed = IfcEditor(sid)
        ifcEditor = ed
        lastRev = 0L
        binding.actionIfcEdit.visibility = View.VISIBLE
        binding.btnTexts.visibility = View.VISIBLE
        worker.execute { ed.share() }
        pollHandler.postDelayed(pollAgent, 1000)
    }

    /** A model (rebuilt after an edit) replaces the one on the screen. */
    private fun applyEdited(l: Viewer3dLoader.Loaded) {
        loaded = l
        clearSelection()
        binding.glView.setModel(l.mesh)
        updateStats()
        sectionLoWorld = l.mesh.centre[2] + l.mesh.lo[2]
        sectionHiWorld = l.mesh.centre[2] + l.mesh.hi[2]
        applySection(binding.sectionSeek.progress)
        setControlsEnabled(!l.mesh.isEmpty)
    }

    private fun runEdit(label: String, block: (IfcEditor) -> Result<JSONObject>) {
        val ed = ifcEditor ?: return
        setControlsEnabled(false)
        worker.execute {
            // The windows and doors that a deleted wall leaves without a wall (`orphaned_fillings`).
            var orphans = 0
            val outcome = block(ed).mapCatching { reply ->
                lastRev = reply.optLong("rev", lastRev)
                orphans = reply.optJSONArray("orphaned_fillings")?.length() ?: 0
                Viewer3dLoader.load(session, viewFilter).getOrThrow() to (reply.optJSONArray("warnings")?.length() ?: 0)
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                outcome.onSuccess { (model, notes) ->
                    dirty = true
                    textsOutOfDate()
                    applyEdited(model)
                    showBanner(
                        when {
                            orphans > 0 -> getString(R.string.ifc_done_orphans, label, orphans)
                            notes > 0 -> getString(R.string.ifc_done_notes, label)
                            else -> getString(R.string.ed_done, label)
                        }
                    )
                }.onFailure {
                    setControlsEnabled(loaded?.mesh?.isEmpty == false)
                    showBanner(DrawingEditor.message(it))
                }
            }
        }
    }

    private fun selectedGuid(): String? = loaded?.mesh?.guidOf(selectedId)

    /** The highlight and the isolation of a `show` are taken off: the whole model again, the selected element kept. */
    private fun showWholeModel() {
        val keep = selectedGuid()
        viewFilter = ViewFilter.NONE
        binding.btnShowAll.visibility = View.GONE
        binding.bannerText.visibility = View.GONE
        setControlsEnabled(false)
        worker.execute {
            val fresh = Viewer3dLoader.load(session, ViewFilter.NONE)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                fresh.onSuccess { model ->
                    applyEdited(model)
                    keep?.let { g -> model.mesh.idOf(g)?.let { select(it) } }
                }.onFailure {
                    setControlsEnabled(loaded?.mesh?.isEmpty == false)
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
        if (kind != PanelKind.SETTINGS && ifcEditor == null) return
        panelKind = kind
        renderSidePanel()
        layoutEditPanel()
        val p = binding.sidePanel
        p.animate().cancel()
        if (p.visibility != View.VISIBLE) {
            p.translationX = resources.displayMetrics.widthPixels.toFloat()
            p.alpha = 0f
            p.visibility = View.VISIBLE
        }
        p.animate().translationX(0f).alpha(1f).setDuration(140L).start()
    }

    private fun hideEditPanel() {
        val p = binding.sidePanel
        if (p.visibility != View.VISIBLE) return
        p.animate().cancel()
        p.animate()
            .translationX(resources.displayMetrics.widthPixels.toFloat())
            .alpha(0f)
            .setDuration(120L)
            .withEndAction {
                p.visibility = View.GONE
                p.translationX = 0f
                p.alpha = 1f
            }
            .start()
    }

    /** The panel stands to the right, below the top bar and above the bars at the bottom. */
    private fun layoutEditPanel() {
        val p = binding.sidePanel
        val lp = p.layoutParams as android.widget.FrameLayout.LayoutParams
        val screen = resources.displayMetrics.widthPixels
        val width = maxOf((screen * 0.54f).toInt(), dp(300)).coerceAtMost(screen - dp(16))
        val bottom = binding.bottomArea.height + dp(8)
        if (lp.width != width || lp.bottomMargin != bottom) {
            lp.width = width
            lp.bottomMargin = bottom
            p.layoutParams = lp
        }
    }

    /** The selection changed (or the model was rebuilt): what the panel offers for the element changes with it. */
    private fun refreshEditPanel() {
        if (ifcEditor != null && binding.sidePanel.visibility == View.VISIBLE && panelKind == PanelKind.EDIT) renderEditPanel()
    }

    /** A button of the panel; it does nothing while an edit is running (the bottom button is off then). */
    private fun tool(@StringRes label: Int, look: CadUi.Look = CadUi.Look.NORMAL, block: () -> Unit) =
        CadUi.pill(this, getString(label), look, ButtonGlyphs.of(label)) { if (binding.actionIfcEdit.isEnabled) block() }

    private fun renderEditPanel() {
        val ed = ifcEditor ?: return
        val guid = selectedGuid()
        val sc = binding.sideContent
        sc.removeAllViews()
        sc.newGroup()
        sc.addView(tool(R.string.ifc_add_storey) { askStorey() })
        sc.addView(tool(R.string.ifc_add_wall) { askWall() })
        sc.addView(tool(R.string.ifc_add_slab) { askSlab() })
        sc.addView(tool(R.string.ifc_add_column) { askColumn() })
        sc.addView(tool(R.string.ifc_add_beam) { askBeam() })
        if (guid != null) {
            sc.newGroup()
            sc.addView(tool(R.string.ifc_add_opening) { guarded { askOpening(guid, "add_opening", R.string.ifc_add_opening) } })
            sc.addView(tool(R.string.ifc_add_door) { guarded { askOpening(guid, "add_door", R.string.ifc_add_door) } })
            sc.addView(tool(R.string.ifc_add_window) { guarded { askOpening(guid, "add_window", R.string.ifc_add_window) } })

            sc.newGroup()
            sc.addView(tool(R.string.ifc_slide) { guarded { askSlide(guid) } })
            sc.addView(tool(R.string.ifc_resize_opening) { guarded { askResize(guid) } })
            sc.addView(tool(R.string.ifc_move_normal) { guarded { askAcross(guid) } })

            sc.newGroup()
            sc.addView(tool(R.string.ed_move) { guarded { askMove(guid) } })
            sc.addView(tool(R.string.ed_rotate) { guarded { askRotate(guid) } })
            sc.addView(tool(R.string.ifc_clone) { guarded { askClone(guid) } })
            sc.addView(tool(R.string.ifc_set_name) { guarded { askRename(guid) } })
            sc.addView(tool(R.string.ifc_set_prop) { guarded { askProp(guid) } })
            sc.addView(tool(R.string.ifc_retype) { guarded { askRetype(guid) } })
            sc.addView(tool(R.string.ifc_assign_storey) { guarded { askStoreyOf(guid) } })
            sc.addView(tool(R.string.ed_delete, CadUi.Look.DANGER) {
                guarded { runEdit(getString(R.string.ed_delete)) { it.edit(guid, "delete") } }
            })
        }
        sc.newGroup()
        sc.addView(tool(R.string.ed_undo) { runEdit(getString(R.string.ed_undo)) { it.undo() } })
        sc.addView(tool(R.string.ed_redo) { runEdit(getString(R.string.ed_redo)) { it.redo() } })
        sc.newGroup()
        if (apiFile != null) sc.addView(tool(R.string.save_next, CadUi.Look.PRIMARY) { saveIfcNext(ed) })
        sc.addView(tool(R.string.ifc_save, if (apiFile != null) CadUi.Look.NORMAL else CadUi.Look.PRIMARY) { saveIfc(ed) })
    }

    // ------------------------------------------------------------------ side panels: edit, texts, settings

    private enum class PanelKind { EDIT, TEXTS, SETTINGS }

    private var panelKind = PanelKind.EDIT

    /** The texts of the model and the translations typed or loaded for them (see [TextTranslations]). */
    private val texts = TextTranslations()

    private fun togglePanel(kind: PanelKind) {
        if (binding.sidePanel.visibility == View.VISIBLE && panelKind == kind) hideEditPanel() else showEditPanel(kind)
    }

    private fun renderSidePanel() {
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
        }
    }

    /** The same Settings as the drawing screen: the language, the inbox, the API for agents, the README and the links. */
    private fun renderSettingsPanel() {
        val sc = binding.sideContent
        sc.removeAllViews()
        sc.newGroup()
        val codes = arrayOf("en", "ru", "zh", "")
        val names = arrayOf("English", "Русский", "中文", "System")
        val current = AppLanguageContext.saved(this)
        val currentIndex = codes.indexOf(current).coerceAtLeast(0)
        names.forEachIndexed { index, label ->
            val selected = index == currentIndex
            val glyph = if (selected) Glyph(R.drawable.ic_check, R.string.tip_language) else null
            val row = CadUi.pill(this, label, CadUi.Look.NORMAL, glyph) {
                if (codes[index] != current) {
                    // the screen is made again in the new language and reads the model again: unsaved changes would go
                    guardLeave {
                        AppLanguageContext.save(this, codes[index])
                        recreate()
                    }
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
        texts.entries.take(MAX_TEXT_ROWS).forEach { sc.addView(textRow(it)) }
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
                setControlsEnabled(loaded?.mesh?.isEmpty == false)
                read.onSuccess { list ->
                    texts.setEntries(list)
                    if (panelKind == PanelKind.TEXTS && binding.sidePanel.visibility == View.VISIBLE) renderTextsPanel()
                    showBanner(getString(R.string.ifc_texts_found, list.size, minOf(list.size, MAX_TEXT_ROWS)))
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
        pendingModelBytes = CadBridge.buildTranslationJson(rows).toByteArray(Charsets.UTF_8)
        savingModel = false // a translation file is not the model: saving it does not clear the changes
        saveModel.launch("translations.json")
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
     * A copy of the model with the texts in [lang]. The texts are put into the model of the session, the model is
     * written to a file in the cache and the change is taken back, so the model on the screen keeps its own words;
     * then the person chooses where the copy goes. An empty translation keeps the original words.
     */
    private fun saveTranslatedIfc(lang: String) {
        val ed = ifcEditor ?: return
        if (texts.entries.isEmpty()) {
            showBanner(getString(R.string.ui_extract_first))
            return
        }
        val edits = texts.edits(lang)
        val out = File(cacheDir, "viewer3d_translated.ifc")
        setControlsEnabled(false)
        worker.execute {
            val done = runCatching {
                val reply = ed.applyTexts(edits).getOrThrow()
                val steps = reply.optInt("steps", 0)
                try {
                    ed.save(out.absolutePath).getOrThrow()
                } finally {
                    repeat(steps) { ed.undo() }
                    // the poll must not take our own steps for an agent's edit
                    ed.status().getOrNull()?.let { lastRev = it.rev }
                }
                Triple(reply.optInt("applied"), reply.optJSONArray("failed")?.length() ?: 0, out.readBytes())
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                setControlsEnabled(loaded?.mesh?.isEmpty == false)
                done.onSuccess { (applied, failed, bytes) ->
                    pendingModelBytes = bytes
                    savingModel = false // a translated copy is not the model on the screen: saving it does not clear the changes
                    showBanner(
                        if (failed > 0) getString(R.string.ifc_texts_failed_some, failed)
                        else getString(R.string.ifc_texts_applied, lang.uppercase(), applied)
                    )
                    saveModel.launch(((intent.getStringExtra(EXTRA_TITLE) ?: "model").substringBeforeLast('.')) + "_" + lang + ".ifc")
                }.onFailure { showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    private fun askStorey() = askIfc(
        getString(R.string.ifc_add_storey),
        listOf(txt("name", R.string.ed_f_name, "Level"), num("elevation", R.string.ifc_f_elev, "3")),
        getString(R.string.ed_add)
    ) { p -> runEdit(getString(R.string.ifc_add_storey)) { it.edit(null, "add_storey", p) } }

    private fun askWall() = askIfc(
        getString(R.string.ifc_add_wall),
        listOf(
            pt("start", R.string.ifc_f_p1, "0, 0"), pt("end", R.string.ifc_f_p2, "5, 0"),
            num("thickness", R.string.ifc_f_thickness, "0.2"), num("height", R.string.ifc_f_height, "3")
        ),
        getString(R.string.ed_add)
    ) { p -> runEdit(getString(R.string.ifc_add_wall)) { it.edit(null, "add_wall", p) } }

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

    private fun askOpening(wall: String, action: String, title: Int) = askIfc(
        getString(title),
        listOf(
            num("at", R.string.ifc_f_offset, "1"), num("width", R.string.ifc_f_width, "0.9"),
            num("height", R.string.ifc_f_height, "2.1"), num("sill", R.string.ifc_f_sill, if (action == "add_window") "0.9" else "0")
        ),
        getString(R.string.ed_add)
    ) { p -> runEdit(getString(title)) { it.edit(wall, action, p) } }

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

    private fun askProp(guid: String) = askIfc(
        getString(R.string.ifc_set_prop),
        listOf(txt("pset", R.string.ifc_f_pset, "Pset_Custom"), txt("name", R.string.ifc_f_prop, ""), txt("value", R.string.ifc_f_value, ""))
    ) { p -> runEdit(getString(R.string.ifc_set_prop)) { it.edit(guid, "set_prop", p) } }

    private fun askRetype(guid: String) = askIfc(
        getString(R.string.ifc_retype),
        listOf(txt("type_guid", R.string.ifc_f_type, ""))
    ) { p -> runEdit(getString(R.string.ifc_retype)) { it.edit(guid, "retype", p) } }

    private fun askStoreyOf(guid: String) = askIfc(
        getString(R.string.ifc_assign_storey),
        listOf(txt("storey_guid", R.string.ifc_f_storey, ""))
    ) { p -> runEdit(getString(R.string.ifc_assign_storey)) { it.edit(guid, "assign_storey", p) } }

    /** Write the model from the session to a cache file (the library reads it back and compares), then the user chooses where it goes. */
    private fun saveIfc(ed: IfcEditor) {
        val out = File(cacheDir, "viewer3d_out.ifc")
        setControlsEnabled(false)
        worker.execute {
            val saved = ed.save(out.absolutePath).mapCatching { it to out.readBytes() }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                setControlsEnabled(loaded?.mesh?.isEmpty == false)
                saved.onSuccess { (reply, bytes) ->
                    pendingModelBytes = bytes
                    savingModel = true
                    showBanner(getString(R.string.ifc_saved_ok, reply.optInt("entities_after"), reply.optInt("guids")))
                    saveModel.launch(((intent.getStringExtra(EXTRA_TITLE) ?: "model").substringBeforeLast('.')) + ".ifc")
                }.onFailure { showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    /**
     * "Save" for a model that came from an exchange folder: next to the source as `NAME.edited.ifc`, with the passport
     * `NAME.edited.json`. The source stays as it was.
     */
    private fun saveIfcNext(ed: IfcEditor) {
        val dir = ApiRuntime.apiDir(this)
        val source = apiFile?.let { ExchangeInbox.nameOf(dir, it) } ?: return
        val name = ExchangeInbox.editedName(source)
        val version = ApiRuntime.appVersion(this)
        setControlsEnabled(false)
        worker.execute {
            val saved = ed.save(File(dir, name).absolutePath, passport = true, appVersion = version)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                setControlsEnabled(loaded?.mesh?.isEmpty == false)
                saved.onSuccess {
                    dirty = false
                    ExchangeInbox.markSeen(dir, name, ApiRuntime.seen(this)) // the person's own file is not "new"
                    showBanner(getString(R.string.save_next_done, name))
                }.onFailure { showBanner(getString(R.string.ed_save_failed, DrawingEditor.message(it))) }
            }
        }
    }

    private fun guardLeave(proceed: () -> Unit) {
        if (!dirty) {
            proceed()
            return
        }
        AlertDialog.Builder(this)
            .setTitle(getString(R.string.ed_unsaved_title))
            .setMessage(getString(R.string.ed_unsaved_text))
            .setPositiveButton(getString(R.string.ed_leave)) { _, _ -> proceed() }
            .setNegativeButton(getString(R.string.ed_stay), null)
            .show()
    }

    // ------------------------------------------------------------------ agent view and frame rate

    /** [asScreen]: render from the camera on the screen; otherwise the agent's usual isometric view. */
    private fun showAgentView(asScreen: Boolean = false) {
        val l = loaded ?: return
        val sid = session
        val zWorld = if (sectionEnabled) l.mesh.centre[2] + sectionZRel else null
        val guid = if (l.kind == "ifc") l.mesh.guidOf(selectedId) else null
        setControlsEnabled(false)
        binding.statsText.text = getString(R.string.viewer_agent_busy)
        fun render(camera: CameraView?) {
            worker.execute {
                val r = Viewer3dLoader.agentView(sid, zWorld, guid, camera)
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
            val text = getString(R.string.fps_result, r.averageFps, r.p95Ms, r.worstMs, r.frames) + "\n\n" + device + "\n" + model
            AlertDialog.Builder(this)
                .setTitle(R.string.viewer_fps_test)
                .setMessage(text)
                .setPositiveButton(android.R.string.ok, null)
                .show()
        }
    }

    companion object {
        const val EXTRA_TITLE = "com.sikkatu.sikkatucad.viewer3d.TITLE"
        private const val BENCH_MS = 5000L

        /** Rows of texts drawn in the panel; the translation file and the copies hold all of them. */
        private const val MAX_TEXT_ROWS = 300
    }
}
