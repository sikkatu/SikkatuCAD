// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.Table.Look
import com.sikkatu.sikkatucad.Table.Sheet
import com.sikkatu.sikkatucad.Table.column
import com.sikkatu.sikkatucad.Table.escape
import java.io.OutputStream
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/** [Table]s as a workbook of Excel (.xlsx, Office Open XML). */
object Xlsx {

    private const val MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
    private const val RELS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    private const val PACKAGE = "http://schemas.openxmlformats.org/package/2006"
    private const val TYPES = "application/vnd.openxmlformats-officedocument.spreadsheetml"
    private const val DECLARATION = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"

    /** The number formats of [Table.DIGITS]: as it is, whole, two digits after the sign, three, one. */
    private val FORMATS = listOf(0, 3, 4, 164, 165)

    fun write(sheets: List<Sheet>, to: OutputStream) {
        val names = Table.names(sheets)
        ZipOutputStream(to).use { zip ->
            fun part(name: String, xml: String) {
                zip.putNextEntry(ZipEntry(name))
                zip.write((DECLARATION + xml).toByteArray(Charsets.UTF_8))
                zip.closeEntry()
            }
            part("[Content_Types].xml", buildString {
                append("<Types xmlns=\"$PACKAGE/content-types\">")
                append("<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>")
                append("<Default Extension=\"xml\" ContentType=\"application/xml\"/>")
                append("<Override PartName=\"/xl/workbook.xml\" ContentType=\"$TYPES.sheet.main+xml\"/>")
                append("<Override PartName=\"/xl/styles.xml\" ContentType=\"$TYPES.styles+xml\"/>")
                for (i in sheets.indices) append("<Override PartName=\"/xl/worksheets/sheet${i + 1}.xml\" ContentType=\"$TYPES.worksheet+xml\"/>")
                append("</Types>")
            })
            part("_rels/.rels", "<Relationships xmlns=\"$PACKAGE/relationships\"><Relationship Id=\"rId1\" Type=\"$RELS/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")
            part("xl/workbook.xml", buildString {
                append("<workbook xmlns=\"$MAIN\" xmlns:r=\"$RELS\"><sheets>")
                names.forEachIndexed { i, n -> append("<sheet name=\"${escape(n)}\" sheetId=\"${i + 1}\" r:id=\"rId${i + 1}\"/>") }
                append("</sheets>")
                if (sheets.any { it.filter }) {
                    append("<definedNames>")
                    sheets.forEachIndexed { i, s ->
                        if (s.filter) append("<definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"$i\" hidden=\"1\">'${escape(names[i].replace("'", "''"))}'!${filterRange(s, true)}</definedName>")
                    }
                    append("</definedNames>")
                }
                append("</workbook>")
            })
            part("xl/_rels/workbook.xml.rels", buildString {
                append("<Relationships xmlns=\"$PACKAGE/relationships\">")
                for (i in sheets.indices) append("<Relationship Id=\"rId${i + 1}\" Type=\"$RELS/worksheet\" Target=\"worksheets/sheet${i + 1}.xml\"/>")
                append("<Relationship Id=\"rId${sheets.size + 1}\" Type=\"$RELS/styles\" Target=\"styles.xml\"/></Relationships>")
            })
            part("xl/styles.xml", styles())
            val dialect = object : Table.Dialect {
                override val comma = ","
                override fun cell(at: String) = at
                override fun cell(sheet: Int, at: String) = "'${names[sheet].replace("'", "''")}'!$at"
                override fun range(from: String, to: String) = "$from:$to"
            }
            sheets.forEachIndexed { i, s -> part("xl/worksheets/sheet${i + 1}.xml", sheet(s, dialect)) }
        }
    }

    private fun filterRange(s: Sheet, fixed: Boolean): String {
        val d = if (fixed) "$" else ""
        return "${d}A$d${s.head}:$d${column(s.widths.size - 1)}$d${maxOf(s.rows.size, s.head)}"
    }

    /** The styles in the order of [Look], each for words and then for the numbers of [Table.DIGITS]. */
    private fun styles(): String = buildString {
        append("<styleSheet xmlns=\"$MAIN\"><numFmts count=\"2\"><numFmt numFmtId=\"164\" formatCode=\"#,##0.000\"/><numFmt numFmtId=\"165\" formatCode=\"#,##0.0\"/></numFmts>")
        append("<fonts count=\"3\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"14\"/><name val=\"Calibri\"/></font></fonts>")
        append("<fills count=\"5\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill>")
        for (rgb in listOf("FFD9E1EA", "FFF1F4F7", "FFFFF6D6")) append("<fill><patternFill patternType=\"solid\"><fgColor rgb=\"$rgb\"/><bgColor indexed=\"64\"/></patternFill></fill>")
        append("</fills><borders count=\"2\"><border><left/><right/><top/><bottom/><diagonal/></border><border>")
        for (side in listOf("left", "right", "top", "bottom")) append("<$side style=\"thin\"><color rgb=\"FFB8C0C8\"/></$side>")
        append("<diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>")
        append("<cellXfs count=\"${Look.entries.size * (FORMATS.size + 1)}\">")
        for (look in Look.entries) {
            val font = when (look) { Look.PLAIN, Look.NOTE -> 0; Look.TITLE -> 2; else -> 1 }
            val fill = when (look) { Look.HEAD -> 2; Look.SECTION -> 3; Look.INPUT -> 4; else -> 0 }
            val border = if (look == Look.TITLE || look == Look.NOTE) 0 else 1
            for ((place, format) in (listOf(0) + FORMATS).withIndex()) {
                append("<xf numFmtId=\"$format\" fontId=\"$font\" fillId=\"$fill\" borderId=\"$border\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyAlignment=\"1\">")
                append(
                    when (look) {
                        Look.TITLE, Look.NOTE -> "<alignment vertical=\"center\"/>"
                        Look.HEAD -> "<alignment horizontal=\"center\" vertical=\"center\" wrapText=\"1\"/>"
                        else -> "<alignment vertical=\"top\"${if (place == 0) " wrapText=\"1\"" else ""}/>"
                    },
                )
                append("</xf>")
            }
        }
        append("</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>")
    }

    private fun style(look: Look, decimals: Int?): Int {
        val place = decimals?.let { d -> Table.DIGITS.indexOf(d).also { require(it >= 0) { "no format with $d digits" } } + 1 } ?: 0
        return look.ordinal * (FORMATS.size + 1) + place
    }

    private fun sheet(s: Sheet, dialect: Table.Dialect): String = buildString {
        append("<worksheet xmlns=\"$MAIN\"><sheetPr><pageSetUpPr fitToPage=\"1\"/></sheetPr>")
        append("<sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"${s.head}\" topLeftCell=\"A${s.head + 1}\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>")
        append("<sheetFormatPr defaultRowHeight=\"15\"/><cols>")
        s.widths.forEachIndexed { i, w -> append("<col min=\"${i + 1}\" max=\"${i + 1}\" width=\"$w\" customWidth=\"1\"/>") }
        append("</cols><sheetData>")
        s.rows.forEachIndexed { r, row ->
            append("<row r=\"${r + 1}\">")
            row.forEachIndexed { c, cell ->
                val at = "${column(c)}${r + 1}"
                when (cell) {
                    null -> Table.lookOfEmpty(row)?.let { append("<c r=\"$at\" s=\"${style(it, null)}\"/>") }
                    is Table.Text -> append("<c r=\"$at\" s=\"${style(cell.look, null)}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">${escape(cell.text)}</t></is></c>")
                    is Table.Number -> {
                        append("<c r=\"$at\" s=\"${style(cell.look, cell.decimals)}\">")
                        cell.formula?.let { append("<f>${escape(it(dialect))}</f>") }
                        if (cell.value.isFinite()) append("<v>${Table.digits(cell.value)}</v>")
                        append("</c>")
                    }
                }
            }
            append("</row>")
        }
        append("</sheetData>")
        if (s.filter) append("<autoFilter ref=\"${filterRange(s, false)}\"/>")
        append("<pageMargins left=\"0.4\" right=\"0.4\" top=\"0.5\" bottom=\"0.5\" header=\"0.3\" footer=\"0.3\"/>")
        append("<pageSetup paperSize=\"9\" orientation=\"landscape\" fitToWidth=\"1\" fitToHeight=\"0\"/></worksheet>")
    }
}
