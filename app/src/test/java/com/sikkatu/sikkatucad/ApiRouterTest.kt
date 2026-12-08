// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.ApiTestSupport.PNG
import com.sikkatu.sikkatucad.ApiTestSupport.TOKEN
import com.sikkatu.sikkatucad.ApiTestSupport.bundle
import com.sikkatu.sikkatucad.ApiTestSupport.request
import com.sikkatu.sikkatucad.ApiTestSupport.text
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File

class ApiRouterTest {
    private lateinit var dir: File
    private lateinit var backend: FakeBackend
    private lateinit var router: ApiRouter

    @Before
    fun setUp() {
        dir = ApiTestSupport.tempDir()
        backend = FakeBackend()
        router = ApiRouter(backend, dir, "9.9.9") { TOKEN }
    }

    private fun json(r: HttpReply) = text(r)

    @Test
    fun healthNeedsNoToken() {
        val r = router.handle(request("GET", "/health", token = null))
        assertEquals(200, r.status)
        assertTrue(json(r).contains("\"api\":1") && json(r).contains("\"version\":\"9.9.9\""))
        assertEquals(405, router.handle(request("POST", "/health", token = null)).status)
    }

    @Test
    fun everythingElseNeedsTheToken() {
        for (path in listOf("/call", "/call-bin", "/files", "/files/a.ifc", "/nothing")) {
            for (token in listOf(null, "", "wrong", TOKEN + "x", TOKEN.dropLast(1))) {
                val r = router.handle(request("POST", path, "{}".toByteArray(), token = token))
                assertEquals("$path with token $token", 401, r.status)
                assertTrue(r.headers.any { it.first == "WWW-Authenticate" })
                assertTrue(json(r).contains("\"unauthorized\""))
            }
        }
        assertTrue("the core was never reached", backend.calls.isEmpty())
        val bad = HttpRequest("POST", "/call", emptyMap(), mapOf("host" to "127.0.0.1", "authorization" to "Basic abc"), 2, "{}".byteInputStream())
        assertEquals(401, router.handle(bad).status)
    }

    @Test
    fun aForeignHostNameIsRefused() {
        for (host in listOf("evil.example.com", "evil.example.com:8765", "127.0.0.1.evil.com", "192.168.1.5:8765", null)) {
            val r = router.handle(request("POST", "/call", "{}".toByteArray(), host = host))
            assertEquals("host $host", 403, r.status)
        }
        for (host in listOf("127.0.0.1", "127.0.0.1:1234", "localhost:8765", "LOCALHOST", "[::1]:8765")) {
            assertEquals("host $host", 200, router.handle(request("POST", "/call", "{}".toByteArray(), host = host)).status)
        }
    }

    @Test
    fun callPassesTheStatusAndBodyOfTheCore() {
        backend.reply = "404 {\"error\":{\"code\":\"no_session\",\"msg\":\"x\"},\"ok\":false}"
        val r = router.handle(request("POST", "/call", "{\"op\":\"info\"}".toByteArray()))
        assertEquals(404, r.status)
        assertEquals("{\"error\":{\"code\":\"no_session\",\"msg\":\"x\"},\"ok\":false}", json(r))
        assertEquals("{\"op\":\"info\"}" to false, backend.calls.single()) // HTTP never allows an absolute path
        assertEquals("application/json; charset=utf-8", r.contentType)
    }

    @Test
    fun aBadReplyOfTheCoreIsAnInternalError() {
        backend.reply = "garbage"
        val r = router.handle(request("POST", "/call", "{}".toByteArray()))
        assertEquals(500, r.status)
        assertTrue(json(r).contains("\"internal\""))
    }

    @Test
    fun theBodyIsChecked() {
        assertEquals(400, router.handle(request("POST", "/call", ByteArray(0))).status)
        assertEquals(400, router.handle(request("POST", "/call", ByteArray(0), contentLength = ApiRouter.MAX_JSON_BYTES + 1)).status)
        assertEquals(400, router.handle(request("POST", "/call", "{}".toByteArray(), contentLength = 50)).status) // body ends early
        assertEquals(405, router.handle(request("GET", "/call")).status)
        assertEquals(404, router.handle(request("GET", "/nothing")).status)
    }

    @Test
    fun binaryCallsAndTheirParts() {
        val ids = byteArrayOf(9, 9, 9, 9)
        backend.bytes = bundle("{\"parts\":[\"png\",\"ids\"]}".toByteArray(), PNG, ids)
        val whole = router.handle(request("POST", "/call-bin", "{\"op\":\"view\"}".toByteArray()))
        assertEquals(200, whole.status)
        assertEquals("application/octet-stream", whole.contentType)
        assertArrayEquals(backend.bytes, whole.body)
        val png = router.handle(request("POST", "/call-bin", "{\"op\":\"view\"}".toByteArray(), query = mapOf("part" to "png")))
        assertEquals("image/png", png.contentType)
        assertArrayEquals(PNG, png.body)
        val j = router.handle(request("POST", "/call-bin", "{\"op\":\"view\"}".toByteArray(), query = mapOf("part" to "json")))
        assertEquals("application/json; charset=utf-8", j.contentType)
        assertTrue(text(j).contains("\"parts\""))
        val i = router.handle(request("POST", "/call-bin", "{\"op\":\"view\"}".toByteArray(), query = mapOf("part" to "ids")))
        assertArrayEquals(ids, i.body)
        assertEquals(400, router.handle(request("POST", "/call-bin", "{}".toByteArray(), query = mapOf("part" to "x"))).status)
    }

    @Test
    fun aBinaryCallThatFailsAnswersWithTheReasonOfTheJsonEntry() {
        backend.bytes = ByteArray(0)
        backend.reply = "404 {\"error\":{\"code\":\"not_found\",\"msg\":\"no such file: a.ifc\"},\"ok\":false}"
        val r = router.handle(request("POST", "/call-bin", "{\"op\":\"view\",\"file\":\"a.ifc\"}".toByteArray()))
        assertEquals(404, r.status)
        assertTrue(json(r).contains("not_found"))
        backend.reply = "200 {\"data\":{},\"ok\":true}"
        assertEquals(500, router.handle(request("POST", "/call-bin", "{}".toByteArray())).status)
    }

    @Test
    fun aPictureIsNotInAGlb() {
        backend.bytes = "glTF....".toByteArray()
        val r = router.handle(request("POST", "/call-bin", "{\"op\":\"glb\"}".toByteArray(), query = mapOf("part" to "png")))
        assertEquals(400, r.status)
    }

    @Test
    fun uploadDownloadListDelete() {
        val body = ByteArray(300_000) { (it % 251).toByte() }
        val put = router.handle(request("PUT", "/files/model.ifc", body))
        assertEquals(text(put), 200, put.status)
        assertTrue(json(put).contains("\"bytes\":300000"))
        assertArrayEquals(body, File(dir, "model.ifc").readBytes())
        val get = router.handle(request("GET", "/files/model.ifc"))
        assertEquals(200, get.status)
        assertNotNull(get.file)
        assertArrayEquals(body, get.file!!.readBytes())
        val list = router.handle(request("GET", "/files"))
        assertTrue(json(list).contains("\"name\":\"model.ifc\"") && json(list).contains("\"bytes\":300000"))
        // overwrite
        assertEquals(200, router.handle(request("PUT", "/files/model.ifc", "short".toByteArray())).status)
        assertEquals("short", File(dir, "model.ifc").readText())
        assertEquals(200, router.handle(request("DELETE", "/files/model.ifc")).status)
        assertEquals(404, router.handle(request("GET", "/files/model.ifc")).status)
        assertEquals(404, router.handle(request("DELETE", "/files/model.ifc")).status)
        assertEquals(405, router.handle(request("POST", "/files/model.ifc")).status)
    }

    @Test
    fun fileNamesAreChecked() {
        for (bad in listOf("..", ".hidden", "a b.ifc", "a%2Fb", "x".repeat(101), "-x", "\u00e4.ifc")) {
            assertEquals("name $bad", 400, router.handle(request("PUT", "/files/$bad", "x".toByteArray())).status)
        }
        // a path that climbs out or holds a slash never becomes a file name
        assertEquals(400, router.handle(request("PUT", "/files/a/b.ifc", "x".toByteArray())).status)
        assertEquals(400, router.handle(request("PUT", "/files/../x.ifc", "x".toByteArray())).status)
        assertEquals(0, dir.listFiles()!!.size)
        assertEquals(200, router.handle(request("PUT", "/files/ok_1.2-3.ifc", "x".toByteArray())).status)
        assertEquals(200, router.handle(request("PUT", "/files/${"y".repeat(100)}", "x".toByteArray())).status)
    }

    @Test
    fun uploadLimitsAndAFailedUploadLeavesNothing() {
        val big = router.handle(request("PUT", "/files/a.ifc", ByteArray(0), contentLength = ApiRouter.MAX_UPLOAD_BYTES + 1))
        assertEquals(413, big.status)
        // the body ends before Content-Length says
        val cut = router.handle(request("PUT", "/files/a.ifc", ByteArray(10), contentLength = 1000))
        assertEquals(500, cut.status)
        assertFalse(File(dir, "a.ifc").exists())
        assertEquals("no .tmp left", 0, dir.listFiles()!!.size)
        // an old good file survives a failed overwrite
        router.handle(request("PUT", "/files/a.ifc", "good".toByteArray()))
        router.handle(request("PUT", "/files/a.ifc", ByteArray(3), contentLength = 100))
        assertEquals("good", File(dir, "a.ifc").readText())
        val noLength = HttpRequest("PUT", "/files/b.ifc", emptyMap(), mapOf("host" to "127.0.0.1", "authorization" to "Bearer $TOKEN"), -1, ByteArray(0).inputStream())
        assertEquals(411, router.handle(noLength).status)
    }

    @Test
    fun theDirectoryHoldsAtMostSixtyFourFiles() {
        for (i in 0 until ApiRouter.MAX_FILES) assertEquals(200, router.handle(request("PUT", "/files/f$i.bin", "x".toByteArray())).status)
        assertEquals(409, router.handle(request("PUT", "/files/one-more.bin", "x".toByteArray())).status)
        assertEquals("an existing name may be overwritten", 200, router.handle(request("PUT", "/files/f0.bin", "yy".toByteArray())).status)
        router.handle(request("DELETE", "/files/f1.bin"))
        assertEquals(200, router.handle(request("PUT", "/files/one-more.bin", "x".toByteArray())).status)
    }

    @Test
    fun sweepRemovesOldFilesOnly() {
        File(dir, "old.bin").writeText("x")
        File(dir, "new.bin").writeText("x")
        File(dir, "old.bin").setLastModified(System.currentTimeMillis() - 3 * 24 * 3600 * 1000L)
        router.sweep()
        assertFalse(File(dir, "old.bin").exists())
        assertTrue(File(dir, "new.bin").exists())
    }

    // ------------------------------------------------------------------ Intent

    @Test
    fun intentIsOffUnlessSwitchedOn() {
        val r = router.handleIntent(false, "{\"op\":\"health\"}", TOKEN, null, null)
        assertEquals(403, r.status)
        assertTrue(r.text.contains("\"disabled\""))
        assertTrue(backend.calls.isEmpty())
    }

    @Test
    fun intentChecksTheToken() {
        for (t in listOf(null, "", "nope")) {
            assertEquals(401, router.handleIntent(true, "{\"op\":\"health\"}", t, null, null).status)
        }
        assertEquals(400, router.handleIntent(true, null, TOKEN, null, null).status)
        assertEquals(400, router.handleIntent(true, "  ", TOKEN, null, null).status)
        assertTrue(backend.calls.isEmpty())
    }

    @Test
    fun intentAnswersAndWritesTheReplyFile() {
        val r = router.handleIntent(true, "{\"op\":\"health\"}", TOKEN, "reply.json", null)
        assertTrue(r.ok)
        assertEquals("{\"op\":\"health\"}" to true, backend.calls.single()) // the Intent transport allows "path"
        assertEquals(backend.reply.substringAfter(' '), File(dir, "reply.json").readText())
        assertTrue("no .tmp file left", dir.listFiles()!!.none { it.name.endsWith(".tmp") })
        // an absolute reply path is taken as it is
        val abs = File(dir, "sub/out.json")
        assertTrue(router.handleIntent(true, "{\"op\":\"health\"}", TOKEN, abs.absolutePath, null).ok)
        assertTrue(abs.isFile)
    }

    @Test
    fun intentReplyNamesAreChecked() {
        for (bad in listOf("../x", "a/b", ".h", "")) {
            assertEquals(400, router.handleIntent(true, "{}", TOKEN, bad, null).status)
            assertEquals(400, router.handleIntent(true, "{}", TOKEN, null, bad).status)
        }
        assertTrue(backend.calls.isEmpty())
    }

    @Test
    fun intentFailuresKeepTheirStatusAndAreWrittenToo() {
        backend.reply = "400 {\"error\":{\"code\":\"bad_args\",\"msg\":\"unknown op\"},\"ok\":false}"
        val r = router.handleIntent(true, "{\"op\":\"zzz\"}", TOKEN, "r.json", null)
        assertEquals(400, r.status)
        assertTrue(File(dir, "r.json").readText().contains("bad_args"))
    }

    @Test
    fun intentWritesThePictureOfAView() {
        backend.bytes = bundle("{\"width\":2,\"height\":2}".toByteArray(), PNG)
        val r = router.handleIntent(true, "{\"op\":\"view\"}", TOKEN, "r.json", "view.png")
        assertTrue(r.text, r.ok)
        assertArrayEquals(PNG, File(dir, "view.png").readBytes())
        assertTrue(r.text.contains("\"width\":2") && r.text.contains("\"ok\":true"))
        assertEquals("{\"op\":\"view\"}" to true, backend.byteCalls.single())
        // a glb is no bundle
        backend.bytes = "glTF...".toByteArray()
        assertEquals(400, router.handleIntent(true, "{\"op\":\"glb\"}", TOKEN, null, "x.png").status)
        // a bundle without a picture
        backend.bytes = bundle("{}".toByteArray())
        assertEquals(400, router.handleIntent(true, "{\"op\":\"view\"}", TOKEN, null, "x.png").status)
        // the core failed: the reason of the JSON entry
        backend.bytes = ByteArray(0)
        backend.reply = "404 {\"error\":{\"code\":\"not_found\",\"msg\":\"m\"},\"ok\":false}"
        assertEquals(404, router.handleIntent(true, "{\"op\":\"view\"}", TOKEN, null, "x.png").status)
    }

    @Test
    fun aLongIntentReplyGoesToTheFileOnly() {
        backend.reply = "200 {\"data\":\"" + "x".repeat(200_000) + "\",\"ok\":true}"
        val withFile = router.handleIntent(true, "{\"op\":\"scene\"}", TOKEN, "big.json", null)
        assertTrue(withFile.ok)
        assertTrue(withFile.text.length < 1000 && withFile.text.contains("in_file_only"))
        assertEquals(backend.reply.substringAfter(' ').length, File(dir, "big.json").length().toInt())
        val noFile = router.handleIntent(true, "{\"op\":\"scene\"}", TOKEN, null, null)
        assertEquals(500, noFile.status)
        assertTrue(noFile.text.contains("reply_path"))
    }

    @Test
    fun errorJsonEscapes() {
        val j = ApiRouter.errorJson("bad_args", "a \"quote\"\n\\ and \u0001")
        assertEquals("{\"error\":{\"code\":\"bad_args\",\"msg\":\"a \\\"quote\\\"\\n\\\\ and \\u0001\"},\"ok\":false}", j)
        assertEquals(404 to "{\"a\":1}", ApiRouter.splitStatus("404 {\"a\":1}"))
        assertEquals(500, ApiRouter.splitStatus("x").first)
        assertEquals(500, ApiRouter.splitStatus("20 {}").first)
        assertEquals(500, ApiRouter.splitStatus("1234 {}").first)
    }

    @Test
    fun safeNames() {
        assertTrue(ApiRouter.isSafeName("FZK-Haus.ifc"))
        assertTrue(ApiRouter.isSafeName("a"))
        assertFalse(ApiRouter.isSafeName(""))
        assertFalse(ApiRouter.isSafeName("a/b"))
        assertFalse(ApiRouter.isSafeName("..\\x"))
        assertFalse(ApiRouter.isSafeName("a\nb"))
    }
}
