// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.graphics.BitmapFactory
import android.os.Build
import android.os.Bundle
import org.json.JSONArray
import org.json.JSONObject
import androidx.annotation.StringRes
import androidx.activity.result.contract.ActivityResultContracts
import android.os.Looper
import android.os.Handler
import android.view.View
import android.view.ViewGroup
import android.widget.ArrayAdapter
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

    /** The file this viewer shows, as text: the name [ViewerMemory] knows it by. */
    private var uriText: String? = null

    /** The user leaves (Back, the arrow, another file): the session is closed, not parked for a viewer that comes back. */
    private var leaving = false

    /** The camera at the last pause: what a viewer that comes back (see [ViewerMemory]) puts back. */
    private var camSnap: CameraPose? = null

    /** The view that the system closed and that this viewer replaces: put back once the model is on screen. */
    private var restore: ViewerMemory.ViewState? = null

    /** The revision of an adopted session: without it the first poll would take the old edits for an agent's change. */
    private var adoptedRev: Long? = null

    private var selectedId = 0
    /** The selected element is pinned in the SIKKATU project (`SKT_Element.locked`): the editor warns before a change. */
    private var selectedLocked = false
    /** The IFC class of the selected element (from `get`): the panel offers a tee only on a segment of a run. */
    private var selectedClass: String? = null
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
        CadUi.tip(binding.btnFiles, getString(R.string.tip_bar_files))
        binding.btnFiles.setOnClickListener { togglePanel(PanelKind.FILES) }
        CadUi.tip(binding.btnScaleCorner, getString(R.string.tip_scale_corner))
        binding.btnScaleCorner.setOnClickListener {
            ScaleCornerPrefs.set(this, !ScaleCornerPrefs.isOn(this))
            applyScaleCornerState()
        }
        // the model is in metres: the corner shows what one and two cells of its scale are worth at the orbit target
        binding.glView.onScale = { pxPerMetre -> binding.scaleCorner.update(ScaleBar.cell(pxPerMetre, 1000.0)) }
        applyScaleCornerState()
        binding.panelClose.setOnClickListener { hideEditPanel() }
        binding.bottomArea.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
            if (binding.sidePanel.visibility == View.VISIBLE) layoutEditPanel()
            layoutScaleCorner()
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
                binding.glView.isMoving -> endFingerMove()
                binding.glView.pointsActive -> stopTaps()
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
        // The system closed the viewer of this very file (the launcher started the main screen again, or the screen was
        // recreated): its session, with the edits that were not saved yet, the view and the selection come back.
        val parked = uriText?.let { ViewerMemory.takeParked(it) }
        restore = parked?.state ?: savedInstanceState?.let { readViewState(it) }
        if (parked != null) {
            dirty = parked.dirty
            adoptedRev = parked.rev
        } else if (savedInstanceState?.getBoolean(STATE_DIRTY) == true) {
            // the process was killed: the session is gone, the model is read from the file again
            binding.root.post { showBanner(getString(R.string.viewer_edits_lost)) }
        }
        worker.execute {
            val result = runCatching {
                val sid = if (parked != null) adoptSession(parked) else openSession(uri, title)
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
        // the camera belongs to the GL thread, which answers before it pauses
        loaded?.let { l -> binding.glView.cameraPose(l.mesh.centre) { camSnap = it } }
        binding.glView.onPause()
        super.onPause()
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        writeViewState(outState, viewState())
        outState.putBoolean(STATE_DIRTY, dirty)
    }

    /** What the viewer shows apart from the model: the camera, the selected element and the section. */
    private fun viewState() = ViewerMemory.ViewState(
        camSnap,
        selectedGuid(),
        if (binding.sectionBar.visibility == View.VISIBLE) binding.sectionSeek.progress else -1,
    )

    private fun writeViewState(b: Bundle, st: ViewerMemory.ViewState) {
        st.pose?.let {
            b.putDoubleArray(STATE_POSE, doubleArrayOf(it.targetX, it.targetY, it.targetZ, it.azimuthDeg, it.elevationDeg, it.distance))
        }
        st.selectedGuid?.let { b.putString(STATE_SELECTED, it) }
        b.putInt(STATE_SECTION, st.sectionProgress)
    }

    private fun readViewState(b: Bundle): ViewerMemory.ViewState {
        val a = b.getDoubleArray(STATE_POSE)
        val pose = if (a != null && a.size == 6) CameraPose(a[0], a[1], a[2], a[3], a[4], a[5]) else null
        return ViewerMemory.ViewState(pose, b.getString(STATE_SELECTED), b.getInt(STATE_SECTION, -1))
    }

    override fun onDestroy() {
        super.onDestroy()
        pollHandler.removeCallbacks(pollAgent)
        val sid = session
        val tmp = tempFile
        // Closed by the system, not by the user (the launcher started the main screen again, the screen is made anew):
        // the session stays open with its edits for the viewer that comes back (see ViewerMemory).
        val uri = uriText
        val parked = sid > 0L && uri != null && !leaving && !isChangingConfigurations &&
            ViewerMemory.park(ViewerMemory.Parked(uri, sid, tmp?.absolutePath, lastRev, dirty, viewState()))
        if (!parked) {
            // Closed on the worker, behind anything still running with the session.
            worker.execute {
                if (sid > 0L) CadBridge.close(sid)
                tmp?.delete()
            }
        }
        worker.shutdown()
    }

    // ------------------------------------------------------------------ loading

    /** Worker thread: the session that a viewer closed by the system left open (edits and all). */
    private fun adoptSession(p: ViewerMemory.Parked): Long {
        session = p.session
        tempFile = p.tempPath?.let { File(it) }
        return p.session
    }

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
        adoptedRev?.let { lastRev = it; adoptedRev = null }
        binding.glView.setModel(l.mesh)
        binding.btnFitAll.visibility = if (l.mesh.hasOutliers) View.VISIBLE else View.GONE
        binding.btnShowAll.visibility = if (viewFilter.isEmpty) View.GONE else View.VISIBLE
        updateStats()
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
        setControlsEnabled(true)
        // the element a program asked to show (`show`)
        intent.getStringExtra(ShowRequest.EXTRA_SELECT)?.let { guid ->
            val id = l.mesh.idOf(guid)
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
        leaving = true
        ViewerMemory.closedByUser()
        finish()
    }

    private fun showBanner(message: String) {
        binding.bannerText.text = message
        binding.bannerText.visibility = View.VISIBLE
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
        binding.btnFitAll.isEnabled = c.view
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
        selectedClass = null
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
                    selectedClass = if (it.isNull("class")) null else it.optString("class").ifEmpty { null }
                    showPanel(PropertyText.fromIfc(it, labels))
                    refreshEditPanel() // the buttons that depend on the class (a tee on a segment)
                }
                    .onFailure { showPanel(PropertyText.Panel(guid, getString(R.string.prop_load_failed, it.message ?: ""), emptyList())) }
            }
        }
    }

    private fun clearSelection() {
        selectedId = 0
        selectedLocked = false
        selectedClass = null
        propertySeq++
        binding.glView.setSelected(0)
        binding.propertyPanel.visibility = View.GONE
        refreshEditPanel()
    }

    /**
     * The properties of the selected element. In an IFC model that can be edited a row with a pencil is changed by a tap
     * (its name, an attribute, a property or a quantity), a set of the element's own has a "+" for a new property, and
     * "Add property" at the top makes a property in any set. The other rows are only read (their text can be copied).
     */
    private fun showPanel(panel: PropertyText.Panel) {
        binding.propTitle.text = panel.title
        binding.propSubtitle.text = panel.subtitle
        binding.propSubtitle.visibility = if (panel.subtitle.isEmpty()) View.GONE else View.VISIBLE
        val rows = binding.propRows
        rows.removeAllViews()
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
                                setOnClickListener { guarded { askProp(guid, set) } }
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
            is PropertyText.Edit.Prop -> e.name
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
                            runEdit(getString(R.string.prop_change_of, e.name)) { it.edit(guid, "set_prop", p) }
                        }
                    }
                }
                .onFailure { showBanner(getString(R.string.ed_bad_number, it.message ?: "")) }
        }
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
        refreshStoreys(ed)
        pollHandler.postDelayed(pollAgent, 1000)
    }

    /** A model (rebuilt after an edit) replaces the one on the screen. */
    private fun applyEdited(l: Viewer3dLoader.Loaded, keepView: Boolean = true) {
        val keep = selectedGuid() // asked of the model on the screen, before it is replaced
        loaded = l
        clearSelection()
        binding.glView.setModel(l.mesh, keepView)
        updateStats()
        sectionLoWorld = l.mesh.centre[2] + l.mesh.lo[2]
        sectionHiWorld = l.mesh.centre[2] + l.mesh.hi[2]
        // The first element of a model that was empty: the section slider (off for an empty model) appears now.
        if (binding.sectionBar.visibility != View.VISIBLE && !l.mesh.isEmpty && sectionHiWorld - sectionLoWorld > 1e-6) {
            binding.sectionBar.visibility = View.VISIBLE
            binding.sectionSeek.progress = binding.sectionSeek.max
        }
        applySection(binding.sectionSeek.progress)
        setControlsEnabled(true)
        // the same element stays selected (with its new properties) unless the edit removed it
        keep?.let { g -> l.mesh.idOf(g)?.let { select(it) } }
    }

    private fun runEdit(label: String, block: (IfcEditor) -> Result<JSONObject>) {
        val ed = ifcEditor ?: return
        setControlsEnabled(false)
        worker.execute {
            // The windows and doors that a deleted wall leaves without a wall (`orphaned_fillings`).
            var orphans = 0
            var newGuid: String? = null // the element an edit made (a copy, a wall ...): it is selected, so the person sees it
            var sikkatuNotice = false // C12.6: the first new element in a model from SIKKATU does not go back into it
            val outcome = block(ed).mapCatching { reply ->
                lastRev = reply.optLong("rev", lastRev)
                orphans = reply.optJSONArray("orphaned_fillings")?.length() ?: 0
                sikkatuNotice = reply.has("sikkatu_notice")
                newGuid = reply.optString("new_guid").ifEmpty { null }
                Viewer3dLoader.load(session, viewFilter).getOrThrow() to (reply.optJSONArray("warnings")?.length() ?: 0)
            }
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                outcome.onSuccess { (model, notes) ->
                    dirty = true
                    textsOutOfDate()
                    applyEdited(model)
                    ifcEditor?.let { refreshStoreys(it) } // a storey may have been added
                    newGuid?.let { g -> model.mesh.idOf(g)?.let { select(it) } }
                    showBanner(
                        when {
                            sikkatuNotice -> getString(R.string.ifc_done_sikkatu, label)
                            orphans > 0 -> getString(R.string.ifc_done_orphans, label, orphans)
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
                    applyEdited(model, keepView = false)
                    keep?.let { g -> model.mesh.idOf(g)?.let { select(it) } }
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
        if (kind != PanelKind.SETTINGS && kind != PanelKind.FILES && ifcEditor == null) return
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
        // stage C10: ready elements of every section, systems and the check of the networks
        sc.newGroup()
        sc.addView(tool(R.string.ifc_palette, CadUi.Look.PRIMARY) { togglePanel(PanelKind.PALETTE) })
        sc.addView(tool(R.string.ifc_systems) { showSystems() })
        sc.addView(tool(R.string.ifc_mep_check) { runMepCheck() })
        if (guid != null) sc.addView(tool(R.string.ifc_network) { showNetwork(guid) })
        // C12.2: a tee into the selected segment of a pipe, duct or cable carrier
        if (guid != null && selectedClass in RUN_SEGMENTS) sc.addView(tool(R.string.ifc_split_run) { guarded { startTee(guid) } })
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
            sc.addView(tool(R.string.ed_move) { guarded { startFingerMove(guid) } })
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

    private enum class PanelKind { EDIT, TEXTS, SETTINGS, FILES, PALETTE }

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
            PanelKind.FILES -> {
                binding.sideTitle.setText(R.string.action_file)
                renderFilesPanel()
            }
            PanelKind.PALETTE -> {
                binding.sideTitle.setText(R.string.ifc_palette_title)
                renderPalettePanel()
            }
        }
    }

    // ------------------------------------------------------------------ files: open another file

    private val openDocument = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) guardLeave { openOther(uri, stored = false) }
    }

    /** Open a file, and the files opened lately (the same list as the main screen keeps). Saving stays in the edit panel. */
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
                Intent(this, MainActivity::class.java)
                    .setAction(Intent.ACTION_VIEW)
                    .setData(uri)
                    .putExtra(MainActivity.EXTRA_OPEN_STORED, stored)
                    .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_GRANT_READ_URI_PERMISSION)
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
        )
    }

    /** The storeys of the model (lowest first) and the one new elements go on. */
    private var storeys: List<IfcEditor.Storey> = emptyList()
    private var storeyIndex = 0

    private var tapBar: TapBar? = null

    /** The points of the route being drawn, world x and y in metres. */
    private val routePoints = ArrayList<DoubleArray>()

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
        "${st.name} (${String.format(Locale.ROOT, "%.2f", st.z)} m)"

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
                val got = PaletteModel.load(lang)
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
        AlertDialog.Builder(this)
            .setTitle(R.string.ifc_assign_storey)
            .setItems(storeys.map { storeyText(it) }.toTypedArray()) { _, which ->
                storeyIndex = which
                renderPalettePanel()
            }
            .setNegativeButton(R.string.s0134, null)
            .show()
    }

    /** The form of a ready element; then a tap places it, taps draw its route, or the form's points make it. */
    private fun askPaletteItem(item: PaletteItem) {
        val fields = PaletteModel.formFields(item).toMutableList()
        val from = selectedGuid()
        if (item.isRun && from != null) {
            fields.add(FormField("from_selected", getString(R.string.ifc_route_from), FormField.Kind.FLAG, "true"))
        }
        val byTap = item.isPoint || item.isRun
        askIfc(item.label, fields, getString(if (byTap) R.string.ifc_place else R.string.ed_add)) { form ->
            val fromSelected = form.optBoolean("from_selected", false)
            form.remove("from_selected")
            val p = PaletteModel.params(item, form)
            storeyGuid()?.let { p.put("storey", it) }
            when {
                item.isPoint -> startPlacing(item.label, "add_preset", p, p.optDouble("elevation", item.elevation))
                item.isRun -> startRoute(item, p, if (fromSelected) from else null)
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
        tapBar?.hide()
        routePoints.clear()
        binding.bannerText.visibility = View.GONE
    }

    /**
     * Place an element with a tap: [action] (`add_preset` or `add_element`) with [p] and the tapped point as `at`. The
     * taps land on the plane at [elevation] above the floor of the storey, where the element will stand.
     */
    private fun startPlacing(label: String, action: String, p: JSONObject, elevation: Double) {
        val l = loaded ?: return
        hideEditPanel()
        showBanner(getString(R.string.ifc_place_tap, label))
        val c = l.mesh.centre
        binding.glView.startPoints(floorZ() + elevation - c[2]) { x, y ->
            val at = JSONArray().put(x + c[0]).put(y + c[1])
            stopTaps()
            runEdit(label) { it.edit(null, action, JSONObject(p.toString()).put("at", at)) }
        }
        showTapBar(
            listOf(
                TapBar.Button(R.string.s0134, CadUi.Look.DANGER) { stopTaps() },
                TapBar.Button(R.string.ed_move_numbers, CadUi.Look.PRIMARY) {
                    stopTaps()
                    askIfc(label, listOf(pt("at", R.string.ifc_f_at, "0, 0")), getString(R.string.ed_add)) { q ->
                        runEdit(label) { it.edit(null, action, JSONObject(p.toString()).put("at", q.getJSONArray("at"))) }
                    }
                },
            )
        )
    }

    private fun routeLength(): Double =
        routePoints.zipWithNext { a, b -> Math.hypot(b[0] - a[0], b[1] - a[1]) }.sum()

    /**
     * Draw a route with taps: every tap is a corner at the height of the run; "Done" lays the run out in the core
     * (bends at the corners, ports, connections). It starts at a free port of [fromGuid] when given, and an end that
     * comes within 0.3 m of a free port of the same kind is joined to it.
     */
    private fun startRoute(item: PaletteItem, p: JSONObject, fromGuid: String?) {
        val l = loaded ?: return
        routePoints.clear()
        hideEditPanel()
        val c = l.mesh.centre
        val say = { showBanner(getString(R.string.ifc_route_tap, item.label, routePoints.size, ScaleBar.format(routeLength()))) }
        say()
        binding.glView.startPoints(floorZ() + p.optDouble("elevation", item.elevation) - c[2]) { x, y ->
            routePoints.add(doubleArrayOf(x + c[0], y + c[1]))
            say()
        }
        showTapBar(
            listOf(
                TapBar.Button(R.string.s0134, CadUi.Look.DANGER) { stopTaps() },
                TapBar.Button(R.string.ifc_route_undo, CadUi.Look.NORMAL) {
                    if (routePoints.isNotEmpty()) routePoints.removeAt(routePoints.size - 1)
                    say()
                },
                TapBar.Button(R.string.ifc_route_done, CadUi.Look.PRIMARY) {
                    if (routePoints.size < (if (fromGuid != null) 1 else 2)) {
                        showBanner(getString(R.string.ifc_points_needed))
                    } else {
                        val path = JSONArray()
                        routePoints.forEach { path.put(JSONArray().put(it[0]).put(it[1])) }
                        val q = JSONObject(p.toString()).put("path", path).put("snap", 0.3)
                        fromGuid?.let { q.put("from_element", it) }
                        stopTaps()
                        runEdit(item.label) { it.edit(null, "add_run", q) }
                    }
                },
            )
        )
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
        val adapter = ArrayAdapter(dc, android.R.layout.simple_list_item_1, ArrayList(names))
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
            val cls = adapter.getItem(pos) ?: return@setOnItemClickListener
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
        binding.btnShowAll.visibility = View.VISIBLE
        setControlsEnabled(false)
        worker.execute {
            val fresh = Viewer3dLoader.load(session, viewFilter)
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

    /** `mep_check`: the numbers in the banner, the elements with a gap or an open end lit up. */
    private fun runMepCheck() {
        val ed = ifcEditor ?: return
        worker.execute {
            val got = ed.read("mep_check")
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                got.onSuccess { c ->
                    val counts = c.optJSONObject("counts") ?: JSONObject()
                    val gaps = counts.optInt("gap")
                    val open = counts.optInt("open_port")
                    val sizes = counts.optInt("size_mismatch")
                    val loose = counts.optInt("no_system")
                    val findings = c.optJSONArray("findings") ?: JSONArray()
                    val bad = LinkedHashSet<String>()
                    for (i in 0 until findings.length()) {
                        val f = findings.getJSONObject(i)
                        f.optString("element").takeIf { it.isNotEmpty() }?.let { bad.add(it) }
                        bad.addAll(guidsOf(f.optJSONArray("elements")))
                    }
                    val message = if (gaps + open + sizes + loose == 0) getString(R.string.ifc_check_clean)
                    else getString(R.string.ifc_check_result, gaps, open, sizes, loose)
                    lightUp(bad.toList(), message)
                }.onFailure { showBanner(DrawingEditor.message(it)) }
            }
        }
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
            val labels = rows.map { getString(R.string.ifc_system_row, it.optString("name"), it.optString("predefined_type"), it.optInt("elements")) }
            b.setItems(labels.toTypedArray()) { _, which ->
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

    private fun askNewSystem() = askIfc(
        getString(R.string.ifc_new_system),
        listOf(
            txt("name", R.string.ed_f_name, "VRF-1"),
            FormField("predefined_type", getString(R.string.ifc_f_system_type), FormField.Kind.CHOICE, "REFRIGERATION", SYSTEM_TYPES),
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

    // ------------------------------------------------------------------ move with a finger

    private var moveBar: MoveBar? = null

    /**
     * "Move" of the selected element: one finger carries it on the horizontal plane through its middle, or a tap puts
     * its middle at the tapped point; the camera keeps two fingers. The shift shows while the finger is down and the
     * model is changed when it is lifted. Up and down stays with the numbers form (the bar's button).
     */
    private fun startFingerMove(guid: String) {
        val element = loaded?.mesh?.element(selectedId)
        if (element == null) {
            askMove(guid)
            return
        }
        val cx = 0.5 * (element.lo[0] + element.hi[0])
        val cy = 0.5 * (element.lo[1] + element.hi[1])
        val cz = 0.5 * (element.lo[2] + element.hi[2])
        hideEditPanel()
        val bar = moveBar ?: MoveBar(
            this, binding.root as android.widget.FrameLayout,
            onCancel = { endFingerMove() },
            onNumbers = { endFingerMove(); askMove(guid) },
        ).also { moveBar = it }
        binding.glView.startMove(object : GlSceneView.MoveListener {
            override fun planeZ(): Double = cz.toDouble()

            override fun centreXY(): DoubleArray = doubleArrayOf(cx.toDouble(), cy.toDouble())

            override fun onMoveProgress(dx: Double, dy: Double) {
                if (dx == 0.0 && dy == 0.0) {
                    binding.bannerText.visibility = View.GONE
                } else {
                    showBanner(getString(R.string.ifc_move_progress, ScaleBar.format(dx), ScaleBar.format(dy)))
                }
            }

            override fun onMoveBy(dx: Double, dy: Double) {
                endFingerMove()
                if (dx == 0.0 && dy == 0.0) return
                val p = JSONObject().put("dx", dx).put("dy", dy).put("dz", 0.0)
                runEdit(getString(R.string.ed_move)) { it.edit(guid, "move", p) }
            }
        })
        bar.show(binding.bottomArea.height + dp(12))
    }

    private fun endFingerMove() {
        binding.glView.stopMove()
        moveBar?.hide()
        binding.bannerText.visibility = View.GONE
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
                setControlsEnabled(true)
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
                setControlsEnabled(true)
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

    /**
     * A new property (or a new value of one, by its set and name): the type of the value is chosen in the form. The
     * default set has no standard name (Pset_*), so a new property can go into it (see [PropertyText.standardSet]).
     */
    private fun askProp(guid: String, pset: String = "Custom_Properties") = askIfc(
        getString(R.string.ifc_set_prop),
        listOf(
            txt("pset", R.string.ifc_f_pset, pset),
            txt("name", R.string.ifc_f_prop, ""),
            FormField("type", getString(R.string.ifc_f_value_type), FormField.Kind.CHOICE, NEW_PROP_TYPES[0], NEW_PROP_TYPES),
            txt("value", R.string.ifc_f_value, ""),
        )
    ) { p ->
        val type = p.optString("type", NEW_PROP_TYPES[0]).uppercase(Locale.ROOT)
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
                setControlsEnabled(true)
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
                setControlsEnabled(true)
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
            val text = getString(R.string.fps_result, r.averageFps, r.p95Ms, r.worstMs, r.frames) + "\n\n" + device + "\n" + model
            AlertDialog.Builder(this)
                .setTitle(R.string.viewer_fps_test)
                .setMessage(text)
                .setPositiveButton(android.R.string.ok, null)
                .show()
        }
    }

    companion object {
        /** The types a new property may have (the first is the default); the value is typed in as text and converted. */
        private val NEW_PROP_TYPES = listOf(
            "IfcLabel", "IfcText", "IfcIdentifier", "IfcReal", "IfcInteger", "IfcBoolean",
            "IfcLengthMeasure", "IfcAreaMeasure", "IfcVolumeMeasure", "IfcMassMeasure",
        )

        /** The classes of a straight piece of a run, which `split_run` cuts for a tee. */
        private val RUN_SEGMENTS = setOf(
            "IfcPipeSegment", "IfcDuctSegment", "IfcCableCarrierSegment", "IfcCableSegment", "IfcFlowSegment",
        )

        /** The kinds of system a new one may be (`IfcDistributionSystemEnum`), the usual ones of a house first. */
        private val SYSTEM_TYPES = listOf(
            "REFRIGERATION", "DOMESTICCOLDWATER", "DOMESTICHOTWATER", "SEWAGE", "DRAINAGE", "VENTILATION", "EXHAUST",
            "AIRCONDITIONING", "HEATING", "ELECTRICAL", "LIGHTING", "FIREPROTECTION", "GAS", "RAINWATER", "DATA",
        )

        const val EXTRA_TITLE = "com.sikkatu.sikkatucad.viewer3d.TITLE"
        private const val STATE_POSE = "viewer3d.pose"
        private const val STATE_SELECTED = "viewer3d.selected"
        private const val STATE_SECTION = "viewer3d.section"
        private const val STATE_DIRTY = "viewer3d.dirty"

        /** A parked session nobody took: closed off the UI thread (the file copy stays: the next viewer writes over it). */
        private fun closeParked(p: ViewerMemory.Parked) {
            Thread { CadBridge.close(p.session) }.start()
        }
        private const val BENCH_MS = 5000L

        /** Rows of texts drawn in the panel; the translation file and the copies hold all of them. */
        private const val MAX_TEXT_ROWS = 300

        /** Recent files shown in the Files panel. */
        private const val MAX_RECENT_ROWS = 8
    }
}
