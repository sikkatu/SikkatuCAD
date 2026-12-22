// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.hypot

/**
 * A sheet of plans that Sikkatu asks the person about: the variants of one run side by side, the storeys of each one
 * under another. It is a drawing like any other and says what it is with its texts, in the language of the project, so it
 * is read by the names that are the same in every one: the run (`plan-` and 12 digits), the variants (`c1`, `c2` ...),
 * the layers of the titles and of the names of rooms, and by which text stands where. Plain Kotlin, no Android.
 */
class PlanSheet(val run: String, val variants: List<Variant>) {

    /** [head]: its heading as the sheet has it ("Variant c1"); [area]: all that is under it. */
    class Variant internal constructor(val id: String, val head: DxfText, val area: RectBounds, internal val storeys: List<Caption>, internal val rooms: List<Caption>) {
        val title: String get() = head.text
    }

    /** A text of the sheet and where it is. */
    internal class Caption(val text: String, val at: Point2, val storey: Int? = null)

    /** Where a remark belongs: the variant, its storey, and the room whose name is the nearest. */
    data class Place(val variant: String, val storey: Int?, val near: String?)

    fun placeOf(p: Point2): Place {
        // the columns stand side by side: the last one that begins left of the point, the first one for what is before it
        val v = variants.lastOrNull { it.area.minX <= p.x } ?: variants.first()
        val storey = v.storeys.filter { it.at.y >= p.y }.minByOrNull { it.at.y } ?: v.storeys.firstOrNull()
        val near = v.rooms.filter { storey == null || it.storey == storey.storey }.minByOrNull { hypot(it.at.x - p.x, it.at.y - p.y) }
        return Place(v.id, storey?.storey, near?.text)
    }

    companion object {
        private val RUN = Regex("""\bplan-[0-9a-f]{12}\b""")
        private val VARIANT = Regex("""(?<![\p{L}\p{N}_-])c([1-9])(?![\p{L}\p{N}_-])""")
        private val NUMBER = Regex("""\d+""")
        private const val TITLES = "TITLE"
        private const val ROOMS = "ROOM"

        /** The sheet that [doc] is; null for every other drawing. */
        fun of(doc: DxfDocument): PlanSheet? {
            val titles = doc.entities.filterIsInstance<DxfText>().filter { it.layer.equals(TITLES, ignoreCase = true) }
            val run = titles.firstNotNullOfOrNull { RUN.find(it.text)?.value } ?: return null
            // the variants are named in the texts under them too: the headings are the largest texts with a name
            val named = titles.mapNotNull { t -> VARIANT.find(t.text)?.let { it.value to t } }
            val large = named.maxOfOrNull { it.second.height } ?: return null
            val heads = named.filter { it.second.height > large * 0.95 }.distinctBy { it.first }.sortedBy { it.second.position.x }
            val names = doc.entities.filterIsInstance<DxfText>().filter { it.layer.equals(ROOMS, ignoreCase = true) }
                .groupBy { it.handle?.substringBefore('/') ?: it }.values.map { rows -> rows.maxByOrNull { it.position.y }!! }
            val whole = doc.entityBounds
            val variants = heads.mapIndexed { i, (id, head) ->
                val left = if (i == 0) minOf(whole.minX, head.position.x) else head.position.x
                val right = heads.getOrNull(i + 1)?.second?.position?.x ?: whole.maxX
                fun here(t: DxfText) = t.position.x >= left - 1 && (i == heads.lastIndex || t.position.x < right - 1)
                val rooms = names.filter { here(it) && it.position.y < head.position.y }
                val storeys = storeysOf(titles.filter { here(it) && it.position.y < head.position.y && it.height < head.height * 0.99 }, rooms)
                val low = lowest(doc, left, right, rooms, storeys, whole)
                Variant(
                    id, head, RectBounds(left, low, right, head.position.y + head.height), storeys,
                    rooms.map { r -> Caption(r.text, middle(r), storeys.filter { it.at.y >= r.position.y }.minByOrNull { it.at.y }?.storey) },
                )
            }
            return if (variants.isEmpty()) null else PlanSheet(run, variants)
        }

        /** The captions of the storeys: of the texts larger than the explanations, those that have rooms under them. */
        private fun storeysOf(texts: List<DxfText>, rooms: List<DxfText>): List<Caption> {
            val small = texts.minOfOrNull { it.height } ?: return emptyList()
            val large = texts.filter { it.height > small * 1.2 }.sortedByDescending { it.position.y }
            return large.filterIndexed { i, t ->
                val below = large.getOrNull(i + 1)?.position?.y ?: Double.NEGATIVE_INFINITY
                rooms.any { it.position.y < t.position.y && it.position.y > below }
            }.mapIndexed { i, t -> Caption(t.text, t.position, NUMBER.find(t.text)?.value?.toIntOrNull() ?: (i + 1)) }
        }

        private fun middle(t: DxfText) = Point2(t.position.x + DrawingText.frameWidth(t.text, t.height, t.width) / 2, t.position.y + t.height / 2)

        /** How far down the plans of a column go: the walls under its last storey, without the notes that follow them. */
        private fun lowest(doc: DxfDocument, left: Double, right: Double, rooms: List<DxfText>, storeys: List<Caption>, whole: RectBounds): Double {
            val last = rooms.minOfOrNull { it.position.y } ?: return whole.minY
            val top = storeys.minOfOrNull { it.at.y } ?: return whole.minY
            val walls = doc.entities.asSequence().filterIsInstance<DxfPolyline>()
                .flatMap { it.points.asSequence() }.filter { it.x in left..right && it.y < top }.minOfOrNull { it.y }
            // the axes and their marks go a little beyond the walls
            return minOf(last, walls ?: last) - abs(top - (walls ?: last)) * 0.2
        }
    }
}
