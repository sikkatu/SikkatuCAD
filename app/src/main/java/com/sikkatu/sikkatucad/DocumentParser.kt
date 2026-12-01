// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.net.Uri
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.Charset
import java.nio.charset.CodingErrorAction

/**
 * Entry point for opening a drawing (spec 5.3.3, block D of the review ТЗ).
 *
 * Geometry is no longer parsed here: DWG and DXF both go through the Rust
 * bridge (`SceneLoader`). What is left is the part that has no Rust twin:
 *  - routing by extension and file content (PDF / binary DXF / DWG / DXF),
 *  - the DWG version preview card,
 *  - the raw DXF text kept for the lossless text export (`DxfLosslessEditor`),
 *  - MTEXT -> plain text for the translation rows (`plainTextForDisplay`).
 */
class DocumentParser(private val activity: MainActivity) {

    fun parse(uri: Uri, fileName: String): ParsedCadFile {
        val extension = fileName.substringAfterLast('.', "").lowercase()
        return when (extension) {
            "dxf" -> parseDxfByContent(uri, fileName)
            "pdf" -> throw IOException(activity.getString(R.string.s0005))
            "dwg" -> parsedDwg(uri, fileName)
            else -> {
                val header = readHeader(uri, 6)
                when {
                    readHeader(uri, 4) == "%PDF" -> throw IOException(activity.getString(R.string.s0005))
                    header.startsWith("AC10") -> parsedDwg(uri, fileName)
                    !looksLikeDxf(uri) -> throw IOException(
                        activity.getString(R.string.ui_unsupported_format, extension.ifBlank { "?" })
                    )
                    else -> parseDxfByContent(uri, fileName)
                }
            }
        }
    }

    /** Cheap content sniff for the `else` extension branch (fix C4): a real
     *  DXF carries a SECTION chain or the AutoCAD Binary DXF signature. */
    private fun looksLikeDxf(uri: Uri): Boolean {
        val head = readHeadBytes(uri, 512).toString(Charsets.ISO_8859_1)
        return head.contains("SECTION") || head.startsWith("AutoCAD Binary DXF")
    }

    /**
     * Dispatch .dxf files by their actual content, not just the extension:
     * a binary DXF is refused with a clear message, a DWG renamed to .dxf is
     * opened as DWG, everything else is a text DXF.
     */
    private fun parseDxfByContent(uri: Uri, fileName: String): ParsedCadFile {
        val head = readHeadBytes(uri, 64)
        val headAscii = head.toString(Charsets.ISO_8859_1)
        return when {
            headAscii.startsWith("AutoCAD Binary DXF") ->
                throw IOException(activity.getString(R.string.s0502))
            readHeader(uri, 6).startsWith("AC10") ->
                parsedDwg(uri, fileName)
            else ->
                parsedDxf(uri, fileName)
        }
    }

    /**
     * Open a text DXF through the Rust scene pipeline (block D). The bridge
     * session stays open (the translation panel reuses it); the raw text is
     * kept next to the scene only for `DxfLosslessEditor`.
     * A file the bridge cannot read is an error, never an empty drawing.
     */
    private fun parsedDxf(uri: Uri, fileName: String): ParsedCadFile.Dxf {
        val scene = SceneLoader.load(activity, uri, fileName).getOrElse { cause ->
            throw IOException(activity.getString(R.string.ui_dxf_read_failed, cause.message ?: "?"), cause)
        }
        val raw = try {
            readRawDxf(uri)
        } catch (t: Throwable) {
            runCatching { CadBridge.close(scene.sessionId) }   // no orphan Rust session on a failed read
            throw t
        }
        return ParsedCadFile.Dxf(
            document = scene.document.copy(rawDxf = raw.text, rawDxfCharset = raw.charset.name()),
            sessionId = scene.sessionId
        )
    }

    /** Open a DWG through the Rust scene pipeline (fix B1): preview + scene
     *  document + a live bridge session. When the bridge refuses the file
     *  only the version card (preview) is shown. */
    private fun parsedDwg(uri: Uri, fileName: String): ParsedCadFile.Dwg {
        val preview = parseDwg(uri, fileName)
        val scene = SceneLoader.load(activity, uri, fileName).getOrNull()
            ?: return ParsedCadFile.Dwg(preview)
        return ParsedCadFile.Dwg(preview, scene.document, scene.sessionId)
    }

    private fun parseDwg(uri: Uri, fileName: String): DwgPreview {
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
            note = activity.getString(R.string.s0007)
        )
    }

    /** Public wrapper: clean text for UI display (no MTEXT codes). */
    fun plainTextForDisplay(raw: String): String = plainCadText(raw)

    private data class RawDxfText(val text: String, val charset: Charset)

    /**
     * Raw DXF text for the lossless text export. Decoded the way the Rust
     * reader (acadrust) decodes it, so both see the same characters: BOM
     * first, then UTF-8 when the bytes are valid UTF-8, otherwise the code
     * page named by $DWGCODEPAGE (old Russian DXF: ANSI_1251), else Latin-1.
     */
    private fun readRawDxf(uri: Uri): RawDxfText {
        val bytes = activity.contentResolver.openInputStream(uri).use { input ->
            requireNotNull(input) { activity.getString(R.string.s0476) }
            input.readBytes()
        }
        detectBomCharset(bytes)?.let { bom ->
            return RawDxfText(bytes.toString(bom).removePrefix("\uFEFF"), bom)
        }
        decodeStrict(bytes, Charsets.UTF_8)?.let { return RawDxfText(it, Charsets.UTF_8) }
        val legacy = declaredCharset(bytes) ?: Charsets.ISO_8859_1
        return RawDxfText(bytes.toString(legacy), legacy)
    }

    private fun decodeStrict(bytes: ByteArray, charset: Charset): String? = try {
        charset.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
            .decode(ByteBuffer.wrap(bytes))
            .toString()
    } catch (e: CharacterCodingException) {
        null
    }

    /** Charset named by the header variable $DWGCODEPAGE (DXF before 2007);
     *  null when it is missing or unknown. Same code pages as acadrust. */
    private fun declaredCharset(bytes: ByteArray): Charset? {
        val head = String(bytes, 0, minOf(bytes.size, 32 * 1024), Charsets.ISO_8859_1)
        val at = head.indexOf("\$DWGCODEPAGE")
        if (at < 0) return null
        // lines: "$DWGCODEPAGE", "  3", "ANSI_1251"
        val name = head.substring(at).split(Regex("\r\n|\n|\r")).getOrNull(2)?.trim()?.lowercase()
            ?: return null
        val javaName = when {
            name.startsWith("ansi_125") || name == "ansi_874" -> "windows-" + name.removePrefix("ansi_")
            name == "ansi_932" -> "windows-31j"
            name == "ansi_936" || name == "gb2312" -> "GBK"
            name == "ansi_949" || name == "korean" -> "EUC-KR"
            name == "ansi_950" || name == "big5" -> "Big5"
            name.startsWith("dos") -> "IBM" + name.removePrefix("dos")
            name.startsWith("iso8859-") -> "ISO-8859-" + name.removePrefix("iso8859-")
            else -> return null
        }
        return runCatching { Charset.forName(javaName) }.getOrNull()
    }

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

    private fun detectBomCharset(bytes: ByteArray): Charset? {
        if (bytes.size >= 3 &&
            bytes[0] == 0xEF.toByte() &&
            bytes[1] == 0xBB.toByte() &&
            bytes[2] == 0xBF.toByte()
        ) {
            return Charset.forName("UTF-8")
        }
        if (bytes.size >= 2 && bytes[0] == 0xFF.toByte() && bytes[1] == 0xFE.toByte()) {
            return Charset.forName("UTF-16LE")
        }
        if (bytes.size >= 2 && bytes[0] == 0xFE.toByte() && bytes[1] == 0xFF.toByte()) {
            return Charset.forName("UTF-16BE")
        }
        return null
    }
}

/**
 * Convert MTEXT/TEXT to readable form: strip AutoCAD formatting codes.
 * Twin of the Rust `scene_build::plain_text` (the scene already carries text in
 * this form) — change both together. `DxfLosslessEditor` uses it to tell a
 * really edited text from one that merely differs in formatting codes.
 */
fun plainCadText(raw: String): String {
    var t = raw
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
