// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.security.SecureRandom

/** Where [ApiSettings] keeps its values (SharedPreferences in the app, a map in the tests). */
interface ApiStore {
    fun getString(key: String): String?
    fun getBoolean(key: String, default: Boolean): Boolean
    fun getInt(key: String, default: Int): Int
    fun put(key: String, value: Any)
}

/**
 * Settings of the local API for agents (spec phase 5): both transports are OFF by default; the token is made on
 * first use and can be replaced. The HTTP server listens on 127.0.0.1 only.
 */
class ApiSettings(private val store: ApiStore, private val random: SecureRandom = SecureRandom()) {
    companion object {
        const val DEFAULT_PORT = 8765
        const val MIN_PORT = 1024
        const val MAX_PORT = 65535
        private const val K_HTTP = "http_enabled"
        private const val K_INTENT = "intent_enabled"
        private const val K_PORT = "port"
        private const val K_TOKEN = "token"
        private const val K_READ_TOKEN = "read_token"

        fun isValidPort(p: Int) = p in MIN_PORT..MAX_PORT
    }

    var httpEnabled: Boolean
        get() = store.getBoolean(K_HTTP, false)
        set(v) = store.put(K_HTTP, v)

    var intentEnabled: Boolean
        get() = store.getBoolean(K_INTENT, false)
        set(v) = store.put(K_INTENT, v)

    var port: Int
        get() = store.getInt(K_PORT, DEFAULT_PORT).let { if (isValidPort(it)) it else DEFAULT_PORT }
        set(v) {
            require(isValidPort(v)) { "port must be $MIN_PORT..$MAX_PORT" }
            store.put(K_PORT, v)
        }

    /** 256 random bits as 64 hex characters; made on first read and kept. */
    val token: String
        get() = store.getString(K_TOKEN)?.takeIf { it.length >= 32 } ?: regenerateToken()

    /**
     * C18.7: the second token, which only reads (find, get, scene, view, checks; an edit only with `dry_run`). Null
     * until the person makes one; [revokeReadToken] takes it away.
     */
    val readToken: String?
        get() = store.getString(K_READ_TOKEN)?.takeIf { it.length >= 32 }

    fun makeReadToken(): String {
        val raw = ByteArray(32)
        random.nextBytes(raw)
        val t = raw.joinToString("") { String.format("%02x", it.toInt() and 0xFF) }
        store.put(K_READ_TOKEN, t)
        return t
    }

    fun revokeReadToken() = store.put(K_READ_TOKEN, "")

    fun regenerateToken(): String {
        val raw = ByteArray(32)
        random.nextBytes(raw)
        val t = raw.joinToString("") { String.format("%02x", it.toInt() and 0xFF) }
        store.put(K_TOKEN, t)
        return t
    }
}
