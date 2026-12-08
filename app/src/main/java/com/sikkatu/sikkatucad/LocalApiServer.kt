// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.BufferedInputStream
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.net.URLDecoder
import java.util.concurrent.ExecutorService
import java.util.concurrent.SynchronousQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/**
 * The HTTP transport of the local API: a small HTTP/1.1 server on 127.0.0.1 (never on another interface) that
 * hands every request to [ApiRouter]. One request per connection (`Connection: close`), at most [MAX_CLIENTS]
 * handled at once, the rest is refused with 503. Pure JVM (no Android classes).
 */
class LocalApiServer(private val router: ApiRouter, val port: Int) {
    companion object {
        const val MAX_CLIENTS = 4
        const val MAX_HEAD_BYTES = 16 * 1024
        const val READ_TIMEOUT_MS = 30_000
        private const val STOP_WAIT_MS = 2_000L
        private val LOOPBACK: InetAddress = InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))
        private val REASONS = mapOf(
            200 to "OK", 400 to "Bad Request", 401 to "Unauthorized", 403 to "Forbidden", 404 to "Not Found",
            405 to "Method Not Allowed", 409 to "Conflict", 411 to "Length Required", 413 to "Payload Too Large",
            422 to "Unprocessable Entity", 500 to "Internal Server Error", 503 to "Service Unavailable",
        )
    }

    private var server: ServerSocket? = null
    private var pool: ExecutorService? = null
    private var acceptor: Thread? = null
    @Volatile private var running = false
    @Volatile var requests = 0L
        private set

    /** The port actually bound (differs from [port] when 0 was asked for). */
    val boundPort: Int get() = server?.localPort ?: -1

    @Synchronized
    @Throws(IOException::class)
    fun start() {
        if (running) return
        val s = ServerSocket(port, 16, LOOPBACK)
        server = s
        pool = ThreadPoolExecutor(0, MAX_CLIENTS, 30, TimeUnit.SECONDS, SynchronousQueue()) { r ->
            Thread(r, "sikkatu-api-client").apply { isDaemon = true }
        }
        running = true
        acceptor = Thread({
            while (running) {
                val c = try {
                    s.accept()
                } catch (e: IOException) {
                    break
                }
                try {
                    pool?.execute { handle(c) }
                } catch (e: java.util.concurrent.RejectedExecutionException) {
                    refuse(c)
                }
            }
        }, "sikkatu-api-accept").apply { isDaemon = true; start() }
    }

    @Synchronized
    fun stop() {
        running = false
        try {
            server?.close()
        } catch (_: IOException) {
        }
        server = null
        // A thread blocked in accept() keeps the listening socket alive in the kernel until it wakes up, so a
        // connection made right after close() can still be queued; wait for the thread, then the port is shut.
        try {
            acceptor?.join(STOP_WAIT_MS)
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
        }
        acceptor = null
        pool?.shutdownNow()
        pool = null
    }

    val isRunning: Boolean get() = running

    private fun refuse(c: Socket) {
        try {
            c.use { writeReply(it.getOutputStream(), HttpReply(503, "application/json; charset=utf-8",
                ApiRouter.errorJson("internal", "busy: $MAX_CLIENTS requests are being handled").toByteArray(), null,
                listOf("Retry-After" to "1"))) }
        } catch (_: IOException) {
        }
    }

    private fun handle(c: Socket) {
        c.use { sock ->
            try {
                sock.soTimeout = READ_TIMEOUT_MS
                val input = BufferedInputStream(sock.getInputStream(), 8192)
                val out = sock.getOutputStream()
                val req = try {
                    readRequest(input, out)
                } catch (e: BadRequest) {
                    writeReply(out, HttpReply(e.status, "application/json; charset=utf-8",
                        ApiRouter.errorJson("bad_args", e.message ?: "bad request").toByteArray()))
                    return
                }
                requests++
                val reply = router.handle(req)
                writeReply(out, reply)
                drain(req.body, sock)
            } catch (_: SocketTimeoutException) {
            } catch (_: IOException) {
            } catch (e: RuntimeException) {
                try {
                    writeReply(sock.getOutputStream(), HttpReply(500, "application/json; charset=utf-8",
                        ApiRouter.errorJson("internal", e.message ?: e.javaClass.simpleName).toByteArray()))
                } catch (_: IOException) {
                }
            }
        }
    }

    /** Read what the client still sends (a refused upload), so that closing does not reset the connection. */
    private fun drain(body: InputStream, sock: Socket) {
        try {
            sock.soTimeout = 500
            var left = 4L shl 20
            val buf = ByteArray(8192)
            while (left > 0) {
                val n = body.read(buf, 0, buf.size)
                if (n < 0) break
                left -= n
            }
        } catch (_: IOException) {
        }
    }

    private class BadRequest(val status: Int, msg: String) : Exception(msg)

    private fun readLine(input: InputStream, limit: Int, used: IntArray): String? {
        val buf = ByteArrayOutputStream(128)
        while (true) {
            val b = input.read()
            if (b < 0) return if (buf.size() == 0) null else buf.toString("ISO-8859-1")
            used[0]++
            if (used[0] > limit) throw BadRequest(400, "request head is larger than $limit bytes")
            if (b == '\n'.code) {
                val s = buf.toString("ISO-8859-1")
                return if (s.endsWith("\r")) s.dropLast(1) else s
            }
            buf.write(b)
        }
    }

    private fun readRequest(input: InputStream, out: OutputStream): HttpRequest {
        val used = intArrayOf(0)
        val first = readLine(input, MAX_HEAD_BYTES, used) ?: throw BadRequest(400, "empty request")
        val sp = first.split(' ')
        if (sp.size != 3 || !sp[2].startsWith("HTTP/1.")) throw BadRequest(400, "bad request line")
        val headers = HashMap<String, String>()
        while (true) {
            val line = readLine(input, MAX_HEAD_BYTES, used) ?: throw BadRequest(400, "headers end too early")
            if (line.isEmpty()) break
            val colon = line.indexOf(':')
            if (colon <= 0) throw BadRequest(400, "bad header line")
            headers[line.substring(0, colon).trim().lowercase()] = line.substring(colon + 1).trim()
            if (headers.size > 64) throw BadRequest(400, "too many headers")
        }
        if (headers["transfer-encoding"]?.contains("chunked", ignoreCase = true) == true) {
            throw BadRequest(411, "chunked bodies are not supported: send Content-Length")
        }
        val length = headers["content-length"]?.let { it.toLongOrNull() ?: throw BadRequest(400, "bad Content-Length") } ?: 0L
        if (length < 0) throw BadRequest(400, "bad Content-Length")
        if (headers["expect"]?.equals("100-continue", ignoreCase = true) == true) {
            out.write("HTTP/1.1 100 Continue\r\n\r\n".toByteArray())
            out.flush()
        }
        val target = sp[1]
        val q = target.indexOf('?')
        val path = if (q < 0) target else target.substring(0, q)
        val query = HashMap<String, String>()
        if (q >= 0) {
            for (pair in target.substring(q + 1).split('&')) {
                if (pair.isEmpty()) continue
                val eq = pair.indexOf('=')
                val k = URLDecoder.decode(if (eq < 0) pair else pair.substring(0, eq), "UTF-8")
                query[k] = if (eq < 0) "" else URLDecoder.decode(pair.substring(eq + 1), "UTF-8")
            }
        }
        val body = BoundedStream(input, length)
        return HttpRequest(sp[0].uppercase(), path, query, headers, length, body)
    }

    /** At most [limit] bytes of the underlying stream (the body); the rest of the connection is not read. */
    private class BoundedStream(private val src: InputStream, private var left: Long) : InputStream() {
        override fun read(): Int {
            if (left <= 0) return -1
            val b = src.read()
            if (b >= 0) left--
            return b
        }

        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (left <= 0) return -1
            val n = src.read(b, off, minOf(len.toLong(), left).toInt())
            if (n > 0) left -= n
            return n
        }
    }

    private fun writeReply(out: OutputStream, r: HttpReply) {
        val length = r.file?.length() ?: r.body?.size?.toLong() ?: 0L
        val head = StringBuilder()
        head.append("HTTP/1.1 ").append(r.status).append(' ').append(REASONS[r.status] ?: "Status").append("\r\n")
        head.append("Content-Type: ").append(r.contentType).append("\r\n")
        head.append("Content-Length: ").append(length).append("\r\n")
        head.append("Cache-Control: no-store\r\n")
        head.append("X-Content-Type-Options: nosniff\r\n")
        head.append("Connection: close\r\n")
        for ((k, v) in r.headers) head.append(k).append(": ").append(v.replace("\r", " ").replace("\n", " ")).append("\r\n")
        head.append("\r\n")
        out.write(head.toString().toByteArray(Charsets.ISO_8859_1))
        r.body?.let { out.write(it) }
        r.file?.inputStream()?.use { it.copyTo(out, 64 * 1024) }
        out.flush()
    }
}
