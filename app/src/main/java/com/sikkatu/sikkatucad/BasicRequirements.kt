// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

/**
 * A file of requirements (IDS 1.0) for somebody who has got none: what a model of a house needs for a bill of materials,
 * for openings and for the thermal reckoning. The names of the requirements are in the language of the app. It can be saved
 * and sent to a designer: any program that checks by IDS takes it.
 */
object BasicRequirements {

    private const val VERSIONS = "IFC2X3 IFC4 IFC4X3_ADD2"

    fun text(say: Say): String {
        val specs = listOf(
            spec(say.word(R.string.ids_b_material), listOf("IFCWALL", "IFCWALLSTANDARDCASE", "IFCSLAB", "IFCROOF"), "<ids:material/>"),
            spec(say.word(R.string.ids_b_size), listOf("IFCDOOR", "IFCWINDOW"), attribute("OverallWidth") + attribute("OverallHeight")),
            spec(say.word(R.string.ids_b_rooms), listOf("IFCSPACE"), attribute("Name") + attribute("LongName")),
            spec(
                say.word(R.string.ids_b_storey),
                listOf("IFCWALL", "IFCWALLSTANDARDCASE", "IFCSLAB", "IFCCOLUMN", "IFCBEAM", "IFCDOOR", "IFCWINDOW"),
                "<ids:partOf>${entity(listOf("IFCBUILDINGSTOREY"))}</ids:partOf>",
            ),
            spec(say.word(R.string.ids_b_external), listOf("IFCWALL", "IFCWALLSTANDARDCASE"), property("Pset_WallCommon", "IsExternal", "IFCBOOLEAN")),
            spec(say.word(R.string.ids_b_bearing), listOf("IFCWALL", "IFCWALLSTANDARDCASE"), property("Pset_WallCommon", "LoadBearing", "IFCBOOLEAN")),
            spec(say.word(R.string.ids_b_u_window), listOf("IFCWINDOW"), property("Pset_WindowCommon", "ThermalTransmittance", "IFCTHERMALTRANSMITTANCEMEASURE")),
            spec(
                say.word(R.string.ids_b_system),
                listOf("IFCPIPESEGMENT", "IFCDUCTSEGMENT", "IFCCABLECARRIERSEGMENT"),
                "<ids:partOf relation=\"IFCRELASSIGNSTOGROUP\">${entity(listOf("IFCSYSTEM", "IFCDISTRIBUTIONSYSTEM", "IFCDISTRIBUTIONCIRCUIT", "IFCBUILTSYSTEM"))}</ids:partOf>",
            ),
        )
        return """<?xml version="1.0" encoding="UTF-8"?>
<ids:ids xmlns:ids="http://standards.buildingsmart.org/IDS" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://standards.buildingsmart.org/IDS http://standards.buildingsmart.org/IDS/1.0/ids.xsd">
<ids:info><ids:title>${xml(say.word(R.string.ids_basic))}</ids:title></ids:info>
<ids:specifications>
${specs.joinToString("\n")}
</ids:specifications>
</ids:ids>
"""
    }

    /** It is about the elements of [classes] where the model has any: a model of the pipes alone has no walls to blame. */
    private fun spec(name: String, classes: List<String>, requirements: String): String =
        "<ids:specification name=\"${xml(name)}\" ifcVersion=\"$VERSIONS\"><ids:applicability minOccurs=\"0\" maxOccurs=\"unbounded\">${entity(classes)}</ids:applicability>" +
            "<ids:requirements>$requirements</ids:requirements></ids:specification>"

    private fun entity(classes: List<String>): String {
        val names = if (classes.size == 1) simple(classes[0]) else classes.joinToString("", "<xs:restriction base=\"xs:string\">", "</xs:restriction>") { "<xs:enumeration value=\"$it\"/>" }
        return "<ids:entity><ids:name>$names</ids:name></ids:entity>"
    }

    private fun simple(text: String) = "<ids:simpleValue>$text</ids:simpleValue>"

    private fun attribute(name: String) = "<ids:attribute><ids:name>${simple(name)}</ids:name></ids:attribute>"

    private fun property(set: String, name: String, type: String) =
        "<ids:property dataType=\"$type\"><ids:propertySet>${simple(set)}</ids:propertySet><ids:baseName>${simple(name)}</ids:baseName></ids:property>"

    private fun xml(text: String) = text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")
}
