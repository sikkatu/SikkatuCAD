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
        router = ApiRouter(backend, dir, "9.9.9", "v9.9.9 + 2 · 1a2b3c4") { TOKEN }
    }

    private fun json(r: HttpReply) = text(r)

    @Test
    fun healthNeedsNoToken() {
        val r = router.handle(request("GET", "/health", token = null))
        assertEquals(200, r.status)
        assertTrue(json(r).contains("\"api\":1") && json(r).contains("\"version\":\"9.9.9\"") && json(r).contains("\"build\":\"v9.9.9 + 2 · 1a2b3c4\""))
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
        // a path that climbs out, has a second level or an empty part never becomes a file name
        for (bad in listOf("../x.ifc", "a/../x.ifc", "a/b/c.ifc", "a//b.ifc", "a/", "/a", ".a/b.ifc", "a/.b", "a/..", "a\\b")) {
            assertEquals("name $bad", 400, router.handle(request("PUT", "/files/$bad", "x".toByteArray())).status)
        }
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
    fun theDirectoryHoldsAtMost512Files() {
        assertEquals(512, ApiRouter.MAX_FILES)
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

    // ------------------------------------------------------------------ folders (С4.1)

    private fun put(name: String, body: String) = router.handle(request("PUT", "/files/$name", body.toByteArray()))

    @Test
    fun aFileLivesInAFolderAndComesBack() {
        val put = put("house-1/model.ifc", "ISO-10303-21;")
        assertEquals(text(put), 200, put.status)
        assertTrue(json(put).contains("\"file\":\"house-1/model.ifc\""))
        assertEquals("ISO-10303-21;", File(File(dir, "house-1"), "model.ifc").readText())
        val get = router.handle(request("GET", "/files/house-1/model.ifc"))
        assertEquals(200, get.status)
        assertEquals("ISO-10303-21;", get.file!!.readText())
        // a folder file and a flat file of the same name are two files
        assertEquals(200, put("model.ifc", "flat").status)
        assertEquals("flat", File(dir, "model.ifc").readText())
        assertEquals("ISO-10303-21;", router.handle(request("GET", "/files/house-1/model.ifc")).file!!.readText())
        assertEquals(404, router.handle(request("GET", "/files/house-2/model.ifc")).status)
    }

    @Test
    fun aFolderAndAFileCannotShareAName() {
        assertEquals(200, put("a/x.bin", "x").status)
        assertEquals("a folder is there", 409, put("a", "flat").status)
        assertEquals(200, put("b", "flat").status)
        assertEquals("a file is there", 409, put("b/x.bin", "x").status)
        assertFalse(File(dir, "b").isDirectory)
    }

    @Test
    fun theListShowsFoldersWithTimesAndSha256() {
        put("house-1/model.ifc", "abc")
        put("house-1/folder.json", "{\"title\":\"House\"}")
        put("house-2/plan.dxf", "x")
        put("loose.ifc", "")
        val all = json(router.handle(request("GET", "/files")))
        for (n in listOf("house-1/model.ifc", "house-1/folder.json", "house-2/plan.dxf", "loose.ifc")) assertTrue("$n in $all", all.contains("\"name\":\"$n\""))
        // SHA-256 of "abc" and of the empty file are the published test vectors
        assertTrue(all.contains("\"sha256\":\"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\""))
        assertTrue(all.contains("\"sha256\":\"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\""))
        assertTrue(Regex("\"mtime_ms\":\\d{10,}").containsMatchIn(all))
        val one = json(router.handle(request("GET", "/files", query = mapOf("folder" to "house-1"))))
        assertTrue(one.contains("house-1/model.ifc") && one.contains("house-1/folder.json"))
        assertFalse(one.contains("house-2") || one.contains("loose.ifc"))
        assertEquals(400, router.handle(request("GET", "/files", query = mapOf("folder" to "../x"))).status)
        assertEquals(400, router.handle(request("GET", "/files", query = mapOf("folder" to "a/b"))).status)
        val none = json(router.handle(request("GET", "/files", query = mapOf("folder" to "nothing"))))
        assertTrue(none.contains("\"files\":[]"))
    }

    @Test
    fun theHashIsComputedOnceUntilTheFileChanges() {
        ApiRouter.hashRuns.set(0) // the counter is shared by all tests now
        put("h/m.ifc", "first")
        router.handle(request("GET", "/files"))
        router.handle(request("GET", "/files"))
        router.handle(request("GET", "/files", query = mapOf("folder" to "h")))
        assertEquals("one file, one computation", 1, ApiRouter.hashRuns.get())
        // another body of another size: a new hash
        put("h/m.ifc", "second body")
        val list = json(router.handle(request("GET", "/files")))
        assertEquals(2, ApiRouter.hashRuns.get())
        val want = java.security.MessageDigest.getInstance("SHA-256").digest("second body".toByteArray()).joinToString("") { "%02x".format(it) }
        assertTrue(list.contains(want))
        // the same size but another time: the pair (size, mtime) tells it changed
        val f = File(File(dir, "h"), "m.ifc")
        f.writeText("SECOND BODY")
        f.setLastModified(f.lastModified() + 5_000)
        val after = json(router.handle(request("GET", "/files")))
        assertEquals(3, ApiRouter.hashRuns.get())
        assertFalse(after.contains(want))
    }

    @Test
    fun theTotalSizeIsLimitedAndAnOverwriteCountsOnlyTheDifference() {
        val smallDir = ApiTestSupport.tempDir()
        val small = ApiRouter(backend, smallDir, "9.9.9", maxFiles = 512, maxTotalBytes = 100) { TOKEN }
        fun p(name: String, n: Int) = small.handle(request("PUT", "/files/$name", ByteArray(n)))
        assertEquals(200, p("a/x.bin", 60).status)
        val over = p("b/y.bin", 50)
        assertEquals(409, over.status)
        assertTrue(json(over).contains("\"io\""))
        assertFalse("a failed upload leaves no folder", File(smallDir, "b").exists())
        assertEquals(200, p("b/y.bin", 40).status)
        assertEquals("full", 409, p("c.bin", 1).status)
        assertEquals("100 bytes held, 60 replaced by 60", 200, p("a/x.bin", 60).status)
        assertEquals("replaced by a bigger one", 409, p("a/x.bin", 61).status)
        small.handle(request("DELETE", "/files/a/x.bin"))
        assertEquals(200, p("c.bin", 60).status)
    }

    @Test
    fun deleteInAFolderRemovesTheFolderWhenItIsEmpty() {
        put("house-1/a.ifc", "a")
        put("house-1/b.ifc", "b")
        assertEquals(200, router.handle(request("DELETE", "/files/house-1/a.ifc")).status)
        assertTrue(File(dir, "house-1").isDirectory)
        assertEquals(404, router.handle(request("DELETE", "/files/house-1/a.ifc")).status)
        assertEquals(200, router.handle(request("DELETE", "/files/house-1/b.ifc")).status)
        assertFalse("the empty folder is gone", File(dir, "house-1").exists())
        // a folder name is not a file: DELETE does not remove a folder that still holds files
        put("house-2/a.ifc", "a")
        assertEquals(404, router.handle(request("DELETE", "/files/house-2")).status)
        assertTrue(File(dir, "house-2/a.ifc").isFile)
    }

    private fun ageDays(name: String, days: Long) {
        File(dir, name).setLastModified(System.currentTimeMillis() - days * 24 * 3600 * 1000L - 60_000L)
    }

    @Test
    fun theSweepKeepsAFolderForThirtyDays() {
        put("rel/model.ifc", "x")
        ageDays("rel/model.ifc", 5)
        File(dir, "loose.bin").writeText("x")
        ageDays("loose.bin", 5)
        put("young/model.ifc", "x")
        ageDays("young/model.ifc", 29)
        router.sweep()
        assertFalse("a loose file goes after a day", File(dir, "loose.bin").exists())
        assertTrue(File(dir, "rel/model.ifc").exists())
        assertTrue("29 days is not enough", File(dir, "young/model.ifc").exists())
    }

    @Test
    fun aFolderWhoseNewestFileIsOlderThanThirtyDaysGoesWhole() {
        put("gone/model.ifc", "x")
        put("gone/plan.dxf", "x")
        put("gone/folder.json", "{}")
        for (n in listOf("gone/model.ifc", "gone/plan.dxf", "gone/folder.json")) ageDays(n, 31)
        router.sweep()
        assertFalse(File(dir, "gone").exists())
    }

    @Test
    fun aFolderWithThePersonsOwnWorkIsNotSwept() {
        for (mine in listOf("model.edited.ifc", "plan.edited-2.dxf", HouseSketch.FILE_NAME, "model.bcf")) {
            put("own/model.ifc", "x")
            put("own/$mine", "x")
            ageDays("own/model.ifc", 400)
            ageDays("own/$mine", 400)
            router.sweep()
            assertTrue(mine, File(dir, "own/$mine").exists())
            assertTrue("what it was made from stays too", File(dir, "own/model.ifc").exists())
            File(dir, "own").deleteRecursively()
        }
    }

    @Test
    fun filesInFoldersOfAFolderCount() {
        File(dir, "house/out/sheets").mkdirs()
        File(dir, "house/out/sheets/plan.dxf").writeText("x")
        put("house/old.ifc", "x")
        ageDays("house/old.ifc", 90)
        router.sweep()
        assertTrue(File(dir, "house/out/sheets/plan.dxf").exists())
        ageDays("house/out/sheets/plan.dxf", 31)
        router.sweep()
        assertFalse(File(dir, "house").exists())
    }

    @Test
    fun oneNewFileKeepsTheWholeFolder() {
        put("live/model.ifc", "x")
        put("live/model.edited.ifc", "x")
        ageDays("live/model.ifc", 90)
        router.sweep()
        assertTrue("the old file stays with its folder", File(dir, "live/model.ifc").exists())
        assertTrue(File(dir, "live/model.edited.ifc").exists())
    }

    @Test
    fun anEmptyFolderIsAProjectThatHasJustBegun() {
        File(dir, "new/out").mkdirs()
        File(dir, "old").mkdirs()
        ageDays("old", 31)
        router.sweep()
        assertTrue("a program has only made its folders", File(dir, "new/out").isDirectory)
        assertFalse("nothing came for thirty days", File(dir, "old").exists())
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
        for (bad in listOf("../x", "a/b/c", "a/../b", ".h", "")) {
            assertEquals(400, router.handleIntent(true, "{}", TOKEN, bad, null).status)
            assertEquals(400, router.handleIntent(true, "{}", TOKEN, null, bad).status)
        }
        assertTrue(backend.calls.isEmpty())
    }

    @Test
    fun intentReplyMayGoIntoAFolder() {
        val r = router.handleIntent(true, "{\"op\":\"health\"}", TOKEN, "house-1/reply.json", null)
        assertTrue(r.text, r.ok)
        assertTrue(File(File(dir, "house-1"), "reply.json").isFile)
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

    /** 1.3.5 (Г2): a reply may not be written into the app's own data (its settings hold the token). */
    @Test
    fun anIntentReplyDoesNotGoIntoTheAppsOwnData() {
        val data = ApiTestSupport.tempDir()
        val api = File(data, "files/api").apply { mkdirs() }
        val open = File(data.parentFile, "external-" + data.name).apply { mkdirs() }
        val r = ApiRouter(backend, api, "9.9.9", privateRoots = listOf(data), openRoots = listOf(open)) { TOKEN }
        backend.reply = "200 {\"data\":{},\"ok\":true}"
        val prefs = File(data, "shared_prefs/api_prefs.xml").absolutePath
        assertEquals(400, r.handleIntent(true, "{\"op\":\"ping\"}", TOKEN, prefs, null).status)
        assertEquals(400, r.handleIntent(true, "{\"op\":\"ping\"}", TOKEN, File(data, "files/api/../../databases/x").path, null).status)
        assertEquals(200, r.handleIntent(true, "{\"op\":\"ping\"}", TOKEN, File(api, "reply.json").absolutePath, null).status)
        assertEquals(200, r.handleIntent(true, "{\"op\":\"ping\"}", TOKEN, File(open, "reply.json").absolutePath, null).status)
        assertEquals(200, r.handleIntent(true, "{\"op\":\"ping\"}", TOKEN, "plain.json", null).status)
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
        assertTrue(ApiRouter.isSafeName("house-1/model.ifc"))
        assertTrue(ApiRouter.isSafeName("a/b"))
        assertFalse("two levels", ApiRouter.isSafeName("a/b/c"))
        assertFalse(ApiRouter.isSafeName("a/"))
        assertFalse(ApiRouter.isSafeName("/a"))
        assertFalse(ApiRouter.isSafeName("a/.."))
        assertFalse(ApiRouter.isSafeName("../a"))
        assertFalse(ApiRouter.isSafeName("..\\x"))
        assertFalse(ApiRouter.isSafeName("a\nb"))
    }
}
