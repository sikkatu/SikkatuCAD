// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import kotlin.math.hypot
import org.json.JSONObject

/**
 * A page of a PDF as a drawing with lines and letters of its own, that can be measured and edited. A plan that a program
 * for drawings has printed holds them; a scan holds only a picture, and that goes under a sketch ([UnderlayPanel]).
 */
class PdfDrawing(private val host: SheetHost, private val make: (Ask) -> Unit) {
    /** One page of the file. [scale]: how many times smaller it is than the house, when the page says so. */
    class Page(val number: Int, val width: Double, val height: Double, val lines: Int, val texts: Int, val pictures: Int, val scale: Double?) {
        val drawn: Boolean get() = lines > 0 || texts > 0
    }

    /** The drawing to make: [name], of [page] of [file] at [scale]; [into]: written over that file; [then]: it is on the sheet. */
    class Ask(val name: String, val file: File, val page: Int, val scale: Double, val into: File?, val then: (File) -> Unit)

    /** The pages of the PDF in [file] that have something drawn. */
    fun pages(file: File): List<Page> = pagesOf(CadBridge.call(0L, JSONObject().put("op", "pdf_pages").put("path", file.path)).getOrThrow()).filter { it.drawn }

    /** Asks for the page and its scale. */
    fun ask(name: String, file: File, pages: List<Page>) {
        val fields = listOfNotNull(
            FormField("page", say(R.string.pdf_page), FormField.Kind.CHOICE, "${pages[0].number}", pages.map { "${it.number}" }, pages.map(::told)).takeIf { pages.size > 1 },
            FormField("scale", say(R.string.pdf_scale), FormField.Kind.NUMBER, pages.singleOrNull()?.scale?.let { LivePanel.format(it, if (it % 1.0 == 0.0) 0 else 2) }.orEmpty()),
        )
        host.ask(if (pages.size == 1) told(pages[0]) else name, fields, say(R.string.pdf_make)) { p ->
            val page = pages.firstOrNull { "${it.number}" == p.optString("page") } ?: pages[0]
            val typed = p.optDouble("scale").takeIf { it.isFinite() && it > 0.0 }
            val scale = typed ?: page.scale
            make(Ask(name, file, page.number, scale ?: UNKNOWN, null) { made ->
                if (scale == null) byLength(name, file, page.number, made)
                else host.say(say(R.string.pdf_made, LivePanel.format(scale, if (scale % 1.0 == 0.0) 0 else 2)))
            })
        }
    }

    /** The page says no scale: a finger goes along a length that is written on it, and the drawing is made anew. */
    private fun byLength(name: String, file: File, page: Int, made: File) {
        host.closePanel()
        host.draw("LINE", WORDS) { pts ->
            if (pts == null || pts.size < 2) {
                host.say(say(R.string.pdf_no_scale))
                return@draw
            }
            val drawn = hypot(pts[1].x - pts[0].x, pts[1].y - pts[0].y)
            host.ask(say(R.string.ul_scale), listOf(FormField("length", say(R.string.ul_length, say(R.string.sk_unit_mm)), FormField.Kind.NUMBER)), say(R.string.ed_apply)) { p ->
                val scale = scaleOf(drawn, p.optDouble("length"))
                if (scale == null) {
                    host.say(say(R.string.pdf_no_scale))
                    return@ask
                }
                make(Ask(name, file, page, scale, made) { host.say(say(R.string.pdf_made, LivePanel.format(scale, 1))) })
            }
        }
    }

    private fun told(p: Page): String {
        val scale = p.scale?.let { "1:" + LivePanel.format(it, if (it % 1.0 == 0.0) 0 else 2) } ?: say(R.string.pdf_scale_unknown)
        return say(R.string.pdf_page_is, p.number, LivePanel.format(p.width, 0), LivePanel.format(p.height, 0), p.lines, p.texts, scale)
    }

    private fun say(id: Int, vararg args: Any): String = host.screen.getString(id, *args)

    companion object {
        /** What a page is read at until the person has said its scale. */
        const val UNKNOWN = 100.0

        private val WORDS = DrawWords(
            R.string.ul_scale_next,
            mapOf(DrawTool.Prompt.START to R.string.ul_scale_start, DrawTool.Prompt.END to R.string.ul_scale_end, DrawTool.Prompt.CONFIRM to R.string.ul_scale_check),
            snaps = true,
        )

        /** The scale of a page on which [drawn] at 1:[UNKNOWN] is really [real] long. */
        fun scaleOf(drawn: Double, real: Double): Double? =
            (UNKNOWN * real / drawn).takeIf { it.isFinite() && it > 0.0 }

        fun pagesOf(reply: JSONObject): List<Page> {
            val list = reply.optJSONArray("pages") ?: return emptyList()
            return List(list.length()) { i ->
                val p = list.getJSONObject(i)
                val size = p.getJSONArray("size_mm")
                val scale = p.optJSONArray("scales")?.optJSONObject(0)?.optDouble("scale")?.takeIf { it.isFinite() && it > 0.0 }
                Page(p.getInt("page"), size.getDouble(0), size.getDouble(1), p.optInt("lines") + p.optInt("fills"), p.optInt("texts"), p.optInt("pictures"), scale)
            }
        }
    }
}
