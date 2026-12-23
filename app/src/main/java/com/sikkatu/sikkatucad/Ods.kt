// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.Table.Look
import com.sikkatu.sikkatucad.Table.Sheet
import com.sikkatu.sikkatucad.Table.column
import com.sikkatu.sikkatucad.Table.escape
import java.io.OutputStream
import java.util.zip.CRC32
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/**
 * [Table]s as an OpenDocument spreadsheet (.ods, ISO/IEC 26300): the format of LibreOffice and OpenOffice that belongs to
 * no company; Excel, Google Sheets and OnlyOffice read it too.
 */
object Ods {

    private const val MIME = "application/vnd.oasis.opendocument.spreadsheet"
    private const val DECLARATION = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"
    private const val NS = "urn:oasis:names:tc:opendocument:xmlns"
    private const val SPACES = "xmlns:office=\"$NS:office:1.0\" xmlns:style=\"$NS:style:1.0\" xmlns:text=\"$NS:text:1.0\" xmlns:table=\"$NS:table:1.0\" " +
        "xmlns:fo=\"$NS:xsl-fo-compatible:1.0\" xmlns:number=\"$NS:datastyle:1.0\" xmlns:config=\"$NS:config:1.0\" xmlns:of=\"$NS:of:1.2\" office:version=\"1.3\""

    fun write(sheets: List<Sheet>, to: OutputStream) {
        val names = Table.names(sheets)
        ZipOutputStream(to).use { zip ->
            // the first file of the archive says what it is, as it is and not packed: programs look at these bytes
            val mime = MIME.toByteArray(Charsets.US_ASCII)
            zip.putNextEntry(
                ZipEntry("mimetype").apply {
                    method = ZipEntry.STORED
                    size = mime.size.toLong()
                    compressedSize = size
                    crc = CRC32().apply { update(mime) }.value
                },
            )
            zip.write(mime)
            zip.closeEntry()
            fun part(name: String, xml: String) {
                zip.putNextEntry(ZipEntry(name))
                zip.write((DECLARATION + xml).toByteArray(Charsets.UTF_8))
                zip.closeEntry()
            }
            part("META-INF/manifest.xml", buildString {
                append("<manifest:manifest xmlns:manifest=\"$NS:manifest:1.0\" manifest:version=\"1.3\">")
                append("<manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" manifest:media-type=\"$MIME\"/>")
                for (name in listOf("content.xml", "styles.xml", "settings.xml")) append("<manifest:file-entry manifest:full-path=\"$name\" manifest:media-type=\"text/xml\"/>")
                append("</manifest:manifest>")
            })
            part("styles.xml", styles())
            part("settings.xml", settings(sheets, names))
            part("content.xml", content(sheets, names))
        }
    }

    private fun content(sheets: List<Sheet>, names: List<String>): String = buildString {
        fun quoted(sheet: Int) = "'${names[sheet].replace("'", "''")}'"
        val dialect = object : Table.Dialect {
            override val comma = ";"
            override fun cell(at: String) = "[.$at]"
            override fun cell(sheet: Int, at: String) = "[$${quoted(sheet)}.$at]"
            override fun range(from: String, to: String) = "[.$from:.$to]"
        }
        val widths = sheets.flatMap { it.widths }.distinct()
        append("<office:document-content $SPACES><office:automatic-styles>")
        for (w in widths) append("<style:style style:name=\"w$w\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"${w * 2 + 1}mm\"/></style:style>")
        append("<style:style style:name=\"row\" style:family=\"table-row\"><style:table-row-properties style:use-optimal-row-height=\"true\"/></style:style>")
        append("<style:style style:name=\"sheet\" style:family=\"table\" style:master-page-name=\"Default\"><style:table-properties table:display=\"true\"/></style:style>")
        for (d in Table.DIGITS) {
            if (d == Table.AS_IT_IS) continue
            append("<number:number-style style:name=\"n$d\"><number:number number:decimal-places=\"$d\" number:min-decimal-places=\"$d\" number:min-integer-digits=\"1\" number:grouping=\"true\"/></number:number-style>")
        }
        for (look in Look.entries) for (d in listOf<Int?>(null) + Table.DIGITS) append(cellStyle(look, d))
        append("</office:automatic-styles><office:body><office:spreadsheet>")
        sheets.forEachIndexed { i, s ->
            append("<table:table table:name=\"${escape(names[i])}\" table:style-name=\"sheet\">")
            for (w in s.widths) append("<table:table-column table:style-name=\"w$w\"/>")
            s.rows.forEachIndexed { r, row ->
                // the head stands on every printed page
                if (r == 0) append("<table:table-header-rows>")
                append("<table:table-row table:style-name=\"row\">")
                val empty = Table.lookOfEmpty(row)
                for (cell in row) append(cell(cell, empty, dialect))
                if (row.isEmpty()) append("<table:table-cell/>")
                append("</table:table-row>")
                if (r == minOf(s.head, s.rows.size) - 1) append("</table:table-header-rows>")
            }
            append("</table:table>")
        }
        if (sheets.any { it.filter }) {
            append("<table:database-ranges>")
            sheets.forEachIndexed { i, s ->
                val end = "${column(s.widths.size - 1)}${maxOf(s.rows.size, s.head)}"
                if (s.filter) append("<table:database-range table:name=\"filter$i\" table:target-range-address=\"${escape("${quoted(i)}.A${s.head}:${quoted(i)}.$end")}\" table:display-filter-buttons=\"true\"/>")
            }
            append("</table:database-ranges>")
        }
        append("</office:spreadsheet></office:body></office:document-content>")
    }

    private fun name(look: Look, decimals: Int?) = "${look.name.lowercase()}${decimals?.let { if (it == Table.AS_IT_IS) "n" else "$it" }.orEmpty()}"

    private fun cellStyle(look: Look, decimals: Int?): String = buildString {
        val format = decimals?.takeIf { it != Table.AS_IT_IS }?.let { " style:data-style-name=\"n$it\"" }.orEmpty()
        append("<style:style style:name=\"${name(look, decimals)}\" style:family=\"table-cell\" style:parent-style-name=\"Default\"$format>")
        val fill = when (look) { Look.HEAD -> "#d9e1ea"; Look.SECTION -> "#f1f4f7"; Look.INPUT -> "#fff6d6"; else -> null }
        val free = look == Look.TITLE || look == Look.NOTE
        append("<style:table-cell-properties")
        fill?.let { append(" fo:background-color=\"$it\"") }
        if (!free) append(" fo:border=\"0.5pt solid #b8c0c8\"")
        if (!free && decimals == null) append(" fo:wrap-option=\"wrap\"")
        append(" style:vertical-align=\"${if (look == Look.HEAD || free) "middle" else "top"}\"/>")
        if (look == Look.HEAD) append("<style:paragraph-properties fo:text-align=\"center\"/>")
        if (look == Look.TITLE) append("<style:text-properties fo:font-size=\"14pt\" fo:font-weight=\"bold\"/>")
        if (look == Look.HEAD || look == Look.SECTION || look == Look.INPUT) append("<style:text-properties fo:font-weight=\"bold\"/>")
        append("</style:style>")
    }

    private fun cell(cell: Table.Cell?, empty: Look?, dialect: Table.Dialect): String = when (cell) {
        null -> if (empty == null) "<table:table-cell/>" else "<table:table-cell table:style-name=\"${name(empty, null)}\"/>"
        is Table.Text -> "<table:table-cell table:style-name=\"${name(cell.look, null)}\" office:value-type=\"string\">${paragraphs(cell.text)}</table:table-cell>"
        is Table.Number -> buildString {
            append("<table:table-cell table:style-name=\"${name(cell.look, cell.decimals)}\"")
            cell.formula?.let { append(" table:formula=\"of:=${escape(it(dialect))}\"") }
            if (cell.value.isFinite()) append(" office:value-type=\"float\" office:value=\"${Table.digits(cell.value)}\"><text:p>${Table.shown(cell)}</text:p></table:table-cell>") else append("/>")
        }
    }

    /** Each line a paragraph; more than one space in a row has a sign of its own, or it would be read as one. */
    private fun paragraphs(text: String): String = text.split('\n').joinToString("") { line ->
        val spaced = Regex(" {2,}|^ | $").replace(escape(line.replace('\t', ' '))) { "<text:s text:c=\"${it.value.length}\"/>" }
        "<text:p>$spaced</text:p>"
    }

    /** The page a table is printed on: across, all columns on one page. */
    private fun styles(): String = buildString {
        append("<office:document-styles $SPACES><office:styles><style:default-style style:family=\"table-cell\"><style:text-properties style:font-name=\"Liberation Sans\" fo:font-family=\"'Liberation Sans', Arial, sans-serif\" fo:font-size=\"10pt\"/></style:default-style>")
        append("<style:style style:name=\"Default\" style:family=\"table-cell\"/></office:styles>")
        append("<office:automatic-styles><style:page-layout style:name=\"page\"><style:page-layout-properties fo:page-width=\"297mm\" fo:page-height=\"210mm\" style:print-orientation=\"landscape\" ")
        append("fo:margin-top=\"12mm\" fo:margin-bottom=\"12mm\" fo:margin-left=\"10mm\" fo:margin-right=\"10mm\" style:scale-to-X=\"1\"/></style:page-layout></office:automatic-styles>")
        append("<office:master-styles><style:master-page style:name=\"Default\" style:page-layout-name=\"page\"/></office:master-styles></office:document-styles>")
    }

    /** The heads that stay in sight. */
    private fun settings(sheets: List<Sheet>, names: List<String>): String = buildString {
        fun item(name: String, type: String, value: Any) = append("<config:config-item config:name=\"$name\" config:type=\"$type\">$value</config:config-item>")
        append("<office:document-settings $SPACES><office:settings><config:config-item-set config:name=\"ooo:view-settings\"><config:config-item-map-indexed config:name=\"Views\"><config:config-item-map-entry>")
        item("ViewId", "string", "view1")
        append("<config:config-item-map-named config:name=\"Tables\">")
        sheets.forEachIndexed { i, s ->
            append("<config:config-item-map-entry config:name=\"${escape(names[i])}\">")
            item("HorizontalSplitMode", "short", 0)
            item("VerticalSplitMode", "short", 2)
            item("VerticalSplitPosition", "int", s.head)
            item("ActiveSplitRange", "short", 2)
            item("PositionBottom", "int", s.head)
            append("</config:config-item-map-entry>")
        }
        append("</config:config-item-map-named>")
        item("ActiveTable", "string", escape(names[0]))
        append("</config:config-item-map-entry></config:config-item-map-indexed></config:config-item-set></office:settings></office:document-settings>")
    }
}
