// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import org.json.JSONArray
import org.json.JSONObject

/**
 * How the model on the screen looks, apart from the camera: what is hidden, what the elements are coloured by, the free
 * cut. All of it is only on the screen; the model and its file stay as they are. Pure Kotlin, unit-tested on the JVM.
 */
data class Look(
    /** Keys of [LookGroups]: what stands on these storeys and what is of these kinds is not shown. */
    val storeys: Set<String> = emptySet(),
    val kinds: Set<String> = emptySet(),
    /** Single elements that are not shown, by GlobalId. */
    val elements: Set<String> = emptySet(),
    /** `color_by` with what belongs to it, as the core takes it; null: the usual colours. */
    val paint: String? = null,
    /** The row of the legend that alone keeps its colour. */
    val only: Int? = null,
    val rest: Rest = Rest.PALE,
    /** The number is written on the elements. */
    val numbers: Boolean = false,
    /** The free cut, told in the world. */
    val cut: CutPlane? = null,
    /** The axes of the building are shown; null: on the plan of a storey only. */
    val axes: Boolean? = null,
    /** Bars that belong together, by GlobalId: only they keep their colours for a while; null: all do. */
    val among: Set<String>? = null,
) {
    /** What becomes of the elements that the colours say nothing about. */
    enum class Rest { PALE, HIDDEN, SHOWN }

    val hides: Boolean get() = storeys.isNotEmpty() || kinds.isNotEmpty() || elements.isNotEmpty()

    /** Everything as it was before the person changed anything. */
    val isPlain: Boolean get() = !hides && paint == null && cut == null

    fun shown(): Look = copy(storeys = emptySet(), kinds = emptySet(), elements = emptySet())

    /** The bars are looked at, the concrete is only a shadow. */
    val bars: Boolean get() = paint?.contains("\"$BARS") == true

    fun painted(by: JSONObject?): Look = copy(paint = by?.toString(), only = null, among = null, numbers = numbers && by != null, rest = Rest.PALE)

    fun encode(): String = JSONObject()
        .put("storeys", JSONArray(storeys)).put("kinds", JSONArray(kinds))
        // Android takes only so much from a screen that goes; more than this was never hidden one by one
        .put("elements", JSONArray(if (elements.size <= MOST_KEPT) elements else emptySet<String>()))
        .put("paint", paint.takeIf { it == null || it.length <= MOST_KEPT * 30 }).put("only", only).put("rest", rest.name)
        .put("numbers", numbers).put("cut", cut?.encode()).put("axes", axes).toString()

    companion object {
        private const val MOST_KEPT = 5000

        /** What `color_by` begins with when it is about reinforcement. */
        const val BARS = "rebar:"

        fun decode(text: String?): Look = runCatching {
            val o = JSONObject(text ?: return Look())
            fun set(key: String) = o.optJSONArray(key)?.let { a -> (0 until a.length()).map { a.getString(it) }.toSet() }.orEmpty()
            fun text(key: String) = if (o.isNull(key)) null else o.getString(key)
            Look(
                set("storeys"), set("kinds"), set("elements"), text("paint"), if (o.isNull("only")) null else o.getInt("only"),
                Rest.valueOf(o.optString("rest", Rest.PALE.name)), o.optBoolean("numbers"), text("cut")?.let(CutPlane::decode),
                if (o.isNull("axes")) null else o.getBoolean("axes"),
            )
        }.getOrDefault(Look())
    }
}

/** What the elements are switched on and off by together (`groups` of `mesh_buffers`); an element has the place id - 1. */
class LookGroups(
    /** The kinds are layers of a drawing. */
    val layers: Boolean,
    val storeys: List<Row>,
    val kinds: List<Row>,
    private val storeyOf: IntArray,
    private val kindOf: IntArray,
) {
    /** [name] of a storey or a layer, or the kind of the bill of quantities; [cls] the class behind the kind "other". */
    class Row(val key: String, val name: String, val cls: String?, val elevation: Double?, val count: Int)

    fun storey(id: Int): Row? = storeys.getOrNull(storeyOf.getOrElse(id - 1) { -1 })

    fun kind(id: Int): Row? = kinds.getOrNull(kindOf.getOrElse(id - 1) { -1 })

    /** Every other storey is hidden; when it is so already, all are shown again. */
    fun onlyStorey(look: Look, key: String): Look = look.copy(storeys = only(storeys, look.storeys, key))

    fun onlyKind(look: Look, key: String): Look = look.copy(kinds = only(kinds, look.kinds, key))

    private fun only(rows: List<Row>, hidden: Set<String>, key: String): Set<String> {
        val others = rows.map { it.key }.filter { it != key }.toSet()
        return if (hidden == others) emptySet() else others
    }

    companion object {
        /** Elements that stand on no storey (the ground) are a row of their own, when there are any. */
        const val NOWHERE = "-"

        /** [shown]: the elements that the mesh has (rooms and voids have a place in the lists and nothing on the screen). */
        fun parse(o: JSONObject?, shown: Set<Int>): LookGroups? {
            o ?: return null
            fun places(key: String): IntArray {
                val a = o.optJSONArray(key) ?: JSONArray()
                return IntArray(a.length()) { if (a.isNull(it)) -1 else a.getInt(it) }
            }
            fun rows(key: String, of: IntArray, row: (JSONObject) -> Triple<String, String, String?>): List<Row> {
                val a = o.optJSONArray(key) ?: JSONArray()
                val count = IntArray(a.length())
                for (id in shown) of.getOrElse(id - 1) { -1 }.let { if (it in count.indices) count[it]++ }
                return List(a.length()) { i ->
                    val r = a.getJSONObject(i)
                    val (k, name, cls) = row(r)
                    Row(k, name, cls, if (r.isNull("elevation")) null else r.getDouble("elevation"), count[i])
                }
            }
            var storeyOf = places("storey")
            val kindOf = places("kind")
            var storeys = rows("storeys", storeyOf) { Triple(it.optString("guid"), if (it.isNull("name")) "" else it.optString("name"), null) }
            val nowhere = shown.count { storeyOf.getOrElse(it - 1) { -1 } < 0 }
            if (storeys.isNotEmpty() && nowhere > 0) {
                val last = storeys.size
                storeyOf = IntArray(storeyOf.size) { if (storeyOf[it] < 0) last else storeyOf[it] }
                storeys = storeys + Row(NOWHERE, "", null, null, nowhere)
            }
            val kinds = rows("kinds", kindOf) {
                val cls = if (it.isNull("class")) null else it.optString("class")
                Triple(it.optString("kind") + cls?.let { c -> ":$c" }.orEmpty(), it.optString("kind"), cls)
            }
            return LookGroups(o.optString("by") == "layer", storeys, kinds, storeyOf, kindOf)
        }
    }
}

/** The colours of the elements by something (`paint`); an element has the place id - 1. */
class LookPaint(
    val legend: List<Row>,
    /** What the numbers are; null: the colours stand for names. */
    val scale: Scale?,
    private val rgb: IntArray,
    private val row: IntArray,
    private val number: DoubleArray?,
    /** What the request itself hides (0), makes a shadow (1) and shows (2); null: it says nothing of that. */
    val shown: IntArray? = null,
) {
    /** A step of a scale ([from], [to]: null without an end) or a name; [none]: what has no value, [other]: all the rarer names. */
    class Row(val rgb: Int, val label: String, val from: Double?, val to: Double?, val none: Boolean, val other: Boolean)

    class Scale(
        val title: String, val unit: String, val count: Int, val min: Double, val max: Double, val sum: Double, val mean: Double,
        val limit: Double?, val over: Int, val breaks: List<Double>, val largest: String,
    )

    /** Whether the colours stand for something, or are only other colours (those of the file). */
    val meant: Boolean get() = legend.isNotEmpty()

    fun rgb(id: Int): Int = rgb.getOrElse(id - 1) { 0 }

    /** The row of the legend; null when the element has no value. */
    fun rowOf(id: Int): Int? = row.getOrElse(id - 1) { -1 }.takeIf { it >= 0 }

    fun numberOf(id: Int): Double? = number?.getOrNull(id - 1)?.takeIf { !it.isNaN() }

    companion object {
        /** Null when the answer is none, or is of another state of the model than the mesh with [ids]. */
        fun parse(o: JSONObject?, ids: List<String>): LookPaint? {
            o ?: return null
            val own = o.optJSONArray("ids") ?: return null
            if (own.length() != ids.size || ids.indices.any { own.optString(it) != ids[it] }) return null
            fun ints(key: String) = o.getJSONArray(key).let { a -> IntArray(a.length()) { if (a.isNull(it)) -1 else a.getInt(it) } }
            fun number(r: JSONObject, key: String) = if (r.isNull(key)) null else r.getDouble(key)
            val legend = o.getJSONArray("legend").let { a -> List(a.length()) { a.getJSONObject(it) } }.map {
                Row(
                    it.getString("color").removePrefix("#").toInt(16), it.getString("label"), number(it, "from"), number(it, "to"),
                    it.optBoolean("none"), it.optBoolean("other"),
                )
            }
            val scale = o.optJSONObject("scale")?.takeIf { it.optInt("count") > 0 }?.let { s ->
                val breaks = s.optJSONArray("breaks") ?: JSONArray()
                Scale(
                    s.optString("title"), s.optString("unit"), s.getInt("count"), s.getDouble("min"), s.getDouble("max"), s.getDouble("sum"),
                    s.getDouble("mean"), number(s, "limit"), s.optInt("over"), List(breaks.length()) { breaks.getDouble(it) }, s.optString("largest"),
                )
            }
            val number = o.optJSONArray("number")?.let { a -> DoubleArray(a.length()) { if (a.isNull(it)) Double.NaN else a.getDouble(it) } }
            return LookPaint(legend, scale, ints("rgb"), ints("row"), number, if (o.has("shown")) ints("shown") else null)
        }
    }
}

/**
 * What every element of a mesh looks like at the moment, as the view draws it: four bytes for each image id, the colour
 * and a sign ([OWN], [HIDDEN], [PALE], [PAINTED]). `asked`: what the request for the colours itself hides and makes a
 * shadow (`shown` of `paint`); null: only [look] says it.
 */
class LookTable(mesh: MeshModel, val groups: LookGroups?, val look: Look, val paint: LookPaint?, asked: IntArray? = null) {

    /** Rows of [WIDTH] elements, the image id counts from 0. */
    val rows: Int = ((mesh.elements.maxOfOrNull { it.id } ?: 0) / WIDTH) + 1
    val bytes = ByteArray(rows * WIDTH * 4)

    /** Elements that the person hid, or that are hidden because they have no value. */
    val hidden: Int

    /** Some elements are only a shadow. */
    val shadows: Boolean

    /** The bars are looked at. */
    val bars: Boolean get() = look.bars && paint != null

    /** How many of the shown elements belong to each row of the legend. */
    val counts: IntArray = IntArray(paint?.legend?.size ?: 0)

    /** The box of what is shown, of the shadows only when there is nothing else; null: nothing is shown, or all is. */
    val box: Pair<FloatArray, FloatArray>?

    init {
        var gone = 0
        var faint = 0
        val lo = FloatArray(3) { Float.POSITIVE_INFINITY }
        val hi = FloatArray(3) { Float.NEGATIVE_INFINITY }
        val paleLo = lo.copyOf()
        val paleHi = hi.copyOf()
        val none = paint?.legend?.indexOfFirst { it.none } ?: -1
        for (e in mesh.elements) {
            val off = groups?.storey(e.id)?.key in look.storeys || groups?.kind(e.id)?.key in look.kinds || mesh.guidOf(e.id) in look.elements
            val row = paint?.rowOf(e.id)
            if (!off && paint != null) (row ?: none).let { if (it in counts.indices) counts[it]++ }
            val sign = when {
                off || asked?.getOrNull(e.id - 1) == 0 -> HIDDEN
                look.among != null && mesh.guidOf(e.id) !in look.among -> PALE
                asked?.getOrNull(e.id - 1) == 1 -> PALE
                paint == null -> OWN
                !paint.meant -> PAINTED
                row == null && look.only == null -> when (look.rest) {
                    Look.Rest.PALE -> PALE
                    Look.Rest.HIDDEN -> HIDDEN
                    Look.Rest.SHOWN -> PAINTED
                }
                look.only != null && row != look.only -> if (look.rest == Look.Rest.HIDDEN) HIDDEN else PALE
                else -> PAINTED
            }
            val at = e.id * 4
            if (sign == PAINTED && paint != null) {
                val c = paint.rgb(e.id)
                bytes[at] = (c shr 16).toByte()
                bytes[at + 1] = (c shr 8).toByte()
                bytes[at + 2] = c.toByte()
            }
            bytes[at + 3] = sign.toByte()
            when (sign) {
                HIDDEN -> gone++
                PALE -> {
                    faint++
                    widen(paleLo, paleHi, e)
                }
                else -> widen(lo, hi, e)
            }
        }
        hidden = gone
        shadows = faint > 0
        box = if (gone + faint == 0) null else listOf(lo to hi, paleLo to paleHi).firstOrNull { (a, b) -> a[0] <= b[0] }
    }

    private fun widen(lo: FloatArray, hi: FloatArray, e: MeshElement) {
        for (k in 0..2) {
            if (e.lo[k] < lo[k]) lo[k] = e.lo[k]
            if (e.hi[k] > hi[k]) hi[k] = e.hi[k]
        }
    }

    fun signOf(id: Int): Int = bytes.getOrElse(id * 4 + 3) { 0 }.toInt() and 0xFF

    /** Whether a finger finds the element: it is there, and more than a shadow. */
    fun touches(id: Int): Boolean = signOf(id) !in HIDDEN..PALE

    /** Whether it is on the screen at all, be it as a shadow. */
    fun shows(id: Int): Boolean = signOf(id) != HIDDEN

    companion object {
        const val WIDTH = 1024
        const val OWN = 0
        const val HIDDEN = 1
        const val PALE = 2
        const val PAINTED = 255
    }
}
