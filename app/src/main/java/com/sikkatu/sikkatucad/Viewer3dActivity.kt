// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.graphics.BitmapFactory
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.SeekBar
import android.widget.TextView
import androidx.activity.addCallback
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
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
class Viewer3dActivity : AppCompatActivity(), GlSceneView.Listener {

    private lateinit var binding: ActivityViewer3dBinding
    private val worker = Executors.newSingleThreadExecutor()

    @Volatile private var session = 0L
    private var tempFile: File? = null
    private var loaded: Viewer3dLoader.Loaded? = null

    private var selectedId = 0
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

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        binding = ActivityViewer3dBinding.inflate(layoutInflater)
        setContentView(binding.root)

        val uri = intent.data
        val title = intent.getStringExtra(EXTRA_TITLE) ?: uri?.lastPathSegment?.substringAfterLast('/') ?: ""
        binding.titleText.text = title
        binding.statsText.text = ""
        binding.glView.listener = this

        binding.btnBack.setOnClickListener { leave() }
        binding.btnFit.setOnClickListener { binding.glView.fitView() }
        binding.btnFitAll.setOnClickListener { binding.glView.fitAll() }
        binding.btnAgentView.setOnClickListener { showAgentView() }
        binding.btnFps.setOnClickListener { runFpsTest() }
        binding.btnCloseProps.setOnClickListener { clearSelection() }
        binding.sectionSeek.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar, progress: Int, fromUser: Boolean) {
                applySection(progress)
            }

            override fun onStartTrackingTouch(seekBar: SeekBar) {}

            override fun onStopTrackingTouch(seekBar: SeekBar) {}
        })
        onBackPressedDispatcher.addCallback(this) {
            if (binding.propertyPanel.visibility == View.VISIBLE) clearSelection() else leave()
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
                Viewer3dLoader.load(sid).getOrThrow()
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
        binding.glView.setModel(l.mesh)
        binding.btnFitAll.visibility = if (l.mesh.hasOutliers) View.VISIBLE else View.GONE
        updateStats()
        when {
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
    private fun leave() {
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
        binding.btnAgentView.isEnabled = enabled
        binding.btnFps.isEnabled = enabled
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
        binding.glView.setSelected(id)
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
                reply.onSuccess { showPanel(PropertyText.fromIfc(it, labels)) }
                    .onFailure { showPanel(PropertyText.Panel(guid, getString(R.string.prop_load_failed, it.message ?: ""), emptyList())) }
            }
        }
    }

    private fun clearSelection() {
        selectedId = 0
        propertySeq++
        binding.glView.setSelected(0)
        binding.propertyPanel.visibility = View.GONE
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

    // ------------------------------------------------------------------ agent view and frame rate

    private fun showAgentView() {
        val l = loaded ?: return
        val sid = session
        val zWorld = if (sectionEnabled) l.mesh.centre[2] + sectionZRel else null
        val guid = if (l.kind == "ifc") l.mesh.guidOf(selectedId) else null
        setControlsEnabled(false)
        binding.statsText.text = getString(R.string.viewer_agent_busy)
        worker.execute {
            val r = Viewer3dLoader.agentView(sid, zWorld, guid)
            runOnUiThread {
                if (isDestroyed) return@runOnUiThread
                setControlsEnabled(true)
                updateStats()
                r.onSuccess { showAgentDialog(it) }
                    .onFailure { showBanner(getString(R.string.agent_view_failed, it.message ?: "")) }
            }
        }
    }

    private fun showAgentDialog(v: Viewer3dLoader.AgentView) {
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
        val info = TextView(this).apply {
            text = getString(R.string.agent_view_info, "${v.width} x ${v.height}", v.ms)
            setPadding(0, dp(8), 0, 0)
        }
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(8), dp(16), 0)
            addView(image, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(info)
        }
        AlertDialog.Builder(this)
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
    }
}
