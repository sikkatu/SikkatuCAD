// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.net.Uri
import java.io.IOException

/**
 * Entry point for opening a drawing (spec 5.3.3, block D of the review ТЗ).
 *
 * Geometry is no longer parsed here: DWG and DXF both go through the Rust
 * bridge (`SceneLoader`). What is left is the part that has no Rust twin:
 *  - routing by extension and file content (PDF / DWG / DXF),
 *  - the DWG version preview card,
 *  - MTEXT -> plain text for the translation rows (`plainTextForDisplay`).
 */
class DocumentParser(private val activity: MainActivity) {

    fun parse(uri: Uri, fileName: String): ParsedCadFile {
        val extension = fileName.substringAfterLast('.', "").lowercase()
        return when (extension) {
            "dxf" -> parseDxfByContent(uri, fileName)
            "pdf" -> throw IOException(activity.getString(R.string.pdf_not_opened))
            "dwg" -> parsedDwg(uri, fileName)
            else -> {
                val header = readHeader(uri, 6)
                when {
                    readHeader(uri, 4) == "%PDF" -> throw IOException(activity.getString(R.string.pdf_not_opened))
                    header.startsWith("AC10") -> parsedDwg(uri, fileName)
                    !looksLikeDxf(uri) -> throw IOException(
                        activity.getString(R.string.ui_unsupported_format, extension.ifBlank { "?" })
                    )
                    else -> parseDxfByContent(uri, fileName)
                }
            }
        }
    }

    /** The drawing with the edits that the app could not save before it was taken away. */
    fun restored(copy: Backups.Copy): ParsedCadFile {
        val session = copy.open().getOrThrow()
        val document = DrawingEditor(session).scene(copy.name).getOrElse {
            CadBridge.close(session)
            throw it
        }
        if (!copy.isDwg) return ParsedCadFile.Dxf(document, session)
        // the file itself may be out of reach by now: the copy does not need it
        val preview = runCatching { parseDwg(copy.uri, copy.name, note = "") }.getOrElse { DwgPreview(copy.name, "", activity.getString(R.string.s0005), "") }
        return ParsedCadFile.Dwg(preview, document, session)
    }

    /** Cheap content sniff for the `else` extension branch (fix C4): a real
     *  DXF carries a SECTION chain or the AutoCAD Binary DXF signature. */
    private fun looksLikeDxf(uri: Uri): Boolean {
        val head = readHeadBytes(uri, 512).toString(Charsets.ISO_8859_1)
        return head.contains("SECTION") || head.startsWith("AutoCAD Binary DXF")
    }

    /**
     * Dispatch .dxf files by their actual content, not just the extension:
     * a DWG renamed to .dxf is opened as DWG, everything else is a DXF, text or
     * binary: the core reads both.
     */
    private fun parseDxfByContent(uri: Uri, fileName: String): ParsedCadFile {
        return when {
            readHeader(uri, 6).startsWith("AC10") ->
                parsedDwg(uri, fileName)
            else ->
                parsedDxf(uri, fileName)
        }
    }

    /**
     * Open a DXF through the Rust scene pipeline (block D). The bridge
     * session stays open (the translation panel and the editor reuse it).
     * A file the bridge cannot read is an error, never an empty drawing.
     */
    private fun parsedDxf(uri: Uri, fileName: String): ParsedCadFile.Dxf {
        val scene = SceneLoader.load(activity, uri, fileName).getOrElse { cause ->
            throw IOException(DrawingEditor.whyNotOpened(activity, cause, R.string.ui_dxf_read_failed), cause)
        }
        return ParsedCadFile.Dxf(document = scene.document, sessionId = scene.sessionId)
    }

    /** Open a DWG through the Rust scene pipeline (fix B1): preview + scene
     *  document + a live bridge session. When the bridge refuses the file
     *  only a card is shown: why, and the version of the file (preview). */
    private fun parsedDwg(uri: Uri, fileName: String): ParsedCadFile.Dwg {
        val scene = SceneLoader.load(activity, uri, fileName).getOrElse { cause ->
            return ParsedCadFile.Dwg(parseDwg(uri, fileName, DrawingEditor.whyNotOpened(activity, cause, R.string.dwg_read_failed)))
        }
        return ParsedCadFile.Dwg(parseDwg(uri, fileName, note = ""), scene.document, scene.sessionId)
    }

    /** What the header of a DWG says; [note] is why the drawing in it cannot be shown. */
    private fun parseDwg(uri: Uri, fileName: String, note: String): DwgPreview {
        val versionCode = readHeader(uri, 6)
        val readable = when (versionCode) {
            "AC1015" -> "AutoCAD 2000"
            "AC1018" -> "AutoCAD 2004"
            "AC1021" -> "AutoCAD 2007"
            "AC1024" -> "AutoCAD 2010"
            "AC1027" -> "AutoCAD 2013"
            "AC1032" -> "AutoCAD 2018"
            else -> if (versionCode.startsWith("AC10")) "AutoCAD DWG" else activity.getString(R.string.s0005)
        }
        return DwgPreview(
            fileName = fileName,
            versionCode = versionCode.ifBlank { activity.getString(R.string.s0006) },
            readableVersion = readable,
            note = note
        )
    }

    /** Public wrapper: clean text for UI display (no MTEXT codes). */
    fun plainTextForDisplay(raw: String): String = plainCadText(raw)

    private fun readHeader(uri: Uri, count: Int): String {
        activity.contentResolver.openInputStream(uri).use { input ->
            requireNotNull(input) { activity.getString(R.string.s0477) }
            val bytes = ByteArray(count)
            val size = input.read(bytes)
            if (size <= 0) return ""
            return bytes.copyOf(size).toString(Charsets.US_ASCII).replace("\u0000", "").trim()
        }
    }

    private fun readHeadBytes(uri: Uri, count: Int): ByteArray {
        activity.contentResolver.openInputStream(uri).use { input ->
            requireNotNull(input) { activity.getString(R.string.s0477) }
            val bytes = ByteArray(count)
            var total = 0
            while (total < count) {
                val size = input.read(bytes, total, count - total)
                if (size <= 0) break
                total += size
            }
            return if (total == count) bytes else bytes.copyOf(total)
        }
    }

}

/**
 * Convert MTEXT/TEXT to readable form: strip AutoCAD formatting codes.
 * Twin of the Rust `scene_build::plain_text` (the scene already carries text in
 * this form) — change both together.
 */
fun plainCadText(raw: String): String {
    // \U+00B0 -> "°": letters outside of the code page of a drawing
    var t = raw.replace(Regex("""\\U\+([0-9A-Fa-f]{4})""")) { it.groupValues[1].toInt(16).toChar().toString() }
    // Stacking \S top^bottom; -> top/bottom (empty bottom -> just top)
    t = t.replace(Regex("""\\S([^;{}]*);""")) { m ->
        val body = m.groupValues[1]
        val parts = body.split("^")
        val top = parts.firstOrNull().orEmpty().trim()
        val bottom = parts.getOrNull(1).orEmpty().trim()
        if (bottom.isEmpty()) { if (top.equals("о", true) || top.equals("o", true)) "°" else top } else top + "/" + bottom
    }
    // Paragraph line break \P
    t = t.replace("""\P""", "\n")
    // Commands with argument up to ';' (\f..;, \W..;, \H..;, \pqc;, \pt..;)
    t = t.replace(Regex("""\\[A-Za-z][^;\\{}]*;"""), "")
    // \A + attachment code: often without ';' (\A1{...}) — otherwise the digit stays in text
    t = t.replace(Regex("""\\A[0-9]*"""), "")
    // Single commands without ';'
    t = t.replace(Regex("""\\[A-Za-z]"""), "")
    // MTEXT paragraph grouping braces and any escape backslash left over
    // (\~, \\, \{ ...) — the Rust twin drops them too
    t = t.replace("{", "").replace("}", "").replace("\\", "")
    // AutoCAD special symbols
    t = t.replace("%%d", "°").replace("%%D", "°")
        .replace("%%c", "Ø").replace("%%C", "Ø")
        .replace("%%p", "±").replace("%%P", "±")
    t = t.replace("~", " ")
    return t.trim()
}
