// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.MiniMarkdown.Block
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The texts of the app as the Android resource compiler makes them. A raw line break inside a `<string>` is folded
 * into a space there (only `\n` stays a line break), so a text that is read as lines (the README) must spell them `\n`.
 */
class ResourceStringsTest {

    private fun resDir(): File =
        listOf("src/main/res", "app/src/main/res").map { File(it) }.first { it.isDirectory }

    /** `name -> raw text between the tags` of every `<string>` of the `strings*.xml` files of one values folder. */
    private fun rawStrings(folder: String): Map<String, String> {
        val out = LinkedHashMap<String, String>()
        File(resDir(), folder).listFiles { f -> f.name.startsWith("strings") && f.name.endsWith(".xml") }!!.forEach { file ->
            Regex("""<string name="([^"]+)"[^>]*>(.*?)</string>""", RegexOption.DOT_MATCHES_ALL)
                .findAll(file.readText()).forEach { out[it.groupValues[1]] = it.groupValues[2] }
        }
        return out
    }

    /** What aapt2 makes of an unquoted `<string>`: runs of white space fold into one space, backslash escapes apply. */
    private fun compiled(raw: String): String {
        val text = raw.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'")
        val out = StringBuilder()
        var pendingSpace = false
        var i = 0
        while (i < text.length) {
            val c = text[i]
            if (c == '\\' && i + 1 < text.length) {
                if (pendingSpace && out.isNotEmpty()) out.append(' ')
                pendingSpace = false
                out.append(
                    when (val e = text[i + 1]) {
                        'n' -> '\n'
                        't' -> '\t'
                        else -> e
                    }
                )
                i += 2
            } else {
                if (c.isWhitespace()) {
                    pendingSpace = true
                } else {
                    if (pendingSpace && out.isNotEmpty()) out.append(' ')
                    pendingSpace = false
                    out.append(c)
                }
                i++
            }
        }
        return out.toString()
    }

    /** The README that the app shows in the language of a values folder. */
    private fun readme(folder: String) = File(resDir(), folder.replace("values", "raw") + "/readme.md").readText().trim()

    /** aapt2 puts the words STRING_TOO_LARGE in the place of a longer one, and builds the app all the same. */
    @Test
    fun noStringIsTooLongForThePackage() {
        for (folder in resDir().listFiles { f -> f.isDirectory && f.name.startsWith("values") }!!.map { it.name }) {
            val long = rawStrings(folder).filter { compiled(it.value).toByteArray().size > 32_767 }.keys
            assertTrue("longer than an Android string can be, in $folder: $long", long.isEmpty())
        }
    }

    @Test
    fun noStringHasARawLineBreak() {
        for (folder in listOf("values", "values-ru", "values-zh", "values-es", "values-th")) {
            val bad = rawStrings(folder).filter { it.value.contains('\n') }.keys
            assertTrue("raw line breaks (write \\n) in $folder: $bad", bad.isEmpty())
        }
    }

    @Test
    fun theReadmeIsHeadingsBulletsAndParagraphsInEveryLanguage() {
        val shapes = HashMap<String, List<Int>>()
        for (folder in listOf("values", "values-ru", "values-zh", "values-es", "values-th")) {
            val text = readme(folder)
            val blocks = MiniMarkdown.parse(text)
            val headings = blocks.filterIsInstance<Block.Heading>()
            val bullets = blocks.filterIsInstance<Block.Bullet>()
            assertTrue("$folder headings: ${headings.size}", headings.size >= 6)
            assertTrue("$folder bullets: ${bullets.size}", bullets.size >= 20)
            assertTrue("$folder: no heading may swallow the text", headings.all { it.text.length < 40 })
            assertTrue("$folder: it starts with a paragraph", blocks.first() is Block.Para)
            assertTrue("$folder: Markdown that the app does not draw is left in the text", listOf("](", "```", "![").none { text.contains(it) })
            assertFalse("$folder: a stray asterisk", text.replace("**", "").contains('*'))
            shapes[folder] = headings.map { it.level }
        }
        // the five READMEs are the same document: the same headings of the same levels in the same order
        assertEquals(shapes["values"], shapes["values-ru"])
        assertEquals(shapes["values"], shapes["values-zh"])
        assertEquals(shapes["values"], shapes["values-es"])
        assertEquals(shapes["values"], shapes["values-th"])
    }

    private fun sourceDir(): File =
        listOf("src/main/java/com/sikkatu/sikkatucad", "app/src/main/java/com/sikkatu/sikkatucad").map { File(it) }.first { it.isDirectory }

    @Test
    fun everyResourceOfTheButtonTableExists() {
        val text = File(sourceDir(), "ButtonGlyphs.kt").readText()
        val strings = rawStrings("values").keys
        val icons = File(resDir(), "drawable").listFiles()!!.map { it.nameWithoutExtension }.toSet()
        val usedStrings = Regex("""R\.string\.(\w+)""").findAll(text).map { it.groupValues[1] }.toSet()
        val usedIcons = Regex("""R\.drawable\.(\w+)""").findAll(text).map { it.groupValues[1] }.toSet()
        assertTrue("no such string: ${usedStrings - strings}", (usedStrings - strings).isEmpty())
        assertTrue("no such drawable: ${usedIcons - icons}", (usedIcons - icons).isEmpty())
        assertTrue("the table looks empty", usedStrings.size > 60 && usedIcons.size > 30)
    }

    @Test
    fun everyTooltipIsTranslatedAndNoButtonLabelEndsInDots() {
        val tips = rawStrings("values").keys.filter { it.startsWith("tip_") }
        assertTrue(tips.size > 60)
        for (folder in listOf("values-ru", "values-zh", "values-es", "values-th")) {
            val other = rawStrings(folder)
            assertTrue("untranslated tips in $folder: ${tips - other.keys}", (tips - other.keys).isEmpty())
        }
        // a button says what it does, without trailing dots; "…" is for texts that tell of a running job
        for (folder in listOf("values", "values-ru", "values-zh", "values-es", "values-th")) {
            val labels = rawStrings(folder).filterKeys { (it.startsWith("ed_") || it.startsWith("ifc_")) && it != "ed_ltype" }
            val dotted = labels.filter { it.value.contains("…") || it.value.contains("...") }.keys
            assertTrue("button labels with dots in $folder: $dotted", dotted.isEmpty())
        }
    }

    @Test
    fun everyPromptAndNumberOfTheLiveDrawingHasItsWordsInEveryLanguage() {
        val panel = File(sourceDir(), "DrawPanel.kt").readText()
        val names = LinkedHashSet<String>()
        for (p in DrawTool.Prompt.values()) {
            assertTrue("DrawPanel does not map the prompt ${p.name}", panel.contains("DrawTool.Prompt.${p.name} -> R.string.dr_p_${p.name}"))
            names += "dr_p_${p.name}"
        }
        val types = listOf("LINE", "RECT", "CIRCLE", "ARC", "POLYGON", "ELLIPSE", "LWPOLYLINE", "DIMENSION", "TEXT", "MTEXT", "POINT",
            "CIRCLE2P", "CIRCLE3P", "ARC3P", "LEADER", "BLOCK", "SMARTPEN")
        for (type in types) {
            for (f in DrawTool(type, Point2(0.0, 0.0), 100.0).fields()) {
                val mapped = Regex("\"${f.key}\" -> R\\.string\\.(dr_f_[A-Za-z0-9_]+)").find(panel)
                assertTrue("DrawPanel has no label for the number '${f.key}' of $type", mapped != null)
                names += mapped!!.groupValues[1]
            }
        }
        listOf("dr_numbers", "dr_undo_point", "dr_cancel", "tip_draw_add", "tip_draw_undo", "tip_draw_cancel", "tip_draw_numbers").forEach { names += it }
        for (folder in listOf("values", "values-ru", "values-zh", "values-es", "values-th")) {
            val have = rawStrings(folder)
            for (n in names) assertTrue("$folder has no $n", have.containsKey(n) && compiled(have.getValue(n)).isNotBlank())
        }
    }

    @Test
    fun everyDrawingToolHasALabelAnIconAndAButtonInTheToolsPanel() {
        val kinds = listOf(
            "SMARTPEN", "LINE", "LWPOLYLINE", "RECT", "POLYGON", "CIRCLE", "CIRCLE2P", "CIRCLE3P", "ARC", "ARC3P", "ELLIPSE",
            "TEXT", "MTEXT", "LEADER", "DIMENSION", "POINT", "BLOCK"
        )
        val glyphs = File(sourceDir(), "ButtonGlyphs.kt").readText()
        val main = File(sourceDir(), "MainActivity.kt").readText()
        val label = File(sourceDir(), "ObjectText.kt").readText().substringAfter("fun typeName").substringBefore("else -> type")
        for (kind in kinds) {
            assertTrue("the tools panel has no button for $kind", main.contains("\"$kind\""))
            assertTrue("ObjectText.typeName does not know $kind", label.contains("\"$kind\""))
            val icon = Regex("\"$kind\"[A-Z\", 0-9]* -> R\\.drawable\\.(ic_[a-z0-9_]+)").find(glyphs)
            assertTrue("ButtonGlyphs.forObjectType has no icon for $kind", icon != null)
            assertTrue("the icon ${icon!!.groupValues[1]} of $kind is missing", File(resDir(), "drawable/${icon.groupValues[1]}.xml").isFile)
            for (folder in listOf("values", "values-ru", "values-zh", "values-es", "values-th")) {
                assertTrue("$folder has no ed_type_$kind", rawStrings(folder).containsKey("ed_type_$kind"))
            }
        }
    }

    /** С31: what may stay as in English in Spanish: names of formats and programs, units, marks and symbols, and the few
     *  words that are spelt the same. */
    private val sameInSpanish = setOf(
        "app_name", "open_3d", "prop_guid", "prop_no_value", "api_intent_title", "api_token_title",
        "ui_guid", "color_rgb_line", "meas_xy", "meas_xyz", "meas_shift", "meas_shift3", "meas_angle",
        "ifc_layer_mm", "scale_unit_mm", "scale_unit_cm", "scale_unit_m", "scale_unit_km", "live_x", "live_y", "live_z",
        "loads_u_t", "loads_u_kn", "loads_u_kg_m2", "loads_u_kpa", "loads_u_kg_m", "loads_u_kn_m", "loads_u_kg_m3", "loads_u_kn_m3", "loads_t_kn",
        "results_u_mm", "results_u_t_m", "results_u_kn_m", "results_u_kg_m_m", "results_u_kn_m_m",
        "unit_dm", "unit_um", "unit_nm", "unit_yd", "unit_mi", "unit_squared", "unit_cubed",
        "s0109", "inbox_file_line", "nt_said", "nt_left_text", "sk_area", "ifc_take_over_left", "c30_sheet_item",
        // words that are the same in Spanish
        "panel_default", "cc_change", "lay_row", "lay_cm2", "lay_amount", "lay_amount_was", "ifc_layer_material", "ifc_layers_total", "ed_factor", "ed_f_visible", "sys_gas", "cmp_no", "lc_center", "look_no", "clash_t_xyz", "ids_material", "takeoff_unit_kg", "takeoff_unit_kg_m3",
    )

    @Test
    fun spanishHasEveryStringWithItsPlaceholdersAndNothingLeftInEnglish() {
        val en = rawStrings("values")
        val es = rawStrings("values-es")
        assertEquals("keys of values-es", en.keys, es.keys)
        val holes = Regex("""%(\d+\$)?[-#+ 0,(]*\d*(\.\d+)?[sdfx%]""")
        for ((k, v) in en) {
            val e = es.getValue(k)
            assertTrue("empty in values-es: $k", compiled(e).isNotBlank())
            assertEquals("placeholders of $k", holes.findAll(v).map { it.value }.sorted().toList(), holes.findAll(e).map { it.value }.sorted().toList())
            if (k !in sameInSpanish) assertTrue("$k is English in values-es: $v", e != v)
        }
    }

    /** Every string that has a word in English has one in Thai letters, but the names and the units that Thai writes the same way. */
    @Test
    fun thaiHasEveryStringWithItsPlaceholdersAndNothingLeftInEnglish() {
        val en = rawStrings("values")
        val th = rawStrings("values-th")
        assertEquals("keys of values-th", en.keys, th.keys)
        val holes = Regex("""%(\d+\$)?[-#+ 0,(]*\d*(\.\d+)?[sdfx%]""")
        val same = setOf("app_name", "prop_guid", "ui_guid", "api_intent_title", "color_rgb_line", "loads_t_kn", "unit_um", "unit_nm")
        for ((k, v) in en) {
            val t = th.getValue(k)
            assertEquals("placeholders of $k", holes.findAll(v).map { it.value }.sorted().toList(), holes.findAll(t).map { it.value }.sorted().toList())
            val word = Regex("[A-Za-z]{3,}").containsMatchIn(holes.replace(v, ""))
            if (word && k !in same && !k.startsWith("loads_u_") && !k.startsWith("results_u_")) assertTrue("$k is not in Thai: $t", t.any { it in '\u0E01'..'\u0E5B' })
        }
    }

    /** "52 objects": the forms that each language has for a number; a form that is missing is a crash or a wrong word. */
    @Test
    fun everyCountHasTheFormsOfItsLanguage() {
        val forms = mapOf(
            "values" to setOf("one", "other"), "values-ru" to setOf("one", "few", "many", "other"),
            "values-zh" to setOf("other"), "values-es" to setOf("one", "many", "other"), "values-th" to setOf("other"),
        )
        val names = HashMap<String, Set<String>>()
        for ((folder, expected) in forms) {
            val text = File(resDir(), "$folder/strings_counts.xml").readText()
            val counts = Regex("""<plurals name="([^"]+)">(.*?)</plurals>""", RegexOption.DOT_MATCHES_ALL).findAll(text).toList()
            names[folder] = counts.map { it.groupValues[1] }.toSet()
            for (count in counts) {
                val items = Regex("""<item quantity="(\w+)">([^<]+)</item>""").findAll(count.groupValues[2]).toList()
                assertEquals("$folder ${count.groupValues[1]}", expected, items.map { it.groupValues[1] }.toSet())
                for (item in items) assertTrue("the number is in “${item.groupValues[2]}”", item.groupValues[2].contains("%1\$s"))
            }
        }
        assertTrue(names.getValue("values").isNotEmpty())
        for (folder in forms.keys) assertEquals("counts of $folder", names["values"], names[folder])
    }

    /**
     * The first strings of the app came from a machine: "collect" stood for "favorites", "illustrate" for "explanation",
     * "one-click annotation" for the overall size. None of these words comes back, and "experimental" does not either:
     * other programs read the DWG files that the app writes.
     */
    @Test
    fun noneOfTheOldWordsIsLeft() {
        val words = mapOf(
            "values" to listOf("managed", "escrow", "illustrate", "collected", "canceled collection", "compressed package", "dedicated directory",
                "labeling", "one-click", "entities", "parse failed", "experimental"),
            "values-ru" to listOf("управляем", "эскроу", "иллюстрир", "собирать", "собрано", "коллекци", "сущност", "размер границы", "рекордн",
                "сжатом пакете", "маркировк", "аннотаци", "идентифицир", "каталог", "регенерац", "тапн", "рисунк", "эксперим"),
            "values-zh" to listOf("托管", "边界尺寸", "一键标注", "管理模式", "专用目录", "工艺文件", "实验"),
            "values-es" to listOf("administrad", "medida del marco", "con un toque", "ilustración", "entidades", "carpeta propia", "experimental"),
        )
        for ((folder, list) in words) {
            for ((key, text) in rawStrings(folder)) {
                for (word in list) assertFalse("$folder $key: $text", text.lowercase().contains(word))
            }
        }
    }

    /** On a phone only the beginning of a long label is seen: the two "Save" buttons differ there. */
    @Test
    fun theFormatStandsAtTheBeginningOfASaveButton() {
        for (folder in listOf("values", "values-ru", "values-zh", "values-es", "values-th")) {
            val strings = rawStrings(folder)
            for ((key, format) in listOf("ed_save_dxf" to "DXF", "ed_save_dwg" to "DWG", "ui_save_dxf_lang" to "DXF", "ui_save_dwg_lang" to "DWG")) {
                val label = compiled(strings.getValue(key))
                assertEquals("the second word of “$label” ($folder)", format, label.split(' ', '（', '(')[1])
            }
        }
    }

    /** The tab that the README names is on the screen under that name. */
    @Test
    fun theReadmeNamesTheTabsAsTheScreenDoes() {
        for (folder in listOf("values", "values-ru", "values-zh", "values-es", "values-th")) {
            val strings = rawStrings(folder)
            val path = strings.getValue("action_file") + " → " + strings.getValue("s0255")
            assertTrue("“$path” in the README of $folder", readme(folder).contains(path))
            assertTrue("the archive of one's own files in $folder", readme(folder).contains(strings.getValue("export_mine")))
        }
    }

    @Test
    fun aRawLineBreakIsFoldedByTheCompiler() {
        assertEquals("a b", compiled("a\nb"))
        assertEquals("a\nb", compiled("a\\nb"))
    }
}
