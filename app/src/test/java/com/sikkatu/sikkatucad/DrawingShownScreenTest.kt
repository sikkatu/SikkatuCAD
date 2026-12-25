// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.hypot
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** What the main screen shows of a drawing is what the drawing has, and what a touch and a measurement answer is that too. */
class DrawingShownScreenTest : ScreenTest() {

    /** A drawing in metres: a line of 2.354 m on the layer WALL and a frame of a tolerance, which is not drawn. */
    private val metres = listOf(
        "0" to "SECTION", "2" to "HEADER", "9" to "\$ACADVER", "1" to "AC1015", "9" to "\$INSUNITS", "70" to "6", "0" to "ENDSEC",
        "0" to "SECTION", "2" to "TABLES", "0" to "TABLE", "2" to "LAYER",
        "0" to "LAYER", "2" to "WALL", "70" to "0", "62" to "7", "6" to "CONTINUOUS", "0" to "ENDTAB", "0" to "ENDSEC",
        "0" to "SECTION", "2" to "ENTITIES",
        "0" to "LINE", "5" to "A1", "100" to "AcDbEntity", "8" to "WALL", "100" to "AcDbLine",
        "10" to "0.0", "20" to "0.0", "30" to "0.0", "11" to "2.354", "21" to "0.0", "31" to "0.0",
        "0" to "SHAPE", "5" to "A2", "100" to "AcDbEntity", "8" to "WALL", "100" to "AcDbShape",
        "10" to "0.0", "20" to "1.0", "30" to "0.0", "40" to "1.0", "2" to "TRACK", "0" to "ENDSEC", "0" to "EOF",
    )

    private fun text(name: String) = File(folder.root, name).apply { writeText(metres.joinToString("") { "${it.first}\n${it.second}\n" }) }

    /** The same drawing as a binary DXF. */
    private fun binary(name: String): File {
        val out = ByteArrayOutputStream()
        fun number(size: Int, put: ByteBuffer.() -> Unit) = out.write(ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN).apply(put).array())
        out.write("AutoCAD Binary DXF\r\n\u001a\u0000".toByteArray(Charsets.ISO_8859_1))
        for ((code, value) in metres) {
            number(2) { putShort(code.toShort()) }
            when (code.toInt()) {
                in 10..59 -> number(8) { putDouble(value.toDouble()) }
                in 60..79 -> number(2) { putShort(value.toShort()) }
                else -> out.write(value.toByteArray() + 0)
            }
        }
        return File(folder.root, name).apply { writeBytes(out.toByteArray()) }
    }

    private fun MainActivity.touch(x: Double, y: Double): Picked? {
        canvas.clearSelection()
        onCanvasTap(x, y, 0.01)
        worked()
        return privately("currentSelection")
    }

    @Test
    fun whatIsNotDrawnIsNamed() {
        assertEquals("Opened: 2 objects. Not shown yet: " + app.getString(R.string.ed_type_SHAPE) + " × 1", mainWith(text("metres.dxf")).get().status)
    }

    @Test
    fun aBinaryDxfOpens() {
        val screen = mainWith(binary("binary.dxf")).get()
        assertEquals(1, shown)
        assertTrue(screen.status, screen.status.startsWith("Opened: 2 objects."))
    }

    @Test
    fun aHiddenLayerDoesNotAnswerATouch() {
        val screen = mainWith(text("metres.dxf")).get()
        assertNotNull("the line is under the finger", screen.touch(1.0, 0.0))
        val layers = OpenDrawing.layers
        layers.choose("WALL", drawn = false)
        screen.canvas.setHiddenLayers(layers.hidden)
        assertNull("what is not seen is not picked", screen.touch(1.0, 0.0))
        val near = Point2(2.35, 0.004)
        val free = screen.canvas.snapped(near)
        assertTrue("nothing draws the point to it: $free", hypot(free.x - near.x, free.y - near.y) < 1e-3 && free != Point2(2.354, 0.0))
        layers.choose("WALL", drawn = true)
        screen.canvas.setHiddenLayers(layers.hidden)
        assertEquals(Point2(2.354, 0.0), screen.canvas.snapped(near))
    }

    /** Where the first point of a measurement lands when the finger puts it at [point]. */
    private fun DxfCanvasView.snapped(point: Point2): Point2 {
        setMeasureMode(MeasureMode.NONE)
        setMeasureMode(MeasureMode.DISTANCE)
        finger(point)
        until("the point is there") { privately<Point2?>("measureStart") != null }
        return privately("measureStart")
    }

    @Test
    fun aMeasurementIsToldInTheUnitOfTheDrawing() {
        AppLanguageContext.save(app, "ru")
        val screen = mainWith(text("metres.dxf")).get()
        screen.canvas.setMeasureMode(MeasureMode.DISTANCE)
        var told: String? = null
        val listener = screen.canvas.listener!!
        screen.canvas.listener = object : DxfCanvasView.Listener by listener {
            override fun onMeasureUpdated(summary: String?) {
                told = summary
            }
        }
        val put = DxfCanvasView::class.java.getDeclaredMethod("commitMeasurementPoint", Point2::class.java).apply { isAccessible = true }
        put.invoke(screen.canvas, Point2(0.0, 0.0))
        put.invoke(screen.canvas, Point2(2.354, 0.0))
        until("the core has measured; it says \"$told\"") { told == "Расстояние: 2,354 м" }
    }
}
