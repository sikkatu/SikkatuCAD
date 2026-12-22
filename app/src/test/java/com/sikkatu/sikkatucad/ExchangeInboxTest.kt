// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.File

class ExchangeInboxTest {
    private lateinit var dir: File
    private val seen = StoreSeen(MapStore())

    @Before
    fun setUp() {
        dir = ApiTestSupport.tempDir()
    }

    private fun put(name: String, text: String = "x", ageMs: Long = 0L): File {
        val f = File(dir, name)
        f.parentFile.mkdirs()
        f.writeText(text)
        f.setLastModified(System.currentTimeMillis() - ageMs)
        return f
    }

    @Test
    fun aFolderListsOnlyWhatTheAppCanOpen() {
        put("house-1/model.ifc")
        put("house-1/plan.DXF")
        put("house-1/model.edited.json")
        put("house-1/folder.json", """{"title":"House one"}""")
        put("house-1/.hidden.ifc")
        put("loose.ifc")
        val folders = ExchangeInbox.scan(dir, seen)
        assertEquals(1, folders.size)
        assertEquals(listOf("house-1/model.ifc", "house-1/plan.DXF"), folders[0].files.map { it.name }.sorted())
        assertEquals("House one", folders[0].title)
    }

    @Test
    fun theTitleFallsBackToTheNameOfTheFolder() {
        put("a/m.ifc")
        put("b/m.ifc")
        put("b/folder.json", "not json")
        put("c/m.ifc")
        put("c/folder.json", """{"title":"  "}""")
        put("d/m.ifc")
        put("d/folder.json", """{"title":null,"source":"x"}""")
        put("e/m.ifc")
        put("e/folder.json", """{"title":"E ✓","extra":{"a":1}}""")
        val t = ExchangeInbox.scan(dir, seen).associate { it.name to it.title }
        assertEquals(mapOf("a" to "a", "b" to "b", "c" to "c", "d" to "d", "e" to "E ✓"), t)
    }

    @Test
    fun marksFollowWhatThePersonHasOpened() {
        put("h/model.ifc", ageMs = 10_000)
        put("h/plan.dxf", ageMs = 10_000)
        var m = ExchangeInbox.scan(dir, seen)[0].files.associate { it.shortName to it.mark }
        assertEquals(InboxMark.NEW, m["model.ifc"])
        assertEquals(InboxMark.NEW, m["plan.dxf"])
        ExchangeInbox.markSeen(dir, "h/model.ifc", seen)
        m = ExchangeInbox.scan(dir, seen)[0].files.associate { it.shortName to it.mark }
        assertEquals(InboxMark.NONE, m["model.ifc"])
        assertEquals(InboxMark.NEW, m["plan.dxf"])
        put("h/model.ifc", "newer", ageMs = 0)
        m = ExchangeInbox.scan(dir, seen)[0].files.associate { it.shortName to it.mark }
        assertEquals(InboxMark.UPDATED, m["model.ifc"])
        assertTrue(ExchangeInbox.scan(dir, seen)[0].marked)
    }

    @Test
    fun askedFilesAreMarkedAndTheNewestFolderComesFirst() {
        put("old/m.ifc", ageMs = 5 * 3600_000L)
        put("new/m.ifc", ageMs = 1000)
        ExchangeInbox.markSeen(dir, "old/m.ifc", seen)
        val f = ExchangeInbox.scan(dir, seen, asked = setOf("old/m.ifc"))
        assertEquals(listOf("new", "old"), f.map { it.name })
        assertTrue(f[1].files[0].asked)
        assertEquals(InboxMark.NONE, f[1].files[0].mark)
        assertTrue("an asked file marks its folder", f[1].marked)
        assertFalse(ExchangeInbox.scan(dir, seen)[1].marked)
    }

    @Test
    fun foldersWithNothingToOpenAreNotListed() {
        put("only-passport/m.edited.json")
        File(dir, "empty").mkdirs()
        put("bad name/m.ifc")
        assertEquals(emptyList<InboxFolder>(), ExchangeInbox.scan(dir, seen))
    }

    @Test
    fun theNameOfAnEditedFile() {
        assertEquals("house-1/model.edited.ifc", ExchangeInbox.editedName("house-1/model.ifc"))
        assertEquals("house-1/model.edited.ifc", ExchangeInbox.editedName("house-1/model.edited.ifc"))
        assertEquals("h/a.b.edited.dxf", ExchangeInbox.editedName("h/a.b.dxf"))
        assertEquals("h/plan.edited.DWG", ExchangeInbox.editedName("h/plan.DWG"))
        assertEquals("h/noext.edited", ExchangeInbox.editedName("h/noext"))
        assertEquals("model.edited.ifc", ExchangeInbox.editedName("model.ifc"))
        assertEquals("h/plan.edited-2.dxf", ExchangeInbox.editedName("h/plan.dxf", 2))
        assertEquals("h/plan.edited-3.dxf", ExchangeInbox.editedName("h/plan.edited-2.dxf", 3))
        assertEquals("h/plan.edited.dxf", ExchangeInbox.editedName("h/plan.edited-2.dxf"))
    }

    private fun known(name: String) = ExchangeInbox.Known.of(dir, name)

    @Test
    fun editsAreSavedBesideEarlierOnesAndNotOverThem() {
        put("h/plan.dxf")
        val source = known("h/plan.dxf")
        assertEquals("h/plan.edited.dxf", ExchangeInbox.saveName(dir, source))
        assertNull(ExchangeInbox.earlierEdits(dir, "h/plan.edited.dxf", source))

        put("h/plan.edited.dxf", "the first day")
        put("h/plan.edited.json")
        assertEquals("h/plan.edited-2.dxf", ExchangeInbox.saveName(dir, source))
        assertEquals("plan.edited.dxf", ExchangeInbox.earlierEdits(dir, "h/plan.edited-2.dxf", source))
        put("h/plan.edited-2.dxf", "the second day")
        assertEquals("h/plan.edited-3.dxf", ExchangeInbox.saveName(dir, source))
        assertEquals("plan.edited-2.dxf", ExchangeInbox.earlierEdits(dir, "h/plan.edited-3.dxf", source))
    }

    @Test
    fun savingAgainGoesOnInTheSameFileWhileNobodyElseChangesIt() {
        put("h/plan.edited-2.dxf", "mine", ageMs = 60_000)
        val mine = known("h/plan.edited-2.dxf")
        assertEquals("h/plan.edited-2.dxf", ExchangeInbox.saveName(dir, mine))
        assertNull(ExchangeInbox.earlierEdits(dir, "h/plan.edited-2.dxf", mine))
        put("h/plan.edited-2.dxf", "a program wrote here")
        assertEquals("the first free name", "h/plan.edited.dxf", ExchangeInbox.saveName(dir, mine))
        put("h/plan.edited.dxf")
        assertEquals("h/plan.edited-3.dxf", ExchangeInbox.saveName(dir, mine))
    }

    @Test
    fun thePassportOfAnotherFileIsNotWrittenOver() {
        put("h/house.edited.ifc")
        put("h/house.edited.json", "the passport of the model")
        put("h/house.dxf")
        assertEquals("h/house.edited-2.dxf", ExchangeInbox.saveName(dir, known("h/house.dxf")))
        assertNull("no earlier edits of the drawing", ExchangeInbox.earlierEdits(dir, "h/house.edited-2.dxf", known("h/house.dxf")))
    }

    @Test
    fun whatIsThePersonsOwnWork() {
        for (n in listOf("m.edited.ifc", "m.edited.json", "p.edited-2.dxf", "p.edited.dwg", HouseSketch.FILE_NAME, "m.bcf", "m.BCF")) {
            assertTrue(n, ExchangeInbox.isOwnWork(n))
        }
        for (n in listOf("m.ifc", "edited.dxf", "my.edited.plan.dxf", "folder.json", "readme", ".edited")) assertFalse(n, ExchangeInbox.isOwnWork(n))
    }

    @Test
    fun fileOfRefusesWhatIsNotAFolderAndName() {
        put("h/m.ifc")
        put("loose.ifc")
        assertEquals(File(dir, "h/m.ifc"), ExchangeInbox.fileOf(dir, "h/m.ifc"))
        assertNull("a loose file is not in a folder", ExchangeInbox.fileOf(dir, "loose.ifc"))
        for (bad in listOf("../x.ifc", "h/../m.ifc", "h//m.ifc", "/h/m.ifc", "a/b/c.ifc", "h/none.ifc", "")) {
            assertNull(bad, ExchangeInbox.fileOf(dir, bad))
        }
    }

    @Test
    fun theIfcOfAFolderThatHoldsAGlobalId() {
        val guid = "2VcyTqt4n1rBqYj0SF3qDI"
        put("h/plan.dxf", "no model here")
        put("h/a.ifc", "#1=IFCWALL('1111111111111111111111',$,'W');")
        put("h/b.IFC", "#1=IFCWALL('$guid',$,'W');\n#2=IFCDOOR('3333333333333333333333',$,'D');")
        put("other/c.ifc", "#1=IFCWALL('$guid',$,'W');")
        assertEquals("h/b.IFC", ExchangeInbox.ifcWithGuid(dir, "h/plan.dxf", guid))
        assertNull(ExchangeInbox.ifcWithGuid(dir, "h/plan.dxf", "0000000000000000000000"))
        assertNull("a GlobalId has 22 characters", ExchangeInbox.ifcWithGuid(dir, "h/plan.dxf", "short"))
        assertNull("a loose file has no folder", ExchangeInbox.ifcWithGuid(dir, "plan.dxf", guid))
    }

    @Test
    fun aGlobalIdAcrossTheEndOfABlockIsFound() {
        val guid = "2VcyTqt4n1rBqYj0SF3qDI"
        val pad = "x".repeat((1 shl 16) - 10)
        put("h/big.ifc", "$pad'$guid' tail")
        assertEquals("h/big.ifc", ExchangeInbox.ifcWithGuid(dir, "h/p.dxf", guid))
        put("h/big.ifc", "${"y".repeat((1 shl 17) + 3)}'$guid'")
        assertEquals("h/big.ifc", ExchangeInbox.ifcWithGuid(dir, "h/p.dxf", guid))
    }

    @Test
    fun theApiNameOfAFileOneFolderDeep() {
        val f = put("house/m.ifc")
        assertEquals("house/m.ifc", ExchangeInbox.nameOf(dir, f))
        assertNull("a loose file has no folder", ExchangeInbox.nameOf(dir, put("loose.ifc")))
        assertNull("two folders deep is not an API name", ExchangeInbox.nameOf(dir, put("a/b/c.ifc")))
        assertNull("outside the directory", ExchangeInbox.nameOf(dir, ApiTestSupport.tempDir().resolve("x/m.ifc")))
        assertNull("the way out through ..", ExchangeInbox.nameOf(File(dir, "house"), f))
    }

    @Test
    fun theNumberOnTheButtonCountsMarkedFiles() {
        put("a/one.ifc")
        put("a/two.dxf")
        put("b/three.ifc")
        assertEquals(3, ExchangeInbox.markedCount(ExchangeInbox.scan(dir, seen)))
        ExchangeInbox.markSeen(dir, "a/one.ifc", seen)
        ExchangeInbox.markSeen(dir, "a/two.dxf", seen)
        assertEquals(1, ExchangeInbox.markedCount(ExchangeInbox.scan(dir, seen)))
        assertEquals("a file a program asked to show counts too", 2, ExchangeInbox.markedCount(ExchangeInbox.scan(dir, seen, setOf("a/one.ifc"))))
        ExchangeInbox.markSeen(dir, "b/three.ifc", seen)
        assertEquals(0, ExchangeInbox.markedCount(ExchangeInbox.scan(dir, seen)))
        put("a/one.ifc", "changed", ageMs = -5000L) // newer than what was seen
        assertEquals(1, ExchangeInbox.markedCount(ExchangeInbox.scan(dir, seen)))
        assertEquals(0, ExchangeInbox.markedCount(emptyList()))
    }
}
