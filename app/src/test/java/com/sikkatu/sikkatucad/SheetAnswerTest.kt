// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** A sheet of plans of Sikkatu is known by its texts, and the answer to it is the file that docs/API.md describes. */
class SheetAnswerTest {

    @get:Rule
    val folder = TemporaryFolder()

    private var last = 0

    private fun text(layer: String, x: Double, y: Double, height: Double, words: String) =
        DxfText(Point2(x, y), words, height, layer, handle = (0x100 + last++).toString(16).uppercase())

    /**
     * A sheet as Sikkatu lays it out: the title, the variants side by side with an explanation, the storeys one under
     * another with their rooms, the line for the mark, notes. [variant] and [storey] are the words of its language.
     */
    private fun sheet(variants: Int = 2, title: String = "Варианты плана plan-0123456789ab: seed 1", variant: String = "Вариант", storey: (Int) -> String = { "Этаж $it, отметка +0.000" }): DxfDocument {
        val e = ArrayList<DxfEntity>()
        e += text("TITLE", 0.0, 0.0, 600.0, title)
        for (v in 0 until variants) {
            val x = v * 18_000.0
            e += text("TITLE", x, -1200.0, 500.0, "$variant c${v + 1}")
            e += text("TITLE", x, -2030.0, 220.0, "Пятно 10 × 8 м; лучше, чем c${2 - v}")
            for (s in 1..2) {
                val y = -3600.0 - (s - 1) * 13_000.0
                e += text("TITLE", x, y, 350.0, storey(s))
                e += DxfPolyline(listOf(Point2(x + 1000, y - 1000), Point2(x + 11_000, y - 1000), Point2(x + 11_000, y - 9000), Point2(x + 1000, y - 9000)), true, "WALL")
                val living = text("ROOM", x + 3000, y - 3000, 220.0, if (s == 1) "Гостиная" else "Спальня")
                e += living
                e += living.copy(position = Point2(x + 3100, y - 3350), text = "35,6 м²")
                e += text("ROOM", x + 9000, y - 8000, 220.0, if (s == 1) "Кухня" else "Детская")
            }
            e += text("TITLE", x, -28_000.0, 400.0, "Оценка владельца (1–5): ____")
        }
        e += text("TITLE", 0.0, -29_000.0, 350.0, "Поправки: 3")
        return DxfDocument("variants.dxf", e, units = "Millimeters")
    }

    @Test
    fun aSheetOfPlansIsKnownInEveryLanguageOfSikkatu() {
        for ((variant, storey) in listOf("Вариант" to "Этаж %d, отметка", "Variant" to "Storey %d, level", "方案" to "第 %d 层", "แบบที่" to "ชั้น %d", "Variante" to "Nivel %d")) {
            val s = PlanSheet.of(sheet(variant = variant, storey = { storey.format(it) }))!!
            assertEquals("plan-0123456789ab", s.run)
            assertEquals(listOf("c1", "c2"), s.variants.map { it.id })
            assertEquals("$variant c2", s.variants[1].title)
            assertEquals(PlanSheet.Place("c2", 2, s.placeOf(Point2(27_000.0, -24_500.0)).near), s.placeOf(Point2(27_000.0, -24_500.0)))
        }
    }

    @Test
    fun anotherDrawingIsNoSheetOfPlans() {
        assertNull("no run is named", PlanSheet.of(sheet(title = "Варианты плана")))
        assertNull("no variant is named", PlanSheet.of(sheet(variants = 0)))
        assertNull(PlanSheet.of(DxfDocument("plan.dxf", listOf(text("TEXT", 0.0, 0.0, 600.0, "plan-0123456789ab c1")))))
    }

    @Test
    fun aPlaceOfThePlanHasItsVariantItsStoreyAndTheNearestRoom() {
        val s = PlanSheet.of(sheet())!!
        assertEquals(PlanSheet.Place("c1", 1, "Гостиная"), s.placeOf(Point2(2000.0, -5500.0)))
        assertEquals(PlanSheet.Place("c1", 2, "Детская"), s.placeOf(Point2(9500.0, -24_000.0)))
        assertEquals(PlanSheet.Place("c2", 1, "Кухня"), s.placeOf(Point2(28_000.0, -11_000.0)))
        assertEquals("before the first column", "c1", s.placeOf(Point2(-3000.0, -5000.0)).variant)
        assertEquals("the line for the mark is no storey", 2, s.placeOf(Point2(2000.0, -28_500.0)).storey)
        assertEquals("over the plans", 1, s.placeOf(Point2(2000.0, -1000.0)).storey)
    }

    @Test
    fun aVariantIsShownWithAllItsStoreysAndWithoutTheNotesUnderThem() {
        val (a, b) = PlanSheet.of(sheet())!!.variants
        assertTrue(a.area.minX <= 0.0 && a.area.maxX <= 18_000.0 && b.area.minX >= 18_000.0)
        assertTrue("the walls of the second storey", a.area.minY <= -25_600.0)
        assertTrue("not the notes", a.area.minY > -31_000.0)
    }

    // ---- the answer

    private val given = SheetAnswer()
        .scoring("c1", 4).scoring("c2", 2).choosing("c1").remarking("c1", " кухню больше ")
        .noting(SheetAnswer.Note(PlanSheet.Place("c1", 2, "Детская"), Point2(9500.4, -24_000.0), "окно шире"))

    @Test
    fun theSameTouchAgainTakesAMarkOrTheChoiceBack() {
        assertEquals(2, given.scoring("c1", 2).scores["c1"])
        assertFalse("c1" in given.scoring("c1", 4).scores)
        assertNull(given.choosing("c1").choice)
        assertEquals("c2", given.choosing("c2").choice)
        assertFalse("c1" in given.remarking("c1", "  ").remarks)
        assertEquals("дверь", given.changing(0, " дверь ").notes.single().text)
        assertEquals(emptyList<SheetAnswer.Note>(), given.changing(0, "").notes)
        assertTrue(SheetAnswer().isEmpty)
        assertFalse("what was sent and then changed is not sent", given.copy(sent = true).scoring("c2", 5).sent)
    }

    @Test
    fun theFileSaysWhatWasAnsweredAndToWhat() {
        val s = PlanSheet.of(sheet())!!
        val o = JSONObject(given.toFile(s, SheetAnswer.Source("variants.dxf", "ab12"), "words", "ru", "2026-12-22T10:00:00+07:00", "1.3.6").toString())
        assertEquals("sikkatucad-answer", o.getString("format"))
        assertEquals(1, o.getInt("version"))
        assertEquals("plan-0123456789ab", o.getString("run"))
        assertEquals("c1", o.getString("choice"))
        assertEquals("variants.dxf", o.getJSONObject("sheet").getString("name"))
        val (a, b) = (0..1).map { o.getJSONArray("variants").getJSONObject(it) }
        assertEquals(listOf("c1", 4, "кухню больше"), listOf(a["id"], a["score"], a["remark"]))
        assertTrue(b.isNull("remark"))
        val n = o.getJSONArray("notes").getJSONObject(0)
        assertEquals(listOf("c1", 2, "Детская", "окно шире"), listOf(n["variant"], n["storey"], n["near"], n["text"]))
        assertEquals("[9500,-24000]", n.getJSONArray("at").toString())
        assertTrue("no choice is said, not left out", JSONObject(given.choosing("c1").toFile(s, SheetAnswer.Source("v", ""), "", "ru", "", "").toString()).isNull("choice"))
        assertEquals("variants.answer.json", SheetAnswer.fileName("variants.dxf"))
        assertTrue("it is not cleaned away", ExchangeInbox.isOwnWork("variants.answer.json"))
    }

    @Test
    fun anAnswerThatIsNotFinishedIsThereNextTime() {
        val dir = File(folder.root, "answers")
        AnswerDrafts(dir).put("plan-0123456789ab", given)
        val again = AnswerDrafts(dir).of("plan-0123456789ab")
        assertEquals(given.copy(notes = given.notes.map { it.copy(at = Point2(9500.0, -24_000.0)) }), again)
        assertTrue("another run has its own", AnswerDrafts(dir).of("plan-ffffffffffff").isEmpty)
        AnswerDrafts(dir).put("plan-0123456789ab", SheetAnswer())
        assertEquals("an empty one is not kept", 0, dir.listFiles()!!.size)
        repeat(60) { AnswerDrafts(dir).put("plan-%012x".format(it), given) }
        assertEquals(50, dir.listFiles()!!.size)
    }

    @Test
    fun theAnswerIsInSentencesToo() {
        val s = PlanSheet.of(sheet())!!
        assertEquals(
            listOf(
                "Ответ на планы plan-0123456789ab.", "Строить вариант c1.", "Вариант c1: оценка 4 из 5.", "Вариант c1: кухню больше",
                "Вариант c2: оценка 2 из 5.", "Вариант c1, этаж 2, рядом «Детская»: окно шире",
            ),
            AnswerWords.of(s, given, Words("values-ru").say).lines(),
        )
        for (language in listOf("values", "values-zh", "values-es", "values-th")) assertEquals(language, 6, AnswerWords.of(s, given, Words(language).say).lines().size)
    }

    @Test
    fun theMarksStandBesideTheHeadingsAndAtThePlaces() {
        val s = PlanSheet.of(sheet())!!
        val screen = SketchNumbersTest.screen(0.03, 1280, 800, Point2(-1000.0, -26_000.0))
        val marks = AnswerMarks(s, given, "Выбран").on(screen)
        assertEquals(listOf("★★★★☆  Выбран", "★★☆☆☆", "1"), marks.map { it.text })
        val head = s.variants[0].head
        val end = screen.at(head.position).first + screen.measure(head.text, DrawingText.textSize(head.height * 0.03, DrawingText.DEFAULT_CAP_RATIO))
        assertTrue("after the words of the heading", MarkBox.of(marks[0], screen).left >= end)
    }
}
