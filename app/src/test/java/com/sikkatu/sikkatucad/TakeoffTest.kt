// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.util.Locale
import java.util.zip.ZipInputStream
import javax.xml.parsers.DocumentBuilderFactory
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

/** The bill of quantities on the screen and as a table in both formats. */
class TakeoffTest {
    private val before = AppLanguage.currentLocale

    @After
    fun asBefore() = AppLanguage.remember(before)

    private val reply = JSONObject(
        """{"total":4,"count":6,"totals":{"wall":{"count":3,"length":15.5,"area":38.25,"area_gross":42.0,"volume":7.65,"waste":2.5,"area_with_waste":39.206,"volume_with_waste":7.841},
            "footing":{"count":1},"pipe":{"count":2,"length":4.5,"waste":0.0,"length_with_waste":4.5}},
            "rows":[
             {"kind":"wall","type":"Outer","material":"Brick","thickness":0.2,"external":true,"count":2,"length":10.5,"area":25.0,"area_gross":28.0,"volume":5.0,"waste":2.5,"area_with_waste":25.625,"volume_with_waste":5.125},
             {"kind":"wall","material":"Block & glue","thickness":0.1,"external":false,"count":1,"length":5.0,"area":13.25,"area_gross":14.0,"volume":2.65,"not_cut":1,"waste":2.5,"area_with_waste":13.581,"volume_with_waste":2.716},
             {"kind":"footing","count":1,"unmeasured":1},
             {"kind":"pipe","type":"PP","diameter":0.0125,"system":"SEWAGE","count":2,"length":4.5,"waste":0.0,"length_with_waste":4.5}],
            "elements":[{"row":0,"guid":"a","name":"W1","storey":"1","length":4.5,"area":10.0,"volume":2.0},{"row":0,"guid":"b","name":null,"storey":null,"length":6.0},
             {"row":1,"guid":"c","name":"W<3>","storey":"1"},{"row":2,"guid":"d"},{"row":3,"guid":"e"},{"row":3,"guid":"f"}]}""",
    )

    private fun bill(folder: String = "values", locale: Locale = Locale.ENGLISH): Takeoff {
        AppLanguage.remember(locale)
        return Takeoff(reply, Words(folder).say) { if (it == "SEWAGE") "Sewer" else it }
    }

    @Test
    fun aKindHeadsItsRowsAndEachLineKnowsItsElements() {
        val lines = bill().lines()
        assertEquals(
            listOf(
                "Walls: 3 pcs, 15.50 m, 38.25 m², 7.650 m³",
                "Outer · Brick · 200 mm · outside: 2 pcs, 10.50 m, 25.00 m², 5.000 m³",
                "Block & glue · 100 mm · inside · openings not taken off: 1: 1 pcs, 5.00 m, 13.25 m², 2.650 m³",
                "Foundations: 1 pcs",
                "Pipes: 2 pcs, 4.50 m",
                "PP · ⌀12.5 mm · Sewer: 2 pcs, 4.50 m",
            ),
            lines.map { it.text },
        )
        assertEquals(listOf(true, false, false, true, true, false), lines.map { it.heading })
        // the pipes have no waste, the foundation has no numbers
        assertEquals(listOf("with 2.5 % waste: 39.21 m², 7.841 m³", "with 2.5 % waste: 25.62 m², 5.125 m³", "with 2.5 % waste: 13.58 m², 2.716 m³", null, null, null), lines.map { it.bought })
        assertEquals(listOf(Triple("wall", "Walls", 2.5), Triple("pipe", "Pipes", 0.0)), bill().waste)
        assertEquals(listOf(listOf("a", "b", "c"), listOf("a", "b"), listOf("c"), listOf("d"), listOf("e", "f"), listOf("e", "f")), lines.map { it.guids })
    }

    @Test
    fun theFormworkIsToldByWhatItIsOf() {
        val boards = JSONObject(
            """{"total":2,"count":0,"totals":{"formwork":{"count":19,"area":60.4}},
                "rows":[{"kind":"formwork","of":"beam","count":1,"area":10.4},{"kind":"formwork","of":"grade","count":18,"area":50.0}],
                "elements":[{"row":0,"guid":"a","name":"B1","area":10.4}]}""",
        )
        AppLanguage.remember(Locale("ru"))
        val bill = Takeoff(boards, Words("values-ru").say) { it }
        assertEquals(listOf("Опалубка: 19 шт., 60,40 м²", "Балки: 1 шт., 10,40 м²", "Фундаментные балки: 18 шт., 50,00 м²"), bill.lines().map { it.text })
        assertTrue("boards are not bought by the square metre", bill.waste.isEmpty() && bill.lines().all { it.bought == null })
        assertEquals(listOf("a"), bill.lines()[1].guids)
    }

    @Test
    fun theBillIsInTheLanguageOfTheApp() {
        assertEquals("Стены: 3 шт., 15,50 м, 38,25 м², 7,650 м³", bill("values-ru", Locale("ru")).lines()[0].text)
        assertEquals("с запасом 2,5 %: 39,21 м², 7,841 м³", bill("values-ru", Locale("ru")).lines()[0].bought)
        assertEquals("墙: 3 件, 15.50 米, 38.25 平方米, 7.650 立方米", bill("values-zh", Locale.CHINESE).lines()[0].text)
        assertEquals("Muros: 3 pzas, 15.50 m, 38.25 m², 7.650 m³", bill("values-es", Locale("es", "MX")).lines()[0].text)
    }

    /** The parts of the file, each read as XML. */
    private fun parts(sheets: List<Table.Sheet>, format: Table.Format = Table.Format.XLSX): Map<String, Element> {
        val bytes = ByteArrayOutputStream().also { format.write(sheets, it) }.toByteArray()
        val out = LinkedHashMap<String, Element>()
        ZipInputStream(bytes.inputStream()).use { zip ->
            while (true) {
                val e = zip.nextEntry ?: break
                if (e.name == "mimetype") continue
                out[e.name] = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(ByteArrayInputStream(zip.readBytes())).documentElement
            }
        }
        return out
    }

    private fun Element.all(tag: String): List<Element> = getElementsByTagName(tag).let { l -> List(l.length) { l.item(it) as Element } }

    private fun Element.cell(at: String): Element? = all("c").firstOrNull { it.getAttribute("r") == at }

    @Test
    fun theWorkbookHasNumbersAndSumsOfThem() {
        val parts = parts(bill().sheets("Bill of quantities", "house"))
        assertEquals(listOf("Bill of quantities", "To buy", "Elements"), parts.getValue("xl/workbook.xml").all("sheet").map { it.getAttribute("name") })
        val sheet = parts.getValue("xl/worksheets/sheet1.xml")
        val head = sheet.all("row")[2].all("t").map { it.textContent }
        // no roof and no room: no columns for them
        assertEquals(listOf("Name", "Material", "Size, mm", "Place, system", "Count, pcs", "Length, m", "Area, m²", "Area with openings, m²", "Volume, m³", "Note"), head)
        // the line of the walls is the sum of the two rows under it, whoever changes them
        val walls = sheet.cell("F4")!!
        assertEquals("SUM(F5:F6)", walls.all("f")[0].textContent)
        assertEquals("15.5", walls.all("v")[0].textContent)
        assertEquals("10.5", sheet.cell("F5")!!.all("v")[0].textContent)
        assertEquals("", sheet.cell("F5")!!.getAttribute("t"))
        assertEquals("Block & glue", sheet.cell("B6")!!.textContent)
        assertEquals("openings not taken off: 1", sheet.cell("J6")!!.textContent)
        assertEquals("SUM(E8:E8)", sheet.cell("E7")!!.all("f")[0].textContent)
        // every style that a cell names is there
        val styles = parts.getValue("xl/styles.xml").all("cellXfs")[0].all("xf").size
        val used = parts.filterKeys { "worksheets" in it }.values.flatMap { it.all("c") }.map { it.getAttribute("s").toInt() }
        assertTrue("$used of $styles", used.all { it in 0 until styles })
        // what has to be bought: the percent of the walls is typed once, the rest follows
        val buy = parts.getValue("xl/worksheets/sheet2.xml")
        assertEquals(listOf("Name", "Material", "Size, mm", "Waste, %", "Length, m", "Area, m²", "Volume, m³"), buy.all("row")[2].all("t").map { it.textContent })
        assertEquals("2.5", buy.cell("D4")!!.textContent)
        assertEquals("D4", buy.cell("D6")!!.all("f")[0].textContent)
        assertEquals("ROUND('Bill of quantities'!G6*(1+D6/100),3)", buy.cell("F6")!!.all("f")[0].textContent)
        assertEquals("13.581", buy.cell("F6")!!.all("v")[0].textContent)
        assertEquals("SUM(F5:F6)", buy.cell("F4")!!.all("f")[0].textContent)
        // the pipes stand under the walls: the foundation has nothing to buy it by, and its line is left out
        assertEquals("Pipes", buy.cell("A7")!!.textContent)
        assertEquals("ROUND('Bill of quantities'!F10*(1+D8/100),3)", buy.cell("E8")!!.all("f")[0].textContent)
        val list = parts.getValue("xl/worksheets/sheet3.xml")
        assertEquals(7, list.all("row").size)
        assertEquals("W<3>", list.cell("B4")!!.textContent)
        assertEquals("A1:J7", list.all("autoFilter")[0].getAttribute("ref"))
    }

    /** The open format has the same cells and the same formulas, said its own way. */
    @Test
    fun theOpenFormatHasTheSameTable() {
        val sheets = bill().sheets("Bill's quantities", "house")
        val bytes = ByteArrayOutputStream().also { Ods.write(sheets, it) }.toByteArray()
        // programs know the file by its first bytes: the kind of the file stands there, not packed
        assertEquals("mimetypeapplication/vnd.oasis.opendocument.spreadsheet", String(bytes, 30, 54, Charsets.US_ASCII))
        val parts = parts(sheets, Table.Format.ODS)
        assertEquals(setOf("META-INF/manifest.xml", "styles.xml", "settings.xml", "content.xml"), parts.keys)
        val content = parts.getValue("content.xml")
        val tables = content.all("table:table")
        assertEquals(listOf("Bill's quantities", "To buy", "Elements"), tables.map { it.getAttribute("table:name") })
        fun cell(sheet: Int, row: Int, column: Int) = tables[sheet].all("table:table-row")[row - 1].all("table:table-cell")[column]
        assertEquals("of:=SUM([.F5:.F6])", cell(0, 4, 5).getAttribute("table:formula"))
        assertEquals("15.5", cell(0, 4, 5).getAttribute("office:value"))
        assertEquals("15.50", cell(0, 4, 5).textContent)
        assertEquals("of:=ROUND([$'Bill''s quantities'.G6]*(1+[.D6]/100);3)", cell(1, 6, 5).getAttribute("table:formula"))
        assertEquals("Block & glue", cell(0, 6, 1).textContent)
        assertEquals("W<3>", cell(2, 4, 1).textContent)
        assertEquals("'Elements'.A1:'Elements'.J7", content.all("table:database-range")[0].getAttribute("table:target-range-address"))
        // every style that a cell, a row, a column or a style names is there
        val styles = (content.all("style:style") + content.all("number:number-style")).map { it.getAttribute("style:name") }.toSet()
        val used = listOf("table:table-cell", "table:table-row", "table:table-column").flatMap { content.all(it) }.map { it.getAttribute("table:style-name") } +
            content.all("style:style").map { it.getAttribute("style:data-style-name") }
        assertEquals(emptySet<String>(), used.filter { it.isNotEmpty() }.toSet() - styles)
    }

    @Test
    fun piecesAreBoughtWholeInTheTableToo() {
        AppLanguage.remember(Locale.ENGLISH)
        val doors = JSONObject(
            """{"totals":{"door":{"count":10,"waste":5,"count_with_waste":11}},"rows":[{"kind":"door","type":"D","count":10,"waste":5,"count_with_waste":11}],"elements":[]}""",
        )
        val bill = Takeoff(doors, Words("values").say) { it }
        assertEquals("with 5 % waste: 11 pcs", bill.lines()[0].bought)
        val sheets = bill.sheets("Bill", "house")
        assertEquals("ROUNDUP(ROUND('Bill'!E5*(1+D5/100),6),0)", parts(sheets).getValue("xl/worksheets/sheet2.xml").cell("E5")!!.all("f")[0].textContent)
        assertTrue(parts(sheets, Table.Format.ODS).getValue("content.xml").all("table:table-cell").any { it.getAttribute("table:formula") == "of:=ROUNDUP(ROUND([$'Bill'.E5]*(1+[.D5]/100);6);0)" })
    }

    @Test
    fun namesOfSheetsAreThoseThatAWorkbookTakes() {
        fun names(vararg n: String) = parts(n.map { Table.Sheet(it, listOf(5), listOf(listOf(Table.Text("\u0001a\uD800"))), 1) }).getValue("xl/workbook.xml").all("sheet").map { it.getAttribute("name") }
        assertEquals(listOf("a b", "Sheet2"), names("a/b", "?"))
        val long = names("x".repeat(40), "X".repeat(31))
        assertTrue(long.all { it.length <= 31 })
        assertFalse(long[0].equals(long[1], ignoreCase = true))
        assertEquals(listOf("A", "Z", "AA", "AZ", "BA"), listOf(0, 25, 26, 51, 52).map { Table.column(it) })
    }
}
