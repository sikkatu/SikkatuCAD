// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.DrawTool.Prim
import com.sikkatu.sikkatucad.DrawTool.Prompt
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.math.abs

/**
 * Live drawing (T15c): a finger places points, the shape is previewed as the finger moves, the numbers can be typed,
 * and `params` is what the API request `add` takes. The scenarios are the ones of `tests/fixtures/draw_tool.json` of the
 * Rust crate, which adds the very same parameters to a drawing (`draw_ops.rs`): the two sides cannot drift apart.
 */
class DrawToolTest {

    private val origin = Point2(500.0, 350.0)
    private val span = 200.0
    private fun tool(type: String) = DrawTool(type, origin, span)

    private fun tap(t: DrawTool, x: Double, y: Double) {
        t.down(Point2(x, y), 5.0)
        t.up(Point2(x, y))
    }

    private fun drag(t: DrawTool, from: Point2, to: Point2) {
        t.down(from, 5.0)
        t.move(Point2((from.x + to.x) / 2, (from.y + to.y) / 2), 1.0)
        t.move(to, 1.0)
        t.up(to)
    }

    private fun same(a: Any?, b: Any?, path: String = "") {
        when {
            a is JSONObject && b is JSONObject -> {
                assertEquals("$path keys", b.keys().asSequence().toSet(), a.keys().asSequence().toSet())
                for (k in b.keys()) same(a.get(k), b.get(k), "$path/$k")
            }
            a is JSONArray && b is JSONArray -> {
                assertEquals("$path length", b.length(), a.length())
                for (i in 0 until b.length()) same(a.get(i), b.get(i), "$path[$i]")
            }
            a is Number && b is Number -> assertTrue("$path: $a vs $b", abs(a.toDouble() - b.toDouble()) < 1e-6)
            else -> assertEquals(path, b, a)
        }
    }

    /** The scenarios of the shared file, drawn by a finger the way a person would. */
    private fun scenario(name: String): DrawTool = when (name) {
        "line_drag" -> tool("LINE").also { drag(it, Point2(0.0, 0.0), Point2(100.0, 50.0)) }
        "line_taps" -> tool("LINE").also { tap(it, 0.0, 0.0); tap(it, 30.0, 40.0) }
        "rect" -> tool("RECT").also { tap(it, 0.0, 0.0); tap(it, 40.0, 30.0) }
        "circle" -> tool("CIRCLE").also { tap(it, 10.0, 10.0); tap(it, 40.0, 50.0) }
        "arc_quarter" -> tool("ARC").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0); tap(it, 0.0, 10.0) }
        "arc_three_quarters" -> tool("ARC").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0); tap(it, 0.0, -10.0) }
        "polygon" -> tool("POLYGON").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0); assertTrue(it.set("sides", "5")) }
        "ellipse" -> tool("ELLIPSE").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0); tap(it, 0.0, 4.0) }
        "polyline_closed" -> tool("LWPOLYLINE").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0); tap(it, 10.0, 5.0); assertTrue(it.set("closed", "true")) }
        "polyline_open" -> tool("LWPOLYLINE").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0); tap(it, 10.0, 5.0) }
        "point" -> tool("POINT").also { tap(it, 7.0, 8.0) }
        "text" -> tool("TEXT").also { tap(it, 3.0, 4.0); assertTrue(it.set("text", "Hi")); assertTrue(it.set("height", "2.5")) }
        "dimension_left" -> tool("DIMENSION").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0); tap(it, 5.0, 3.0) }
        "dimension_right" -> tool("DIMENSION").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0); tap(it, 5.0, -3.0) }
        "line_typed" -> tool("LINE").also { assertTrue(it.set("len", "100")); assertTrue(it.set("ang", "90")) }
        else -> error(name)
    }

    private fun fixture(): JSONObject {
        val file = listOf("../rust-bridge/tests/fixtures/draw_tool.json", "rust-bridge/tests/fixtures/draw_tool.json").map { File(it) }.first { it.isFile }
        return JSONObject(file.readText())
    }

    @Test
    fun theParamsOfEveryScenarioAreTheOnesTheCoreIsTestedWith() {
        val shared = fixture().getJSONObject("scenarios")
        val names = shared.keys().asSequence().toList()
        assertTrue(names.size >= 15)
        for (name in names) {
            val entry = shared.getJSONObject(name)
            val t = scenario(name)
            assertEquals(name, entry.getString("type"), t.type)
            val got = t.params()
            assertNotNull("$name: no params", got)
            same(got, entry.getJSONObject("params"), name)
        }
    }

    @Test
    fun aDragShowsTheLineWhileTheFingerMoves() {
        val t = tool("LINE")
        t.down(Point2(0.0, 0.0), 5.0)
        assertEquals(listOf<Prim>(Prim.Mark(Point2(0.0, 0.0))), t.preview())
        t.move(Point2(30.0, 40.0), 1.0)
        assertEquals(listOf<Prim>(Prim.Poly(listOf(Point2(0.0, 0.0), Point2(30.0, 40.0)))), t.preview())
        assertEquals("L 50   53.13°", t.liveLabel())
        assertFalse("the finger is still down: nothing is placed as the end yet", t.complete)
        t.move(Point2(60.0, 80.0), 1.0)
        assertEquals("L 100   53.13°", t.liveLabel())
        t.up(Point2(60.0, 80.0))
        assertTrue(t.complete)
        assertEquals(Prompt.CONFIRM, t.prompt())
        assertTrue(t.canConfirm())
    }

    @Test
    fun aTapIsNotADrag() {
        val t = tool("LINE")
        t.down(Point2(0.0, 0.0), 5.0)
        t.move(Point2(0.3, 0.2), 1.0) // a shaking finger
        t.up(Point2(0.3, 0.2))
        assertEquals("one point, not two", 1, t.points.size)
        assertEquals(Prompt.END, t.prompt())
    }

    @Test
    fun aPolylineGrowsPointByPointAndTheConfirmIsUpToThePerson() {
        val t = tool("LWPOLYLINE")
        tap(t, 0.0, 0.0)
        assertFalse(t.canConfirm())
        tap(t, 10.0, 0.0)
        assertTrue(t.canConfirm())
        tap(t, 10.0, 10.0)
        assertEquals(3, t.points.size)
        assertEquals(Prompt.CONFIRM, t.prompt())
        t.down(Point2(20.0, 10.0), 5.0) // the next segment follows the finger
        assertEquals(Prim.Poly(listOf(Point2(0.0, 0.0), Point2(10.0, 0.0), Point2(10.0, 10.0), Point2(20.0, 10.0))), t.preview().single())
        t.up(Point2(20.0, 10.0))
        assertEquals(4, t.points.size)
        t.undoPoint()
        assertEquals(3, t.points.size)
    }

    @Test
    fun aFinishedShapeAllowsMovingOnePointByTouchingNearIt() {
        val t = scenario("line_taps")
        t.down(Point2(30.5, 40.5), 3.0) // near the end
        t.move(Point2(60.0, 80.0), 1.0)
        assertEquals(Point2(60.0, 80.0), t.points[1])
        t.up(Point2(60.0, 80.0))
        assertEquals(2, t.points.size)
        assertEquals(Point2(60.0, 80.0), t.points[1])
        t.down(Point2(300.0, 300.0), 3.0) // far from both: nothing happens
        t.move(Point2(310.0, 310.0), 1.0)
        t.up(Point2(310.0, 310.0))
        assertEquals(listOf(Point2(0.0, 0.0), Point2(60.0, 80.0)), t.points)
    }

    @Test
    fun aSecondFingerCancelsTheTouch() {
        val t = tool("LINE")
        tap(t, 0.0, 0.0)
        t.down(Point2(50.0, 0.0), 5.0)
        t.cancelTouch() // the pinch of a zoom began
        t.up(Point2(60.0, 0.0))
        assertEquals("the zoom did not place a point", 1, t.points.size)
    }

    @Test
    fun theNumbersFollowTheShapeAndTheShapeFollowsTheNumbers() {
        val t = scenario("line_taps")
        fun field(k: String) = t.fields().first { it.key == k }.value
        assertEquals("0, 0", field("start"))
        assertEquals("50", field("len"))
        assertEquals("53.13", field("ang"))
        assertTrue(t.set("len", "100"))
        assertEquals("60, 80", t.points[1].let { "${Math.round(it.x)}, ${Math.round(it.y)}" })
        assertTrue(t.set("ang", "0"))
        assertEquals(Point2(100.0, 0.0).x, t.points[1].x, 1e-9)
        assertEquals(0.0, t.points[1].y, 1e-9)
        assertTrue("start moves the whole line", t.set("start", "10, 20"))
        assertEquals(Point2(110.0, 20.0).x, t.points[1].x, 1e-9)
        assertEquals(20.0, t.points[1].y, 1e-9)
        assertFalse("a bad number is refused", t.set("len", "abc"))
        assertFalse("a zero length too", t.set("len", "0"))
        assertEquals("the shape stayed", 100.0, Math.hypot(t.points[1].x - t.points[0].x, t.points[1].y - t.points[0].y), 1e-9)
    }

    @Test
    fun numbersCanMakeAShapeWithoutAnyTouch() {
        val t = tool("CIRCLE")
        assertEquals("", t.fields().first { it.key == "radius" }.value)
        assertFalse(t.canConfirm())
        assertTrue(t.set("radius", "30"))
        assertEquals(origin, t.points[0])
        val params = t.params()!!
        assertEquals(30.0, params.getDouble("radius"), 1e-9)
        assertEquals(500.0, params.getJSONArray("center").getDouble(0), 1e-9)
        assertTrue(t.set("center", "1, 2"))
        assertEquals(1.0, t.params()!!.getJSONArray("center").getDouble(0), 1e-9)
    }

    @Test
    fun aShapeThatTheCoreWouldRefuseCannotBeConfirmed() {
        val line = tool("LINE").also { tap(it, 5.0, 5.0); tap(it, 5.0, 5.0) }
        assertNull(line.params())
        val rect = tool("RECT").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0) }
        assertNull("a flat rectangle", rect.params())
        val text = tool("TEXT").also { tap(it, 0.0, 0.0) }
        assertNull("a text with no words", text.params())
        assertTrue(text.set("text", "A"))
        assertNotNull(text.params())
        val arc = tool("ARC").also { tap(it, 0.0, 0.0); tap(it, 10.0, 0.0); tap(it, 20.0, 0.0) }
        assertNull("an arc whose end is its start", arc.params())
    }

    @Test
    fun theLabelsAndThePromptsGoWithTheSteps() {
        val arc = tool("ARC")
        assertEquals(Prompt.CENTER, arc.prompt())
        tap(arc, 0.0, 0.0)
        assertEquals(Prompt.ARC_START, arc.prompt())
        tap(arc, 10.0, 0.0)
        assertEquals(Prompt.ARC_END, arc.prompt())
        arc.down(Point2(0.0, 10.0), 5.0)
        assertTrue(arc.preview().any { it is Prim.Arc })
        assertEquals("R 10   0° → 90°", arc.liveLabel())
        arc.up(Point2(0.0, 10.0))
        assertEquals(Prompt.CONFIRM, arc.prompt())
        assertEquals(Prompt.START, tool("DIMENSION").prompt())
        assertEquals(Prompt.POSITION, tool("POINT").prompt())
    }

    @Test
    fun theTypedTextIsPreviewedWhereItWillStand() {
        val t = scenario("text")
        val p = t.preview().single() as Prim.Text
        assertEquals("Hi", p.text)
        assertEquals(2.5, p.height, 1e-9)
        assertEquals(Point2(3.0, 4.0), p.at)
    }

    @Test
    fun undoPointTakesTheLastPointBack() {
        val t = scenario("rect")
        t.undoPoint()
        assertEquals(1, t.points.size)
        assertEquals(Prompt.OPPOSITE, t.prompt())
        t.undoPoint()
        t.undoPoint() // nothing left: no failure
        assertTrue(t.points.isEmpty())
    }
}
