// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Typeface
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity

/**
 * Settings of the local API for agents (phase 5): the two switches (both off by default), the port, the token and
 * ready-made example commands. Built in code like the other panels of the app; no layout file.
 */
class ApiActivity : AppCompatActivity() {
    private lateinit var settings: ApiSettings
    private lateinit var root: LinearLayout

    private val askNotifications = registerForActivityResult(ActivityResultContracts.RequestPermission()) {
        // the server runs without it (the notification is just hidden), so the answer does not matter
        setHttp(true)
    }

    /** The language chosen in Settings applies to this screen too (see [AppLanguageContext]). */
    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLanguageContext.wrap(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        title = getString(R.string.api_title)
        settings = ApiRuntime.settings(this)
        val scroll = ScrollView(this)
        root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(16.dp, 16.dp, 16.dp, 24.dp)
        }
        scroll.addView(root)
        // The theme has no action bar, so the screen draws its own header: a "Back" button and the title.
        val heading = TextView(this).apply {
            text = getString(R.string.api_title)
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
            setBackgroundColor(getColor(R.color.panelDark))
            setPadding(12.dp, 10.dp, 12.dp, 10.dp)
            addView(back, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(heading, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = 12.dp })
        }
        val page = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(header, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        }
        setContentView(page)
        render()
    }

    override fun onResume() {
        super.onResume()
        ApiService.lastError?.let {
            Toast.makeText(this, getString(R.string.api_start_failed, it), Toast.LENGTH_LONG).show()
            ApiService.lastError = null
        }
        render()
    }

    private val Int.dp: Int get() = (this * resources.displayMetrics.density).toInt()

    private fun text(s: String, size: Float = 14f, bold: Boolean = false, mono: Boolean = false, selectable: Boolean = false) =
        TextView(this).apply {
            text = s
            textSize = size
            setTextColor(getColor(R.color.textPrimary))
            if (bold) setTypeface(typeface, Typeface.BOLD)
            if (mono) typeface = Typeface.MONOSPACE
            setTextIsSelectable(selectable)
            setPadding(0, 6.dp, 0, 6.dp)
        }

    private fun button(label: String, onClick: () -> Unit) = Button(this).apply {
        text = label
        isAllCaps = false
        setOnClickListener { onClick() }
    }

    private fun copy(label: String, value: String) {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText(label, value))
        Toast.makeText(this, R.string.api_copied, Toast.LENGTH_SHORT).show()
    }

    private fun setHttp(on: Boolean) {
        settings.httpEnabled = on
        if (on) ApiService.start(this) else ApiService.stop(this)
        // the service needs a moment to bind the port; show the state after it
        root.postDelayed({ render() }, 400)
    }

    private fun render() {
        root.removeAllViews()
        root.addView(text(getString(R.string.api_intro)))

        // --- HTTP
        root.addView(text(getString(R.string.api_http_title), 16f, bold = true))
        root.addView(Switch(this).apply {
            text = getString(R.string.api_http_switch, settings.port)
            isChecked = settings.httpEnabled
            setOnCheckedChangeListener { _, on ->
                if (on == settings.httpEnabled) return@setOnCheckedChangeListener
                if (on && Build.VERSION.SDK_INT >= 33 &&
                    checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
                ) {
                    askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
                } else {
                    setHttp(on)
                }
            }
        })
        root.addView(text(getString(R.string.api_http_hint), 12f))
        root.addView(button(getString(R.string.api_port_change)) { askPort() })

        // --- Intent
        root.addView(text(getString(R.string.api_intent_title), 16f, bold = true))
        root.addView(Switch(this).apply {
            text = getString(R.string.api_intent_switch)
            isChecked = settings.intentEnabled
            setOnCheckedChangeListener { _, on -> settings.intentEnabled = on }
        })
        root.addView(text(getString(R.string.api_intent_hint), 12f))

        // --- token
        root.addView(text(getString(R.string.api_token_title), 16f, bold = true))
        val token = settings.token
        root.addView(text(token, 12f, mono = true, selectable = true))
        root.addView(LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            addView(button(getString(R.string.api_copy)) { copy("token", token) })
            addView(button(getString(R.string.api_regenerate)) { confirmRegenerate() })
        })

        // --- C18.7: a second token, which only reads
        root.addView(text(getString(R.string.api_read_token_title), 16f, bold = true))
        root.addView(text(getString(R.string.api_read_token_hint), 12f))
        val readToken = settings.readToken
        if (readToken == null) {
            root.addView(button(getString(R.string.api_read_token_make)) {
                settings.makeReadToken()
                render()
            })
        } else {
            root.addView(text(readToken, 12f, mono = true, selectable = true))
            root.addView(LinearLayout(this).apply {
                orientation = LinearLayout.HORIZONTAL
                addView(button(getString(R.string.api_copy)) { copy("read token", readToken) })
                addView(button(getString(R.string.api_read_token_revoke)) {
                    settings.revokeReadToken()
                    render()
                })
            })
        }

        // --- examples
        root.addView(text(getString(R.string.api_example_title), 16f, bold = true))
        val curl = "curl -s -H 'Authorization: Bearer $token' http://127.0.0.1:${settings.port}/health\n\n" +
            "curl -s -H 'Authorization: Bearer $token' -T model.ifc http://127.0.0.1:${settings.port}/files/model.ifc\n\n" +
            "curl -s -H 'Authorization: Bearer $token' -d '{\"op\":\"find\",\"file\":\"model.ifc\",\"selector\":\"IfcWall\"}' " +
            "http://127.0.0.1:${settings.port}/call"
        root.addView(text(curl, 11f, mono = true, selectable = true))
        root.addView(button(getString(R.string.api_copy)) { copy("curl", curl) })
        val am = "am broadcast -n com.sikkatu.sikkatucad/.ApiReceiver -a ${ApiRuntime.ACTION_CALL} " +
            "--es token $token --es op '{\"op\":\"health\"}' --es reply_path reply.json"
        root.addView(text(am, 11f, mono = true, selectable = true))
        root.addView(button(getString(R.string.api_copy)) { copy("am", am) })
        root.addView(text(getString(R.string.api_dir_line, ApiRuntime.apiDir(this).absolutePath), 12f, selectable = true))
        root.addView(View(this).apply { minimumHeight = 24.dp })
    }

    private fun askPort() {
        val input = EditText(this).apply {
            inputType = InputType.TYPE_CLASS_NUMBER
            setText(settings.port.toString())
            CadUi.styleInput(this)
        }
        AlertDialog.Builder(this)
            .setTitle(R.string.api_port_change)
            .setMessage(getString(R.string.api_port_range, ApiSettings.MIN_PORT, ApiSettings.MAX_PORT))
            .setView(input)
            .setPositiveButton(android.R.string.ok) { _, _ ->
                val p = input.text.toString().trim().toIntOrNull()
                if (p == null || !ApiSettings.isValidPort(p)) {
                    Toast.makeText(this, R.string.api_port_bad, Toast.LENGTH_SHORT).show()
                } else {
                    settings.port = p
                    if (settings.httpEnabled) { // restart on the new port
                        ApiService.stop(this)
                        ApiService.start(this)
                    }
                    root.postDelayed({ render() }, 400)
                }
            }
            .setNegativeButton(android.R.string.cancel, null)
            .show()
    }

    private fun confirmRegenerate() {
        AlertDialog.Builder(this)
            .setTitle(R.string.api_regenerate)
            .setMessage(R.string.api_regenerate_confirm)
            .setPositiveButton(android.R.string.ok) { _, _ ->
                settings.regenerateToken()
                render()
            }
            .setNegativeButton(android.R.string.cancel, null)
            .show()
    }
}
