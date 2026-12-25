// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Two versions in one picture: what was added is green, what was changed is amber where it is now, what was removed and
 * the old place of what was changed are red (dashed lines in a drawing, a translucent body in a model), and all the rest
 * steps back. Plain Kotlin, unit-tested on the JVM.
 */
object VersionPicture {

    const val ADDED = 0x3FD07A
    const val REMOVED = 0xFF5A52
    const val CHANGED = 0xFFB62E
    private const val REST = 0x5C6B80

    /** Which version is looked at. */
    enum class Look { BOTH, WAS, NOW }

    fun colorOf(kind: VersionChanges.Kind): Int = when (kind) {
        VersionChanges.Kind.ADDED -> ADDED
        VersionChanges.Kind.REMOVED -> REMOVED
        VersionChanges.Kind.CHANGED -> CHANGED
    }

    /** The colour of each object of the newer version and of the older one, by its number there. */
    private class Colors(things: List<VersionChanges.Thing>, both: Boolean) {
        val now = HashMap<String, Int>()
        val was = HashMap<String, Int>()

        init {
            for (t in things) {
                if (t.kind != VersionChanges.Kind.REMOVED) now[t.key] = colorOf(t.kind)
                // one that only has another name or layer stands where it stood: one picture of it is enough
                if (t.kind == VersionChanges.Kind.REMOVED || t.kind == VersionChanges.Kind.CHANGED && (t.body || !both)) was[t.was] = if (both) REMOVED else colorOf(t.kind)
            }
        }
    }

    // ---- a drawing

    fun drawing(old: DxfDocument, new: DxfDocument, things: List<VersionChanges.Thing>, look: Look): DxfDocument {
        val colors = Colors(things, look == Look.BOTH)
        fun top(e: DxfEntity): String = e.handle.orEmpty().substringBefore('/')
        val base = if (look == Look.WAS) old else new
        val own = if (look == Look.WAS) colors.was else colors.now
        val (marked, rest) = base.entities.partition { top(it) in own }
        val step = new.entityBounds.with(old.entityBounds).let { maxOf(it.width, it.height) } / DASHES
        val gone = if (look == Look.BOTH) old.entities.filter { top(it) in colors.was }.map { painted(it, REMOVED, listOf(step, -step * 0.6)) } else emptyList()
        // the last drawn lies on top
        val all = rest.map { painted(it, REST, it.dash) } + gone + marked.map { painted(it, own.getValue(top(it)), it.dash) }
        val seen = if (look == Look.BOTH) base.viewBounds.with(old.viewBounds) else base.viewBounds
        return DxfDocument(base.fileName, all, base.units, viewBoundsOverride = seen, layerInfos = base.layerInfos).prepared()
    }

    /** How many dashes the longer side of a drawing takes. */
    private const val DASHES = 150

    private fun painted(e: DxfEntity, color: Int, dash: List<Double>?): DxfEntity = when (e) {
        is DxfLine -> e.copy(color = color, dash = dash)
        is DxfPolyline -> e.copy(color = color, dash = dash)
        is DxfCircle -> e.copy(color = color, dash = dash)
        is DxfArc -> e.copy(color = color, dash = dash)
        is DxfText -> e.copy(color = color)
        is DxfPoint -> e.copy(color = color)
        is DxfFace -> e.copy(color = color)
        // a mask of one version would hide what the other has there: its outline tells of it
        is DxfFill -> if (e.mask) DxfPolyline(e.loops.firstOrNull().orEmpty(), true, e.layer, e.handle, e.guid, color = color) else e.copy(color = color)
        is DxfPicture -> DxfPolyline(e.edge, true, e.layer, e.handle, e.guid, color = color)
    }

    // ---- a model

    /** The reply of `mesh_buffers`: the blob and what the numbers of its elements stand for. */
    class Meshes(val bytes: ByteArray, val ids: List<String>)

    /** [old] may be null for [Look.NOW], [new] for [Look.WAS]. */
    fun model(old: Meshes?, new: Meshes?, things: List<VersionChanges.Thing>, look: Look): MeshModel {
        val colors = Colors(things, look == Look.BOTH)
        // a changed room would hide the house: it is told in words, and nobody would build it
        val rooms = things.filter { it.room }.flatMapTo(HashSet()) { listOf(it.key, it.was) }
        fun paint(of: Map<String, Int>, alone: Boolean): (String) -> FloatArray? = { id ->
            val c = of[id]
            when {
                id in rooms -> null
                c != null -> rgba(c, if (alone) OLD_BODY else 1f)
                alone -> null
                else -> rgba(REST, FAINT)
            }
        }
        val parts = listOfNotNull(
            new?.takeIf { look != Look.WAS }?.let { it to paint(colors.now, false) },
            old?.takeIf { look != Look.NOW }?.let { it to paint(colors.was, look == Look.BOTH) },
        )
        return MeshModel.parse(joined(parts), parts.flatMap { it.first.ids })
    }

    /** One model or two in one picture: the elements of [marks] in their colours, all the rest steps back. */
    fun marked(models: List<Meshes>, marks: Map<String, Int>): MeshModel {
        val paint = { id: String -> marks[id]?.let { rgba(it, 1f) } ?: rgba(REST, FAINT) }
        return MeshModel.parse(joined(models.map { it to paint }), models.flatMap { it.ids })
    }

    /** How much is seen of the old body of a changed element, and of what did not change. */
    private const val OLD_BODY = 0.42f
    private const val FAINT = 0.14f

    private fun rgba(c: Int, a: Float) = floatArrayOf((c shr 16 and 0xFF) / 255f, (c shr 8 and 0xFF) / 255f, (c and 0xFF) / 255f, a)

    /**
     * Blobs of the format SKMB as one, in the world of the first: the numbers of the elements of each go on after those of
     * the one before it. The colour of an element is what its painter says; without one it is left out.
     */
    private fun joined(parts: List<Pair<Meshes, (String) -> FloatArray?>>): ByteArray {
        class In(val b: ByteBuffer, val ne: Int, val nv: Int, val ni: Int, val nl: Int, val c: DoubleArray)
        val all = parts.map { (m, _) ->
            require(m.bytes.size >= MeshModel.HEADER) { "bad_skmb: ${m.bytes.size} bytes is shorter than the header" }
            val b = ByteBuffer.wrap(m.bytes).order(ByteOrder.LITTLE_ENDIAN)
            In(b, b.getInt(8), b.getInt(12), b.getInt(16), b.getInt(20), DoubleArray(3) { b.getDouble(24 + it * 8) })
        }
        val sizes = longArrayOf(all.sumOf { it.ne.toLong() }, all.sumOf { it.nv.toLong() }, all.sumOf { it.ni.toLong() }, all.sumOf { it.nl.toLong() })
        val total = MeshModel.HEADER + sizes[0] * MeshModel.RECORD + sizes[1] * 12 + sizes[2] * 4 + sizes[3] * 12
        require(total <= MeshModel.MAX_BYTES) { "bad_skmb: buffer too large ($total bytes)" }
        val out = ByteBuffer.allocate(total.toInt()).order(ByteOrder.LITTLE_ENDIAN)
        out.put(all.first().b.array(), 0, MeshModel.HEADER)
        for ((i, n) in sizes.withIndex()) out.putInt(8 + i * 4, n.toInt())
        var (id, v, x, l) = listOf(0, 0, 0, 0)
        val centre = all.first().c
        for ((k, p) in all.withIndex()) {
            val (meshes, paint) = parts[k]
            for (r in 0 until p.ne) {
                val from = MeshModel.HEADER + r * MeshModel.RECORD
                val to = out.position()
                out.put(p.b.array(), from, MeshModel.RECORD)
                val own = p.b.getInt(from)
                out.putInt(to, own + id)
                out.putInt(to + 4, p.b.getInt(from + 4) + v)
                out.putInt(to + 12, p.b.getInt(from + 12) + x)
                out.putInt(to + 20, p.b.getInt(from + 20) + l)
                val color = paint(meshes.ids.getOrNull(own).orEmpty())
                if (color == null) {
                    for (at in intArrayOf(8, 16, 24)) out.putInt(to + at, 0)
                } else {
                    color.forEachIndexed { i, c -> out.putFloat(to + 32 + i * 4, c) }
                }
                for (i in 0..2) out.putFloat(to + 96 + i * 4, (p.b.getFloat(from + 96 + i * 4) + (p.c[i] - centre[i])).toFloat())
            }
            id += meshes.ids.size
            v += p.nv
            x += p.ni
            l += p.nl
        }
        // the three buffers behind the records, each as one
        fun section(size: (In) -> Int, start: (In) -> Int) = all.forEach { out.put(it.b.array(), start(it), size(it)) }
        val pos = { p: In -> MeshModel.HEADER + p.ne * MeshModel.RECORD }
        section({ it.nv * 12 }) { pos(it) }
        section({ it.ni * 4 }) { pos(it) + it.nv * 12 }
        section({ it.nl * 12 }) { pos(it) + it.nv * 12 + it.ni * 4 }
        return out.array()
    }
}
