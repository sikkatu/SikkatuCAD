// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import com.sikkatu.sikkatucad.PropertyText.Row
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PropertyTextTest {

    private val labels = PropertyText.Labels(
        identity = "Identity", attributes = "Attributes", cls = "Class", guid = "GlobalId", name = "Name",
        storey = "Storey", container = "Container", type = "Type", handle = "Handle", noValue = "-", rowsSuffix = "rows",
    )

    /** A real reply of `get` for a wall of the FZK-Haus (cadtool, trimmed to 2 + 3 properties and 4 quantities). */
    private val wall = """{"attributes":[{"name":"GlobalId","type":"IfcGloballyUniqueId","value":"2XPyKWY018sA1ygZKgQPtU"},{"name":"OwnerHistory","type":"IfcOwnerHistory","value":"#12"},{"name":"Name","type":"IfcLabel","value":"Wand-Int-ERDG-4"},{"name":"Description","type":"IfcText","value":null},{"name":"ObjectType","type":"IfcLabel","value":null},{"name":"ObjectPlacement","type":"IfcObjectPlacement","value":"#14983"},{"name":"Representation","type":"IfcProductRepresentation","value":"#15037"},{"name":"Tag","type":"IfcIdentifier","value":"BC6F0F70-6195-495E-A2-FC-239713029DB1"},{"name":"PredefinedType","type":"IfcWallTypeEnum","value":null}],"class":"IfcWallStandardCase","container":{"class":"IfcBuildingStorey","guid":"2eyxpyOx95m90jmsXLOuR0","id":479,"name":"Erdgeschoss"},"guid":"2XPyKWY018sA1ygZKgQPtU","id":15042,"name":"Wand-Int-ERDG-4","openings":[],"property_sets":[{"id":15087,"name":"AC_Pset_Name","properties":[{"id":15086,"kind":"single","name":"Name","value":{"measure":"IFCLABEL","value":"Wand-Int-ERDG-4"}}],"source":"occurrence"},{"id":15124,"name":"ArchiCADProperties","properties":[{"id":15093,"kind":"single","name":"Komplette Element-ID","value":{"measure":"IFCLABEL","value":"Wand-Int-ERDG-4"}},{"id":15094,"kind":"single","name":"Kompakte Element-ID","value":{"measure":"IFCLABEL","value":"Wand-Int-ERDG-4"}},{"id":15095,"kind":"single","name":"Name des Sachmerkmal-Objekts","value":{"measure":"IFCLABEL","value":""}}],"source":"occurrence"}],"quantity_sets":[{"id":15229,"method":"ARCHICAD BIM Quantities","name":"ArchiCADQuantities","quantities":[{"formula":null,"id":15174,"kind":"length","name":"Höhenangabe zum Projekt-Nullpunkt","value":0.0},{"formula":null,"id":15175,"kind":"length","name":"Höhe zu Geschoss","value":0.0},{"formula":null,"id":15176,"kind":"length","name":"Höhe","value":2.5},{"formula":null,"id":15177,"kind":"area","name":"Oberflächenbereich","value":10.125}],"source":"occurrence"}],"storey":{"class":"IfcBuildingStorey","guid":"2eyxpyOx95m90jmsXLOuR0","id":479,"name":"Erdgeschoss"},"type":{"class":"IfcWallType","guid":"2AEMyYvIjlsz7LRzqYHy64","id":15234,"name":"Leichtbeton 102890359 240"}}"""

    private fun items(p: PropertyText.Panel) = p.rows.filterIsInstance<Row.Item>().associate { it.name to it.value }

    private fun sections(p: PropertyText.Panel) = p.rows.filterIsInstance<Row.Section>().map { it.title }

    @Test
    fun aRealWallBecomesIdentityAttributesAndSets() {
        val p = PropertyText.fromIfc(JSONObject(wall), labels)
        assertEquals("Wand-Int-ERDG-4", p.title)
        assertEquals("IfcWallStandardCase", p.subtitle)
        val it = items(p)
        assertEquals("IfcWallStandardCase", it["Class"])
        assertEquals("2XPyKWY018sA1ygZKgQPtU", it["GlobalId"])
        assertEquals("Erdgeschoss (IfcBuildingStorey)", it["Storey"])
        assertEquals("Leichtbeton 102890359 240 (IfcWallType)", it["Type"])
        assertEquals("BC6F0F70-6195-495E-A2-FC-239713029DB1", it["Tag"])
        assertEquals(listOf("Identity", "ArchiCADQuantities"), sections(p).filter { s -> s == "Identity" || s == "ArchiCADQuantities" })
        assertTrue(sections(p).contains("AC_Pset_Name"))
        assertEquals("2.5", it["H\u00f6he"])
        assertEquals("10.125", it["Oberfl\u00e4chenbereich"])
    }

    @Test
    fun jsonNullsNeverShowAsTheWordNull() {
        val p = PropertyText.fromIfc(JSONObject(wall), labels)
        for (r in p.rows) if (r is Row.Item) assertFalse("${r.name} = ${r.value}", r.value == "null")
        // Description, ObjectType and PredefinedType are null in this file: no rows for them
        assertNull(items(p)["Description"])
        assertNull(items(p)["ObjectType"])
    }

    @Test
    fun numbersAreShortAndPlain() {
        assertEquals("2.5", PropertyText.number(2.5))
        assertEquals("0.0396675", PropertyText.number(0.0396675))
        assertEquals("12345.6", PropertyText.number(12345.6))
        assertEquals("12345.7", PropertyText.number(12345.67))
        assertEquals("123457", PropertyText.number(123456.7))
        assertEquals("0", PropertyText.number(0.0))
        assertEquals("10000000000", PropertyText.number(1e10))
        assertEquals("0.0000001", PropertyText.number(1e-7))
        assertEquals("-3.2", PropertyText.number(-3.2))
        assertEquals("NaN", PropertyText.number(Double.NaN))
    }

    @Test
    fun everyKindOfPropertyHasARow() {
        val json = """{"class":"IfcPump","guid":"g","name":null,"property_sets":[{"name":"Pset_X","source":"type","properties":[
          {"kind":"single","name":"S","value":{"value":true,"measure":"IFCBOOLEAN"}},
          {"kind":"single","name":"N","value":null},
          {"kind":"single","name":"R","value":{"value":0.5,"measure":"IFCREAL"}},
          {"kind":"enumerated","name":"E","values":[{"value":"A","measure":"IFCLABEL"},{"value":"B","measure":"IFCLABEL"}]},
          {"kind":"list","name":"L","values":[]},
          {"kind":"bounded","name":"B","upper":{"value":10,"measure":"IFCINTEGER"},"lower":null,"set_point":{"value":5,"measure":"IFCINTEGER"}},
          {"kind":"table","name":"T","defining":[],"defined":[{"value":1},{"value":2}]},
          {"kind":"reference","name":"Ref","usage":null,"reference":4711},
          {"kind":"complex","name":"C","usage":null,"properties":[{"kind":"single","name":"In","value":{"value":"x","measure":null}}]},
          {"kind":"unsupported","name":"U","type":"IfcFoo"}
        ]}],"quantity_sets":[{"name":"Q","source":"occurrence","quantities":[
          {"kind":"length","name":"Len","value":3.0},{"kind":"area","name":"Gone","value":null,"unresolved":"X"},
          {"kind":"complex","name":"CQ","quantities":[{"kind":"volume","name":"V","value":1.25}]},{"kind":"unsupported","type":"IfcBar"}
        ]}]}"""
        val p = PropertyText.fromIfc(JSONObject(json), labels)
        assertEquals("IfcPump", p.title)
        assertEquals("", p.subtitle)
        val it = items(p)
        assertEquals("true", it["S"])
        assertEquals("-", it["N"])
        assertEquals("0.5", it["R"])
        assertEquals("A, B", it["E"])
        assertEquals("-", it["L"])
        assertEquals("\u2026 \u2026 10  = 5", it["B"])
        assertEquals("2 rows", it["T"])
        assertEquals("\u2192 #4711", it["Ref"])
        assertEquals("x", it["C / In"])
        assertEquals("(IfcFoo)", it["U"])
        assertEquals("3", it["Len"])
        assertEquals("-", it["Gone"])
        assertEquals("1.25", it["CQ / V"])
        assertTrue(sections(p).contains("Pset_X \u00b7 type"))
        assertTrue(sections(p).contains("Q"))
    }

    @Test
    fun anEmptyReplyStillGivesAPanel() {
        val p = PropertyText.fromIfc(JSONObject("{}"), labels)
        assertEquals("?", p.title)
        assertEquals(listOf(Row.Section("Identity")), p.rows)
    }

    @Test
    fun aDrawingEntityShowsItsHandle() {
        val p = PropertyText.fromHandle("2F3", labels)
        assertEquals("2F3", p.title)
        assertEquals("2F3", items(p)["Handle"])
        assertNotNull(p.rows.firstOrNull())
    }

    private fun item(p: PropertyText.Panel, name: String) = p.rows.filterIsInstance<Row.Item>().first { it.name == name }

    @Test
    fun rowsThatATapChangesSayWhatTheyChange() {
        val p = PropertyText.fromIfc(JSONObject(wall), labels)
        // the identity row "Name" comes before the property "Name" of AC_Pset_Name
        assertEquals(PropertyText.Edit.Attr("Name", "IfcLabel", "Wand-Int-ERDG-4"), item(p, "Name").edit)
        assertEquals(
            PropertyText.Edit.Attr("Tag", "IfcIdentifier", "BC6F0F70-6195-495E-A2-FC-239713029DB1"),
            item(p, "Tag").edit,
        )
        assertNull(item(p, "Class").edit)
        assertNull(item(p, "GlobalId").edit)
        assertNull(item(p, "Storey").edit)
        assertEquals(
            PropertyText.Edit.Prop("ArchiCADProperties", "Kompakte Element-ID", "IFCLABEL", "Wand-Int-ERDG-4", fromType = false, quantity = false),
            item(p, "Kompakte Element-ID").edit,
        )
        // a quantity is written back with the measure of its kind
        assertEquals(
            PropertyText.Edit.Prop("ArchiCADQuantities", "H\u00f6he", "IFCLENGTHMEASURE", "2.5", fromType = false, quantity = true),
            item(p, "H\u00f6he").edit,
        )
        assertEquals("0", item(p, "H\u00f6henangabe zum Projekt-Nullpunkt").edit?.current)
        // a property can be added to a property set of the element's own, not to a quantity set or the identity
        val sets = p.rows.filterIsInstance<Row.Section>().associate { it.title to it.pset }
        assertEquals("AC_Pset_Name", sets["AC_Pset_Name"])
        assertNull(sets["ArchiCADQuantities"])
        assertNull(sets["Identity"])
    }

    @Test
    fun onlySingleValuesOfASetAreTypedIn() {
        val json = """{"class":"IfcPump","guid":"g","name":null,"property_sets":[{"name":"Pset_X","source":"occurrence","properties":[
          {"kind":"single","name":"S","value":{"value":true,"measure":"IFCBOOLEAN"}},
          {"kind":"single","name":"N","value":null},
          {"kind":"single","name":"A","value":{"value":[1,2,3],"measure":"IFCCOMPOUNDPLANEANGLEMEASURE"}},
          {"kind":"enumerated","name":"E","values":[{"value":"A","measure":"IFCLABEL"}]},
          {"kind":"complex","name":"C","usage":null,"properties":[{"kind":"single","name":"In","value":{"value":"x","measure":"IFCLABEL"}}]}
        ]},{"name":"Type_T","source":{"type_id":7},"properties":[
          {"kind":"single","name":"W","value":{"value":0.123456789012345,"measure":"IFCPOSITIVELENGTHMEASURE"}}
        ]}],"quantity_sets":[{"name":"Q","source":"occurrence","quantities":[
          {"kind":"area","name":"Gone","value":null,"unresolved":"X"},
          {"kind":"complex","name":"CQ","quantities":[{"kind":"volume","name":"V","value":1.25}]}
        ]}]}"""
        val p = PropertyText.fromIfc(JSONObject(json), labels)
        // an element with no name still has the row, empty, to type a name in
        assertEquals("-", item(p, "Name").value)
        assertEquals(PropertyText.Edit.Attr("Name", "IfcLabel", ""), item(p, "Name").edit)
        assertEquals(PropertyText.Edit.Prop("Pset_X", "S", "IFCBOOLEAN", "true", fromType = false, quantity = false), item(p, "S").edit)
        assertEquals(PropertyText.Edit.Prop("Pset_X", "N", null, "", fromType = false, quantity = false), item(p, "N").edit)
        assertNull("a list of angles is not typed in", item(p, "A").edit)
        assertNull(item(p, "E").edit)
        assertNull(item(p, "C / In").edit)
        assertNull(item(p, "Gone").edit)
        assertNull(item(p, "CQ / V").edit)
        // a set of the type: the title says so, a value goes to the element, no "+" on the set
        assertTrue(p.rows.contains(Row.Section("Type_T \u00b7 Type", null)))
        val w = item(p, "W")
        assertEquals("0.123457", w.value)
        assertEquals(PropertyText.Edit.Prop("Type_T", "W", "IFCPOSITIVELENGTHMEASURE", "0.123456789012", fromType = true, quantity = false), w.edit)
        // "Pset_X" is a standard name: a new property comes from the definition of the set ("+" opens it)
        assertEquals(Row.Section("Pset_X", "Pset_X"), p.rows.filterIsInstance<Row.Section>().first { it.title == "Pset_X" })
    }

    @Test
    fun aStandardSetTakesNewPropertiesAndOverridesOfItsType() {
        val json = """{"class":"IfcWall","guid":"g","name":"W","property_sets":[
          {"name":"Pset_WallCommon","source":"occurrence","properties":[{"kind":"single","name":"IsExternal","value":{"value":true,"measure":"IFCBOOLEAN"}}]},
          {"name":"PSet_Revit_Other","source":"occurrence","properties":[{"kind":"single","name":"Mark","value":{"value":"A1","measure":"IFCLABEL"}}]},
          {"name":"Pset_ConcreteElementGeneral","source":{"type_id":5},"properties":[{"kind":"single","name":"StrengthClass","value":{"value":"C25","measure":"IFCLABEL"}}]},
          {"name":"Custom","source":{"type_id":5},"properties":[{"kind":"single","name":"Note","value":{"value":"n","measure":"IFCLABEL"}}]}
        ],"quantity_sets":[{"name":"Qto_WallBaseQuantities","source":"occurrence","quantities":[{"kind":"length","name":"Length","value":5.0}]}]}"""
        val p = PropertyText.fromIfc(JSONObject(json), labels)
        // a value the element has in a standard set of its own: changed (and removed) from the panel
        assertNotNull(item(p, "IsExternal").edit)
        assertNotNull(item(p, "Mark").edit)
        assertEquals(PropertyText.Edit.Prop("Qto_WallBaseQuantities", "Length", "IFCLENGTHMEASURE", "5", fromType = false, quantity = true), item(p, "Length").edit)
        // a value of the type's standard set goes to a set of the element's own: a pencil, as for a set of another name
        assertNotNull(item(p, "StrengthClass").edit)
        assertNotNull(item(p, "Note").edit)
        // "+" on standard sets, quantity sets too: the new value comes from the definition of the set
        val sets = p.rows.filterIsInstance<Row.Section>().associate { it.title to it.pset }
        assertEquals("Pset_WallCommon", sets["Pset_WallCommon"])
        assertEquals("Qto_WallBaseQuantities", sets["Qto_WallBaseQuantities"])
        assertTrue(PropertyText.standardSet("qto_x") && !PropertyText.standardSet("ArchiCADProperties") && !PropertyText.standardSet(null))
    }

    @Test
    fun theBoxOfAValueFollowsItsType() {
        assertEquals(PropertyText.Input.TEXT, PropertyText.inputOf(null))
        assertEquals(PropertyText.Input.TEXT, PropertyText.inputOf("IfcLabel"))
        assertEquals(PropertyText.Input.TEXT, PropertyText.inputOf("IfcWallTypeEnum"))
        assertEquals(PropertyText.Input.TEXT, PropertyText.inputOf("IFCDESCRIPTIVEMEASURE"))
        assertEquals(PropertyText.Input.NUMBER, PropertyText.inputOf("IFCLENGTHMEASURE"))
        assertEquals(PropertyText.Input.NUMBER, PropertyText.inputOf("IfcReal"))
        assertEquals(PropertyText.Input.INTEGER, PropertyText.inputOf("IFCPOSITIVEINTEGER"))
        assertEquals(PropertyText.Input.FLAG, PropertyText.inputOf("IFCLOGICAL"))
        assertNull(PropertyText.inputOf("IFCCOMPLEXNUMBER"))

        assertEquals(2.5, PropertyText.valueOf(PropertyText.Input.NUMBER, " 2,5 "))
        assertNull(PropertyText.valueOf(PropertyText.Input.NUMBER, "abc"))
        assertEquals(12L, PropertyText.valueOf(PropertyText.Input.INTEGER, "12"))
        assertNull(PropertyText.valueOf(PropertyText.Input.INTEGER, "1.5"))
        assertEquals(true, PropertyText.valueOf(PropertyText.Input.FLAG, "Да"))
        assertEquals(false, PropertyText.valueOf(PropertyText.Input.FLAG, "false"))
        assertNull(PropertyText.valueOf(PropertyText.Input.FLAG, "maybe"))
        assertEquals(" as typed ", PropertyText.valueOf(PropertyText.Input.TEXT, " as typed "))
        assertEquals("IFCMASSMEASURE", PropertyText.quantityMeasure("weight"))
        assertNull(PropertyText.quantityMeasure("other"))
    }

    private fun withSkt(locked: String?): JSONObject {
        val props = if (locked == null) "[]" else """[{"id":1,"kind":"single","name":"id","value":{"measure":"IFCIDENTIFIER","value":"W-1"}},{"id":2,"kind":"single","name":"locked","value":{"measure":"IFCBOOLEAN","value":$locked}}]"""
        return JSONObject("""{"property_sets":[{"id":9,"name":"SKT_Element","source":"occurrence","properties":$props}]}""")
    }

    @Test
    fun aLockedElementOfTheProjectIsKnown() {
        assertTrue(PropertyText.isLocked(withSkt("true")))
        assertTrue(PropertyText.isLocked(withSkt("\"TRUE\"")))
        assertFalse(PropertyText.isLocked(withSkt("false")))
        assertFalse(PropertyText.isLocked(withSkt(null)))
        // a set of another name does not count, and an element with no sets is not locked
        assertFalse(PropertyText.isLocked(JSONObject("""{"property_sets":[{"name":"Other","properties":[{"name":"locked","kind":"single","value":{"value":true}}]}]}""")))
        assertFalse(PropertyText.isLocked(JSONObject(wall)))
    }
}
