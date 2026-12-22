// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.ApiTestSupport.TOKEN
import com.sikkatu.sikkatucad.ApiTestSupport.request
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** C18.7: the second token only reads: its calls go to the read-only entry of the core, files can only be fetched. */
class ApiReadTokenTest {
    private val readToken = "r34d-only-token-0123456789abcdef0123456789abcd"

    private fun router(backend: FakeBackend, read: String? = readToken) =
        ApiRouter(backend, ApiTestSupport.tempDir(), "9.9.9", readToken = { read }) { TOKEN }

    @Test
    fun callsOfTheReadTokenGoToTheReadOnlyEntry() {
        val b = FakeBackend()
        val r = router(b)
        val body = "{\"op\":\"find\"}".toByteArray()
        assertEquals(200, r.handle(request("POST", "/call", body, token = readToken)).status)
        assertEquals(1, b.readCalls.size)
        assertEquals(0, b.calls.size)
        assertEquals(200, r.handle(request("POST", "/call", body)).status)
        assertEquals(1, b.calls.size)
    }

    @Test
    fun theBinaryEntryNeverEdits() {
        val edit = "{\"op\":\"edit\"}".toByteArray()
        val refused = "403 {\"ok\":false,\"error\":{\"code\":\"forbidden\",\"msg\":\"\",\"why\":\"read_only_token\"}}"
        for ((token, status, code) in listOf(Triple(readToken, 403, "forbidden"), Triple(TOKEN, 400, "bad_args"))) {
            // an edit has no binary reply; the reason is asked, and asking must not carry it out
            val b = FakeBackend().apply { reply = refused }
            val r = router(b).handle(request("POST", "/call-bin", edit, token = token))
            assertEquals(status, r.status)
            assertTrue(String(r.body!!).contains("\"$code\""))
            assertEquals("nothing reached the entry that edits", 0, b.calls.size)
            assertEquals(1, b.readCalls.size)
        }
    }

    @Test
    fun theReadTokenFetchesFilesButNeitherUploadsNorDeletes() {
        val r = router(FakeBackend())
        assertEquals(200, r.handle(request("GET", "/files", token = readToken)).status)
        assertEquals(403, r.handle(request("PUT", "/files/a.ifc", "x".toByteArray(), token = readToken)).status)
        assertEquals(403, r.handle(request("DELETE", "/files/a.ifc", token = readToken)).status)
        assertEquals(200, r.handle(request("PUT", "/files/a.ifc", "x".toByteArray())).status)
    }

    @Test
    fun noReadTokenMeansOnlyTheFullOne() {
        val r = router(FakeBackend(), read = null)
        assertEquals(401, r.handle(request("POST", "/call", "{}".toByteArray(), token = readToken)).status)
        val e = router(FakeBackend(), read = "")
        assertEquals(401, e.handle(request("POST", "/call", "{}".toByteArray(), token = "")).status)
    }

    @Test
    fun theIntentTransportKnowsTheReadTokenToo() {
        val b = FakeBackend()
        val r = router(b)
        val reply = r.handleIntent(true, "{\"op\":\"health\"}", readToken, null, null)
        assertTrue(reply.ok)
        assertEquals(1, b.readCalls.size)
        assertEquals(401, r.handleIntent(true, "{}", "wrong", null, null).status)
    }

    @Test
    fun theSettingsMakeAndRevokeIt() {
        val s = ApiSettings(MapStore())
        assertNull(s.readToken)
        val t = s.makeReadToken()
        assertEquals(64, t.length)
        assertEquals(t, s.readToken)
        assertTrue(t != s.token)
        s.revokeReadToken()
        assertNull(s.readToken)
    }
}
