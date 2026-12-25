// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

/**
 * What the Rust core offers to the API transports (spec phase 5, section 8). Two calls, both take the JSON of one
 * request ({"op":..., "session":..., "file":...}) and know the open sessions themselves:
 *  - [call] returns `"<HTTP status> <JSON envelope>"`, for example `200 {"data":{...},"ok":true}` or
 *    `404 {"error":{"code":"no_session","msg":"..."},"ok":false}`. The status is chosen in Rust (one table for
 *    every transport), the transports only pass it on;
 *  - [callBytes] returns the binary reply (`view` / `view_set`: a bundle, `glb`: the file) or an empty array when
 *    the request failed (the reason is what [call] answers to the same request).
 */
interface ApiBackend {
    /** [allowPath]: an absolute `"path"` in the request is accepted (Intent transport) or refused (HTTP). */
    fun call(request: String, allowPath: Boolean): String
    fun callBytes(request: String, allowPath: Boolean): ByteArray

    /** [call] for the token that only reads (C18.7): the core refuses an op that changes something. */
    fun callRead(request: String, allowPath: Boolean): String =
        "403 " + ApiRouter.errorJson("forbidden", "this backend has no read-only calls")
}

/** The answer of the Intent transport: [status] is the HTTP-like code (200 = ok), [text] the JSON envelope. */
class IntentReply(val status: Int, val text: String) {
    val ok: Boolean get() = status == 200
}

/** One answer of the router; exactly one of [body] / [file] is set (or neither for an empty body). */
class HttpReply(
    val status: Int,
    val contentType: String,
    val body: ByteArray? = null,
    val file: File? = null,
    val headers: List<Pair<String, String>> = emptyList(),
)

/** A request as the server read it. Header names are lower case. [body] is limited to [contentLength] bytes. */
class HttpRequest(
    val method: String,
    val path: String,
    val query: Map<String, String>,
    val headers: Map<String, String>,
    val contentLength: Long,
    val body: InputStream,
)

/**
 * The part of the local API that does not need sockets: authorisation, the endpoint table, the upload directory
 * and the Intent entry. Pure JVM (no Android classes), so the unit tests run it as it is.
 *
 * Endpoints (all but /health need `Authorization: Bearer <token>`; the read-only token (C18.7) may call, fetch binary
 * replies and download and list files, not upload or delete, and the core refuses its ops that change something):
 *  - GET  /health                      {"ok":true,"version":...,"build":...,"api":1}, without a token
 *  - POST /call                        body = JSON request, answer = JSON envelope
 *  - POST /call-bin[?part=png|json|ids] binary answer of view / view_set / glb
 *  - PUT  /files/NAME                  upload (up to 64 MB) into the API directory; then {"file":"NAME"} in requests
 *  - GET  /files/NAME, GET /files      download, list (with `mtime_ms` and `sha256`; `?folder=F` lists one folder)
 *  - DELETE /files/NAME
 * NAME is `NAME` or `FOLDER/NAME` (one level); a folder is how a program hands over one set of files (a release).
 * The directory holds at most [MAX_FILES] files and [MAX_TOTAL_BYTES] bytes together.
 */
class ApiRouter(
    private val backend: ApiBackend,
    private val dir: File,
    private val version: String,
    /** Which build of that version: [AppBuild.code]. */
    private val build: String = "",
    private val maxFiles: Int = MAX_FILES,
    private val maxTotalBytes: Long = MAX_TOTAL_BYTES,
    private val readToken: () -> String? = { null },
    /**
     * 1.3.5 (Г2): an absolute `reply_path` / `reply_png` may not lie in these (the app's own data: its settings with
     * the token, its databases), except in the API directory and in [openRoots].
     */
    private val privateRoots: List<File> = emptyList(),
    private val openRoots: List<File> = emptyList(),
    private val token: () -> String,
) {
    /** What a token may do. */
    enum class Access { NONE, READ, FULL }

    private fun accessOf(given: String?): Access {
        if (given == null) return Access.NONE
        val g = given.toByteArray(Charsets.UTF_8)
        if (MessageDigest.isEqual(g, token().toByteArray(Charsets.UTF_8))) return Access.FULL // constant time
        val r = readToken()?.takeIf { it.isNotEmpty() } ?: return Access.NONE
        return if (MessageDigest.isEqual(g, r.toByteArray(Charsets.UTF_8))) Access.READ else Access.NONE
    }

    companion object {
        const val API_LEVEL = 1
        const val MAX_JSON_BYTES = 1L shl 20
        const val MAX_UPLOAD_BYTES = 64L shl 20
        const val MAX_FILES = 512
        const val MAX_TOTAL_BYTES = 1L shl 30
        private const val INTENT_REPLY_LIMIT = 150_000
        private val SAFE_NAME = Regex("^[A-Za-z0-9][A-Za-z0-9._-]{0,99}$")

        fun errorJson(code: String, msg: String): String =
            "{\"error\":{\"code\":\"$code\",\"msg\":\"${escape(msg)}\"},\"ok\":false}"

        private fun escape(s: String): String {
            val sb = StringBuilder(s.length + 8)
            for (c in s) {
                when {
                    c == '"' -> sb.append("\\\"")
                    c == '\\' -> sb.append("\\\\")
                    c == '\n' -> sb.append("\\n")
                    c == '\r' -> sb.append("\\r")
                    c == '\t' -> sb.append("\\t")
                    c < ' ' -> sb.append(String.format("\\u%04x", c.code))
                    else -> sb.append(c)
                }
            }
            return sb.toString()
        }

        /** `"404 {json}"` -> (404, "{json}"); anything else is an internal error of the bridge. */
        fun splitStatus(raw: String): Pair<Int, String> {
            val sp = raw.indexOf(' ')
            val status = if (sp in 3..3) raw.substring(0, sp).toIntOrNull() else null
            return if (status != null) status to raw.substring(sp + 1)
            else 500 to errorJson("internal", "bad reply of the core: " + raw.take(80))
        }

        /** One part of a name: a file name or a folder name. */
        fun isSafePart(part: String): Boolean = SAFE_NAME.matches(part)

        /** `NAME` or `FOLDER/NAME`: every part is safe, one level of folders. */
        fun isSafeName(name: String): Boolean {
            val parts = name.split('/')
            return parts.size in 1..2 && parts.all { isSafePart(it) }
        }

    /** How many times a SHA-256 was really computed (the cache keeps it from being computed again): for the tests. */
    val hashRuns = AtomicInteger(0)
    private val shaCache = ConcurrentHashMap<String, Triple<Long, Long, String>>()

    /** SHA-256 of a file in lower-case hexadecimal; cached by (path, size, modification time). */
    fun sha256(f: File): String {
        val key = f.absolutePath
        val size = f.length()
        val mtime = f.lastModified()
        shaCache[key]?.let { if (it.first == size && it.second == mtime) return it.third }
        val md = MessageDigest.getInstance("SHA-256")
        f.inputStream().use { input ->
            val buf = ByteArray(64 * 1024)
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                md.update(buf, 0, n)
            }
        }
        hashRuns.incrementAndGet()
        val hex = md.digest().joinToString("") { "%02x".format(it) }
        shaCache[key] = Triple(size, mtime, hex)
        return hex
        }
    }

    init {
        dir.mkdirs()
    }

    private fun json(status: Int, body: String) =
        HttpReply(status, "application/json; charset=utf-8", body.toByteArray(Charsets.UTF_8))

    private fun error(status: Int, code: String, msg: String, extra: List<Pair<String, String>> = emptyList()) =
        HttpReply(status, "application/json; charset=utf-8", errorJson(code, msg).toByteArray(Charsets.UTF_8), null, extra)

    private fun access(header: String?): Access {
        if (header == null || !header.startsWith("Bearer ")) return Access.NONE
        return accessOf(header.substring(7).trim())
    }

    /** A page in a browser can send requests to 127.0.0.1 under any host name it controls (DNS rebinding). */
    private fun hostOk(host: String?): Boolean {
        if (host == null) return false
        val h = host.trim().lowercase()
        val name = if (h.startsWith("[")) h.substringBefore(']') + "]" else h.substringBefore(':')
        return name == "127.0.0.1" || name == "localhost" || name == "[::1]"
    }

    fun handle(r: HttpRequest): HttpReply {
        if (!hostOk(r.headers["host"])) return error(403, "forbidden", "wrong Host header")
        if (r.path == "/health") {
            if (r.method != "GET") return error(405, "bad_args", "use GET")
            return json(200, "{\"api\":$API_LEVEL,\"ok\":true,\"version\":\"${escape(version)}\",\"build\":\"${escape(build)}\"}")
        }
        val access = access(r.headers["authorization"])
        if (access == Access.NONE) {
            return error(401, "unauthorized", "missing or wrong bearer token", listOf("WWW-Authenticate" to "Bearer"))
        }
        if (access == Access.READ && r.path.startsWith("/files/") && r.method != "GET") {
            return error(403, "forbidden", "this token only reads: it cannot upload or delete files")
        }
        return try {
            when {
                r.path == "/call" -> if (r.method == "POST") call(r, access) else error(405, "bad_args", "use POST")
                r.path == "/call-bin" -> if (r.method == "POST") callBin(r, access) else error(405, "bad_args", "use POST")
                r.path == "/files" -> if (r.method == "GET") listFiles(r.query["folder"]) else error(405, "bad_args", "use GET")
                r.path.startsWith("/files/") -> files(r, r.path.removePrefix("/files/"))
                else -> error(404, "bad_args", "unknown endpoint ${r.path}")
            }
        } catch (e: IOException) {
            error(500, "io", e.message ?: "I/O error")
        } catch (e: RuntimeException) {
            error(500, "internal", e.message ?: e.javaClass.simpleName)
        }
    }

    // ------------------------------------------------------------------ calls

    private fun readJsonBody(r: HttpRequest): String? {
        if (r.contentLength <= 0 || r.contentLength > MAX_JSON_BYTES) return null
        val buf = ByteArray(r.contentLength.toInt())
        var off = 0
        while (off < buf.size) {
            val n = r.body.read(buf, off, buf.size - off)
            if (n < 0) return null
            off += n
        }
        return String(buf, Charsets.UTF_8)
    }

    private fun call(r: HttpRequest, access: Access): HttpReply {
        val req = readJsonBody(r) ?: return error(400, "bad_args", "body must be a JSON request of 1 byte to 1 MB")
        val raw = if (access == Access.READ) backend.callRead(req, false) else backend.call(req, false)
        val (status, body) = splitStatus(raw)
        return json(status, body)
    }

    private fun callBin(r: HttpRequest, access: Access): HttpReply {
        val req = readJsonBody(r) ?: return error(400, "bad_args", "body must be a JSON request of 1 byte to 1 MB")
        val bytes = backend.callBytes(req, false)
        if (bytes.isEmpty()) {
            // The reason is what the JSON entry says to the same request. It is asked as the token that only reads asks,
            // whichever token came: an edit sent here by mistake (or on purpose, with the read token) is refused, not done.
            val (status, body) = splitStatus(backend.callRead(req, false))
            return when {
                status == 200 -> error(500, "internal", "empty binary reply")
                status == 403 && access == Access.FULL -> error(400, "bad_args", "this operation has no binary reply: send it to /call")
                else -> json(status, body)
            }
        }
        return when (r.query["part"]) {
            null -> HttpReply(200, "application/octet-stream", bytes, null, listOf("X-Sikkatu-Bundle" to "u32le-parts"))
            "json", "png", "ids" -> {
                val parts = try {
                    ViewBundle.unpack(bytes)
                } catch (e: IllegalArgumentException) {
                    return error(400, "bad_args", "this operation does not return a bundle: ${e.message}")
                }
                val png = parts.indexOfFirst { ViewBundle.isPng(it) }
                when (r.query["part"]) {
                    "json" -> HttpReply(200, "application/json; charset=utf-8", parts[0])
                    "png" -> if (png >= 0) HttpReply(200, "image/png", parts[png])
                    else error(404, "not_found", "the reply has no png part (ask with \"want\":[\"png\"])")
                    else -> {
                        val ids = parts.withIndex().firstOrNull { it.index > 0 && it.index != png }?.value
                        if (ids != null) HttpReply(200, "application/octet-stream", ids)
                        else error(404, "not_found", "the reply has no ids part (ask with \"want\":[\"ids\"])")
                    }
                }
            }
            else -> error(400, "bad_args", "part must be json, png or ids")
        }
    }

    // ------------------------------------------------------------------ files

    /** A file of the directory and its name for the API: `NAME` or `FOLDER/NAME`. Hidden files are not listed. */
    private class Entry(val name: String, val file: File)

    private fun allFiles(): List<Entry> {
        val out = ArrayList<Entry>()
        for (f in dir.listFiles() ?: emptyArray()) {
            if (f.name.startsWith(".")) continue
            if (f.isFile) {
                out += Entry(f.name, f)
            } else if (f.isDirectory && isSafePart(f.name)) {
                for (g in f.listFiles() ?: emptyArray()) {
                    if (g.isFile && !g.name.startsWith(".")) out += Entry("${f.name}/${g.name}", g)
                }
            }
        }
        return out.sortedBy { it.name }
    }

    private fun listFiles(folder: String?): HttpReply {
        if (folder != null && !isSafePart(folder)) return error(400, "bad_args", "folder: 1-100 characters A-Z a-z 0-9 . _ - , starting with a letter or digit")
        val shown = allFiles().filter { folder == null || it.name.startsWith("$folder/") }
        val items = shown.joinToString(",") {
            "{\"name\":\"${escape(it.name)}\",\"bytes\":${it.file.length()},\"mtime_ms\":${it.file.lastModified()},\"sha256\":\"${sha256(it.file)}\"}"
        }
        return json(200, "{\"data\":{\"dir\":\"${escape(dir.absolutePath)}\",\"files\":[$items]},\"ok\":true}")
    }

    private fun files(r: HttpRequest, name: String): HttpReply {
        if (!isSafeName(name)) return error(400, "bad_args", "file name: NAME or FOLDER/NAME, each 1-100 characters A-Z a-z 0-9 . _ - , starting with a letter or digit")
        val target = File(dir, name)
        return when (r.method) {
            "GET" -> if (target.isFile) HttpReply(200, "application/octet-stream", null, target) else error(404, "not_found", "no such file: $name")
            "DELETE" -> if (target.isFile && target.delete()) {
                // the last file of a folder takes the folder with it
                val parent = target.parentFile
                if (parent != null && parent != dir && parent.list()?.isEmpty() == true) parent.delete()
                json(200, "{\"data\":{\"deleted\":\"${escape(name)}\"},\"ok\":true}")
            } else error(404, "not_found", "no such file: $name")
            "PUT" -> upload(r, name, target)
            else -> error(405, "bad_args", "use GET, PUT or DELETE")
        }
    }

    private fun upload(r: HttpRequest, name: String, target: File): HttpReply {
        if (r.contentLength < 0) return error(411, "bad_args", "Content-Length is required")
        if (r.contentLength > MAX_UPLOAD_BYTES) return error(413, "bad_args", "upload is limited to ${MAX_UPLOAD_BYTES shr 20} MB")
        if (target.isDirectory) return error(409, "io", "a folder has the name $name")
        val held = allFiles()
        if (!target.exists() && held.size >= maxFiles) {
            return error(409, "io", "the API directory already holds $maxFiles files; DELETE some first")
        }
        val total = held.sumOf { it.file.length() } - (if (target.isFile) target.length() else 0L)
        if (total + r.contentLength > maxTotalBytes) {
            return error(409, "io", "the API directory would hold more than ${maxTotalBytes shr 20} MB; DELETE some files first")
        }
        val parent = target.parentFile ?: dir
        if (!parent.isDirectory && !parent.mkdirs()) return error(409, "io", "cannot make the folder ${name.substringBefore('/')}")
        val tmp = File(parent, ".upload-${target.name}.tmp")
        var left = r.contentLength
        try {
            tmp.outputStream().use { out ->
                val buf = ByteArray(64 * 1024)
                while (left > 0) {
                    val n = r.body.read(buf, 0, minOf(buf.size.toLong(), left).toInt())
                    if (n < 0) throw IOException("the body ended ${left} bytes early")
                    out.write(buf, 0, n)
                    left -= n
                }
            }
            if (target.exists()) target.delete()
            if (!tmp.renameTo(target)) throw IOException("cannot move the upload into place")
        } finally {
            if (tmp.exists()) tmp.delete()
            // a folder made for a failed upload does not stay
            if (!target.exists() && parent != dir && parent.list()?.isEmpty() == true) parent.delete()
        }
        return json(200, "{\"data\":{\"file\":\"${escape(name)}\",\"bytes\":${target.length()},\"path\":\"${escape(target.absolutePath)}\"},\"ok\":true}")
    }

    /**
     * Called when the server starts. A loose file older than [maxAgeMs] is removed. A folder goes whole when the newest
     * file in it, however deep, is older than [folderAgeMs] (30 days): one new file keeps everything, so a folder that is
     * being worked on does not disappear. A folder with no file is a project that a program has only begun: its own age
     * counts. A folder that holds the person's own work ([ExchangeInbox.isOwnWork]) stays: nobody can publish that again.
     */
    fun sweep(maxAgeMs: Long = 24L * 3600 * 1000, folderAgeMs: Long = 30L * 24 * 3600 * 1000) {
        val now = System.currentTimeMillis()
        for (f in dir.listFiles() ?: emptyArray()) {
            if (f.isFile) {
                if (now - f.lastModified() > maxAgeMs) f.delete()
            } else if (f.isDirectory) {
                val (files, folders) = f.walkTopDown().partition { it.isFile }
                if (files.any { ExchangeInbox.isOwnWork(it.name) }) continue
                val newest = files.ifEmpty { folders }.maxOf { it.lastModified() }
                if (now - newest > folderAgeMs) f.deleteRecursively()
            }
        }
    }

    // ----------------------------------------------------------------- Intent

    /**
     * The Intent transport (`com.sikkatu.sikkatucad.action.CALL`): extras `op` (the JSON request), `token`,
     * `reply_path` (a file for the reply; a plain name means the API directory) and `reply_png` (a file for the
     * picture of `view` / `view_set`). The reply goes to the file and, when it is short enough, to the broadcast
     * result too. The Intent transport accepts an absolute `"path"` in the request (files the app can read).
     */
    fun handleIntent(enabled: Boolean, op: String?, givenToken: String?, replyPath: String?, replyPng: String?): IntentReply {
        fun fail(status: Int, code: String, msg: String) = IntentReply(status, errorJson(code, msg))
        if (!enabled) return fail(403, "disabled", "the Intent API is switched off: open the app, Settings, API for agents")
        val access = accessOf(givenToken)
        if (access == Access.NONE) {
            return fail(401, "unauthorized", "missing or wrong token extra")
        }
        val callJson = { req: String -> if (access == Access.READ) backend.callRead(req, true) else backend.call(req, true) }
        if (op.isNullOrBlank()) return fail(400, "bad_args", "extra op (the JSON request) is missing")
        val pngTarget = replyPng?.let { resolveOut(it) ?: return fail(400, "bad_args", "reply_png: bad file name, or a path in the app's own data") }
        val jsonTarget = replyPath?.let { resolveOut(it) ?: return fail(400, "bad_args", "reply_path: bad file name, or a path in the app's own data") }

        var status: Int
        var text: String
        if (pngTarget != null) {
            val bytes = backend.callBytes(op, true)
            if (bytes.isEmpty()) {
                val r = splitStatus(callJson(op))
                status = if (r.first == 200) 500 else r.first
                text = if (r.first == 200) errorJson("internal", "empty binary reply") else r.second
            } else {
                val parts = try {
                    ViewBundle.unpack(bytes)
                } catch (e: IllegalArgumentException) {
                    return fail(400, "bad_args", "reply_png needs view or view_set: ${e.message}")
                }
                val png = parts.firstOrNull { ViewBundle.isPng(it) }
                    ?: return fail(400, "bad_args", "the reply has no picture (ask with \"want\":[\"png\"])")
                try {
                    writeAtomic(pngTarget, png)
                } catch (e: IOException) {
                    return fail(500, "io", "cannot write reply_png: ${e.message}")
                }
                status = 200
                text = "{\"data\":" + String(parts[0], Charsets.UTF_8) + ",\"ok\":true}"
            }
        } else {
            val r = splitStatus(callJson(op))
            status = r.first
            text = r.second
        }
        if (jsonTarget != null) {
            try {
                writeAtomic(jsonTarget, text.toByteArray(Charsets.UTF_8))
            } catch (e: IOException) {
                return fail(500, "io", "cannot write reply_path: ${e.message}")
            }
        }
        if (text.length > INTENT_REPLY_LIMIT) {
            return if (jsonTarget != null) {
                IntentReply(status, "{\"data\":{\"reply_path\":\"${escape(jsonTarget.absolutePath)}\",\"bytes\":${text.length},\"in_file_only\":true},\"ok\":${status == 200}}")
            } else {
                fail(500, "io", "the reply is ${text.length} characters, too long for the broadcast result: pass reply_path")
            }
        }
        return IntentReply(status, text)
    }

    /** A relative name is a file of the API directory, an absolute path is taken as it is. */
    private fun resolveOut(p: String): File? = when {
        p.startsWith("/") -> File(p).takeIf { outsidePrivate(it) }
        isSafeName(p) -> File(dir, p)
        else -> null
    }

    /** Whether the app may write a reply there for a caller: not into its own data, but into the API directory. */
    private fun outsidePrivate(f: File): Boolean {
        val target = runCatching { f.canonicalFile }.getOrNull() ?: return false
        fun under(root: File): Boolean {
            val r = runCatching { root.canonicalFile }.getOrNull() ?: return false
            return target.path == r.path || target.path.startsWith(r.path + File.separator)
        }
        if (under(dir) || openRoots.any { under(it) }) return true
        return privateRoots.none { under(it) }
    }

    private fun writeAtomic(target: File, bytes: ByteArray) {
        target.absoluteFile.parentFile?.mkdirs()
        val tmp = File(target.absolutePath + ".tmp")
        tmp.writeBytes(bytes)
        if (target.exists()) target.delete()
        if (!tmp.renameTo(target)) throw IOException("cannot rename ${tmp.name}")
    }
}
