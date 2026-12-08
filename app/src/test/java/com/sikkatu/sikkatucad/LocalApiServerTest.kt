// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.ApiTestSupport.TOKEN
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.NetworkInterface
import java.net.Socket
import java.net.URL

class LocalApiServerTest {
    private lateinit var dir: File
    private lateinit var backend: FakeBackend
    private lateinit var server: LocalApiServer

    @Before
    fun setUp() {
        dir = ApiTestSupport.tempDir()
        backend = FakeBackend()
        server = LocalApiServer(ApiRouter(backend, dir, "1.2.3") { TOKEN }, 0)
        server.start()
    }

    @After
    fun tearDown() {
        server.stop()
    }

    private fun url(path: String) = URL("http://127.0.0.1:${server.boundPort}$path")

    private class Resp(val status: Int, val body: ByteArray) {
        val text: String get() = String(body, Charsets.UTF_8)
    }

    private fun http(method: String, path: String, body: ByteArray? = null, token: String? = TOKEN): Resp {
        val c = url(path).openConnection() as HttpURLConnection
        c.requestMethod = method
        if (token != null) c.setRequestProperty("Authorization", "Bearer $token")
        if (body != null) {
            c.doOutput = true
            c.setFixedLengthStreamingMode(body.size.toLong())
            c.outputStream.use { it.write(body) }
        }
        val status = c.responseCode
        val stream = if (status < 400) c.inputStream else c.errorStream
        return Resp(status, stream?.readBytes() ?: ByteArray(0))
    }

    /** Raw bytes in, everything out until the server closes the connection. */
    private fun raw(request: String, extra: ByteArray = ByteArray(0)): String {
        Socket("127.0.0.1", server.boundPort).use { s ->
            s.soTimeout = 5000
            s.getOutputStream().write(request.toByteArray(Charsets.ISO_8859_1))
            if (extra.isNotEmpty()) s.getOutputStream().write(extra)
            s.getOutputStream().flush()
            val out = ByteArrayOutputStream()
            val buf = ByteArray(4096)
            while (true) {
                val n = try { s.getInputStream().read(buf) } catch (e: java.net.SocketException) { -1 }
                if (n < 0) break
                out.write(buf, 0, n)
            }
            return out.toString("ISO-8859-1")
        }
    }

    @Test
    fun healthAndTheTokenOverRealHttp() {
        val h = http("GET", "/health", token = null)
        assertEquals(200, h.status)
        assertTrue(h.text.contains("\"api\":1"))
        assertEquals(401, http("POST", "/call", "{}".toByteArray(), token = null).status)
        assertEquals(401, http("POST", "/call", "{}".toByteArray(), token = "wrong").status)
        val ok = http("POST", "/call", "{\"op\":\"health\"}".toByteArray())
        assertEquals(200, ok.status)
        assertEquals("{\"data\":{\"hello\":1},\"ok\":true}", ok.text)
    }

    @Test
    fun theSocketIsOnTheLoopbackOnly() {
        val foreign = NetworkInterface.getNetworkInterfaces().toList()
            .flatMap { it.inetAddresses.toList() }
            .filter { !it.isLoopbackAddress && it is java.net.Inet4Address }
        for (a in foreign) {
            try {
                Socket().use { it.connect(java.net.InetSocketAddress(a, server.boundPort), 1000) }
                throw AssertionError("the server answered on ${a.hostAddress}")
            } catch (_: java.net.ConnectException) {
            } catch (_: java.net.SocketTimeoutException) {
            }
        }
        println("checked against ${foreign.size} non-loopback address(es)")
        assertEquals(InetAddress.getByName("127.0.0.1"), InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1)))
    }

    @Test
    fun aBigUploadAndDownload() {
        val body = ByteArray(6_000_000) { (it * 7 % 253).toByte() }
        val put = http("PUT", "/files/big.ifc", body)
        assertEquals(put.text, 200, put.status)
        assertArrayEquals(body, File(dir, "big.ifc").readBytes())
        val get = http("GET", "/files/big.ifc")
        assertEquals(200, get.status)
        assertArrayEquals(body, get.body)
        assertEquals(200, http("DELETE", "/files/big.ifc").status)
    }

    @Test
    fun aRefusedUploadIsAnsweredNotReset() {
        val r = http("PUT", "/files/x.ifc", ByteArray(2_000_000), token = "wrong")
        assertEquals(401, r.status)
        assertFalse(File(dir, "x.ifc").exists())
    }

    @Test
    fun expectContinueIsAnswered() {
        val body = "{\"op\":\"health\"}"
        val head = "POST /call HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer $TOKEN\r\nExpect: 100-continue\r\n" +
            "Content-Length: ${body.length}\r\n\r\n"
        val out = raw(head, body.toByteArray())
        assertTrue(out, out.startsWith("HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK"))
        assertTrue(out.endsWith(backend.reply.substringAfter(' ')))
    }

    @Test
    fun aForeignHostHeaderIsRefusedOverTheWire() {
        val out = raw("GET /call HTTP/1.1\r\nHost: evil.example.com\r\nAuthorization: Bearer $TOKEN\r\n\r\n")
        assertTrue(out, out.startsWith("HTTP/1.1 403"))
    }

    @Test
    fun brokenRequestsGetAnErrorAndNoCrash() {
        assertTrue(raw("nonsense\r\n\r\n").startsWith("HTTP/1.1 400"))
        assertTrue(raw("GET / HTTP/2.0\r\n\r\n").startsWith("HTTP/1.1 400"))
        assertTrue(raw("GET /health HTTP/1.1\r\nHost 127.0.0.1\r\n\r\n").startsWith("HTTP/1.1 400"))
        assertTrue(raw("POST /call HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: abc\r\n\r\n").startsWith("HTTP/1.1 400"))
        assertTrue(raw("POST /call HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\n\r\n").startsWith("HTTP/1.1 411"))
        val huge = "GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Pad: " + "a".repeat(20_000) + "\r\n\r\n"
        assertTrue(raw(huge).startsWith("HTTP/1.1 400"))
        val many = StringBuilder("GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\n")
        for (i in 0 until 100) many.append("X-$i: v\r\n")
        assertTrue(raw(many.append("\r\n").toString()).startsWith("HTTP/1.1 400"))
        // the server still works
        assertEquals(200, http("GET", "/health", token = null).status)
    }

    @Test
    fun aSilentClientIsLetGoAndOthersAreServed() {
        Socket("127.0.0.1", server.boundPort).use { silent ->
            silent.getOutputStream().write("GET /hea".toByteArray())
            assertEquals(200, http("GET", "/health", token = null).status)
        }
    }

    @Test
    fun parallelCalls() {
        val errors = java.util.concurrent.ConcurrentLinkedQueue<String>()
        val threads = (0 until 12).map { i ->
            Thread {
                repeat(10) {
                    val r = http("POST", "/call", "{\"op\":\"x$i\"}".toByteArray())
                    if (r.status != 200 && r.status != 503) errors += "thread $i: ${r.status} ${r.text}"
                }
            }.also { it.start() }
        }
        threads.forEach { it.join() }
        assertTrue(errors.joinToString("\n"), errors.isEmpty())
    }

    @Test
    fun stopClosesThePort() {
        val port = server.boundPort
        assertTrue(server.isRunning)
        server.stop()
        assertFalse(server.isRunning)
        try {
            Socket("127.0.0.1", port).close()
            throw AssertionError("the port is still open")
        } catch (_: java.net.ConnectException) {
        }
    }

    /** `stop` must not return while the port still takes connections (a thread blocked in accept held it open). */
    @Test
    fun stopClosesThePortEveryTime() {
        repeat(300) { n ->
            val s = LocalApiServer(ApiRouter(backend, dir, "1.2.3") { TOKEN }, 0)
            s.start()
            val port = s.boundPort
            s.stop()
            try {
                Socket("127.0.0.1", port).use { c ->
                    // A connect to a free port of the ephemeral range may meet itself (same source and target port).
                    if (c.localPort != port) throw AssertionError("the port is still open after stop, round $n")
                }
            } catch (_: java.net.ConnectException) {
            }
        }
    }

    @Test
    fun aBusyPortIsAnErrorNotACrash() {
        val second = LocalApiServer(ApiRouter(backend, dir, "1", { TOKEN }), server.boundPort)
        try {
            second.start()
            throw AssertionError("two servers on one port")
        } catch (_: java.io.IOException) {
        }
    }
}
