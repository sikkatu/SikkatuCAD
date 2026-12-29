// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Typeface
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.method.LinkMovementMethod
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.text.util.Linkify
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AlertDialog

/** What the Settings panels of the drawing screen and of the 3D screen have in common: the README and the links. */
object AppInfoUi {

    /** The version and the build, the last thing in the settings: a touch copies it, to be sent along with what is wrong. */
    fun buildLine(ctx: Context): String = "SikkatuCAD ${AppBuild.of(ctx).line { id, args -> ctx.getString(id, *args) }}"

    /** Copies [buildLine] and returns the words to show for it. */
    fun copyBuild(ctx: Context): String {
        val line = buildLine(ctx)
        ctx.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText("SikkatuCAD", line))
        return ctx.getString(R.string.build_copied, line)
    }

    /** The full README and license text in a scrollable dialog: headings, bullets, bold, links. */
    fun showReadme(activity: Activity) {
        fun dp(v: Int): Int = CadUi.dp(activity, v)
        val column = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(22), dp(10), dp(22), dp(6))
        }
        // not a string: those end at 32 KB, and the Russian and the Thai one are longer
        val readme = activity.resources.openRawResource(R.raw.readme).use { it.reader().readText() }
        MiniMarkdown.parse(readme).forEachIndexed { index, block ->
            when (block) {
                is MiniMarkdown.Block.Heading -> column.addView(TextView(activity).apply {
                    text = styled(block.text)
                    textSize = when (block.level) { 1 -> 20f; 2 -> 18f; else -> 15f }
                    setTypeface(typeface, Typeface.BOLD)
                    setTextColor(activity.getColor(R.color.accent))
                    setPadding(0, if (index == 0) 0 else dp(18), 0, dp(6))
                })
                is MiniMarkdown.Block.Bullet -> column.addView(LinearLayout(activity).apply {
                    orientation = LinearLayout.HORIZONTAL
                    setPadding(dp(2), dp(3), 0, dp(3))
                    addView(TextView(context).apply {
                        text = "•"
                        textSize = 14f
                        setTextColor(activity.getColor(R.color.accent))
                    }, LinearLayout.LayoutParams(dp(16), LinearLayout.LayoutParams.WRAP_CONTENT))
                    addView(TextView(context).apply {
                        text = styled(block.text)
                        textSize = 14f
                        setTextColor(activity.getColor(R.color.panelTextPrimary))
                        setLinkTextColor(activity.getColor(R.color.accent))
                        movementMethod = LinkMovementMethod.getInstance()
                        setLineSpacing(0f, 1.1f)
                    }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
                })
                is MiniMarkdown.Block.Para -> column.addView(TextView(activity).apply {
                    text = styled(block.text)
                    textSize = 14f
                    setTextColor(activity.getColor(R.color.panelTextPrimary))
                    setLinkTextColor(activity.getColor(R.color.accent))
                    movementMethod = LinkMovementMethod.getInstance()
                    setLineSpacing(0f, 1.1f)
                    setPadding(0, dp(2), 0, dp(4))
                })
            }
        }
        val scroll = ScrollView(activity)
        scroll.addView(column)
        AlertDialog.Builder(activity)
            .setTitle(activity.getString(R.string.ui_view_readme))
            .setView(scroll)
            .setPositiveButton(android.R.string.ok, null)
            .show()
    }

    /** `**bold**` and `code` of a text of the app as spans; web addresses become links. */
    private fun styled(text: String): CharSequence {
        val out = SpannableStringBuilder()
        for (run in MiniMarkdown.runs(text)) {
            val start = out.length
            out.append(run.text)
            if (run.bold) out.setSpan(StyleSpan(Typeface.BOLD), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            if (run.code) out.setSpan(TypefaceSpan("monospace"), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        // only what starts with http(s)://: a name such as API.md or an address such as 127.0.0.1 is not a link
        Linkify.addLinks(out, Regex("""https?://[^\s)\]]+""").toPattern(), null)
        return out
    }

    /** Open a web address in the browser; false when nothing on the device can show it. */
    fun openLink(activity: Activity, url: String): Boolean =
        runCatching { activity.startActivity(Intent(Intent.ACTION_VIEW, android.net.Uri.parse(url))) }.isSuccess

    const val GITHUB = "https://github.com/sikkatu/SikkatuCAD"
    const val TG_CHANNEL = "https://t.me/sikkatu"
    const val TG_CHAT = "https://t.me/sikkatuCAD"
}
