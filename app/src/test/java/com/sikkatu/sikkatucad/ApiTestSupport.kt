// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.ByteArrayInputStream
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** A backend with canned answers that remembers what it was asked. */
class FakeBackend : ApiBackend {
    val calls = ArrayList<Pair<String, Boolean>>()
    val byteCalls = ArrayList<Pair<String, Boolean>>()
    var reply = "200 {\"data\":{\"hello\":1},\"ok\":true}"
    var bytes = ByteArray(0)

    override fun call(request: String, allowPath: Boolean): String {
        calls += request to allowPath
        return reply
    }

    override fun callBytes(request: String, allowPath: Boolean): ByteArray {
        byteCalls += request to allowPath
        return bytes
    }

    val readCalls = ArrayList<Pair<String, Boolean>>()

    override fun callRead(request: String, allowPath: Boolean): String {
        readCalls += request to allowPath
        return reply
    }
}

class MapStore : ApiStore {
    val m = HashMap<String, Any>()
    override fun getString(key: String) = m[key] as String?
    override fun getBoolean(key: String, default: Boolean) = m[key] as Boolean? ?: default
    override fun getInt(key: String, default: Int) = m[key] as Int? ?: default
    override fun put(key: String, value: Any) {
        m[key] = value
    }
}

object ApiTestSupport {
    const val TOKEN = "t0k3n-for-tests-0123456789abcdef0123456789abcdef"
    val PNG = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4)

    fun tempDir(): File = java.nio.file.Files.createTempDirectory("sikkatu-api-kt").toFile()

    fun bundle(vararg parts: ByteArray): ByteArray {
        val out = java.io.ByteArrayOutputStream()
        for (p in parts) {
            out.write(ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(p.size).array())
            out.write(p)
        }
        return out.toByteArray()
    }

    fun request(
        method: String,
        path: String,
        body: ByteArray = ByteArray(0),
        token: String? = TOKEN,
        host: String? = "127.0.0.1:8765",
        query: Map<String, String> = emptyMap(),
        contentLength: Long = body.size.toLong(),
    ): HttpRequest {
        val h = HashMap<String, String>()
        if (token != null) h["authorization"] = "Bearer $token"
        if (host != null) h["host"] = host
        return HttpRequest(method, path, query, h, contentLength, ByteArrayInputStream(body))
    }

    fun text(r: HttpReply): String = String(r.body ?: ByteArray(0), Charsets.UTF_8)
}
