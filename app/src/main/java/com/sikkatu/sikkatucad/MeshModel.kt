// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.nio.ByteBuffer
import java.nio.ByteOrder

/** One drawable element of the model (one product of an IFC file, one 3D entity of a drawing). */
class MeshElement(
    /** Image id: index into [MeshModel.ids]; the value the id pass of the GL view writes. Never 0. */
    val id: Int,
    /** bit 0: closed solid, bit 1: winding is inward after placement (already repaired in the index buffer). */
    val flags: Int,
    /** Colour as the Rust `view` paints it; alpha = opacity. */
    val rgba: FloatArray,
    val triangleCount: Int,
    val lineVertexCount: Int,
    /** Bounding box in centre-relative coordinates. */
    val lo: FloatArray,
    val hi: FloatArray,
) {
    val closed: Boolean get() = flags and FLAG_CLOSED != 0

    /** Its vertices are rings of so many points round the axes of reinforcing bars; 0: any other body. */
    val sides: Int get() = (flags shr 8) and 0xFF
    val transparent: Boolean get() = rgba[3] < OPAQUE_ALPHA

    companion object {
        const val FLAG_CLOSED = 1
        const val FLAG_FLIPPED = 2
        const val OPAQUE_ALPHA = 0.999f
    }
}

/** A run of the index buffer that must be drawn back to front (a translucent element). */
class TransparentRange(val element: MeshElement, val firstIndex: Int, val indexCount: Int)

/**
 * The geometry of `mesh_buffers` (format SKMB v1, see `view.rs` in the Rust core), converted for the
 * GL view: vertices are already placed in the world (relative to [centre]), triangles of mirrored
 * elements are re-wound, so that `gl_FrontFacing` means "the outside of the surface" for every element,
 * and all opaque elements form one contiguous index range, drawn with a single call.
 *
 * Vertex layout (stride [STRIDE] bytes, little-endian):
 *   0  float x, y, z
 *  12  uint  id | (closed ? 0x80000000 : 0)
 *  16  ubyte r, g, b, a   (normalised)
 *  20  ubyte nx, ny, nz   (0..255 for -1..1) away from the axis of a bar; ubyte its radius in steps of [RADIUS_STEP], 0 = no bar.
 *      The view makes a bar that is thinner than a pixel as thick as one, so that it does not fall apart into dots.
 *
 * Pure Kotlin, no Android classes: unit-tested on the JVM.
 */
class MeshModel private constructor(
    val centre: DoubleArray,
    val ids: List<String>,
    val elements: List<MeshElement>,
    val vertexCount: Int,
    val lineVertexCount: Int,
    val vertexData: ByteBuffer,
    val indexData: ByteBuffer,
    val indexCount: Int,
    val lineData: ByteBuffer,
    val opaqueIndexCount: Int,
    val transparent: List<TransparentRange>,
    val lo: FloatArray,
    val hi: FloatArray,
    /**
     * The box "Fit" frames. Equal to [lo]..[hi] for a compact model; when a few far-away points would shrink
     * the rest to a speck (a drawing with stray entities millions of units away) it is the box of the bulk of
     * the points, see [robustBox]. Centre-relative, like [lo] and [hi].
     */
    val fitLo: FloatArray,
    val fitHi: FloatArray,
    /** True when [fitLo]..[fitHi] is smaller than [lo]..[hi]: some geometry is left out of the start view. */
    val hasOutliers: Boolean,
    /** Triangles dropped because an index pointed outside its element (should stay 0). */
    val droppedTriangles: Int,
) {
    val triangleCount: Int get() = indexCount / 3

    /** Some of the elements are reinforcing bars. */
    val hasBars: Boolean = elements.any { it.sides > 0 }
    val isEmpty: Boolean get() = elements.isEmpty()

    private val byId: Map<Int, MeshElement> = elements.associateBy { it.id }

    fun element(id: Int): MeshElement? = byId[id]

    /** GlobalId (IFC) or handle (drawing) of the element with image id [id]; null for the background. */
    fun guidOf(id: Int): String? = ids.getOrNull(id)?.takeIf { it.isNotEmpty() }

    /** Image id of the element with this GlobalId (IFC) or handle (drawing); null when the model has none. */
    fun idOf(guid: String): Int? = ids.indexOf(guid).takeIf { it > 0 }

    /** Rough world-space size of the model, for the status line. */
    fun extent(): FloatArray = floatArrayOf(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2])

    /** Model bounding box in world coordinates (centre added back). */
    fun worldLo(): DoubleArray = DoubleArray(3) { centre[it] + lo[it] }

    fun worldHi(): DoubleArray = DoubleArray(3) { centre[it] + hi[it] }

    companion object {
        const val STRIDE = 24

        /** Metres; the thickest bars have a radius of 25 mm. */
        const val RADIUS_STEP = 0.00025f
        const val HEADER = 48
        const val RECORD = 112
        const val ID_CLOSED_BIT = Int.MIN_VALUE

        /** Largest buffer the viewer accepts (a guard against corrupt data, not a product limit). */
        const val MAX_BYTES = 1L shl 30

        /** Share of the points ignored on each side of each axis when looking for the bulk of the model. */
        const val OUTLIER_CUT = 0.02

        /** The bulk box grows by this share of its longest side on every side. */
        const val OUTLIER_MARGIN = 0.10

        /** The bulk box replaces the full one only when the full diagonal is more than this many times longer. */
        const val OUTLIER_RATIO = 8.0

        private const val OUTLIER_SAMPLES = 200_000
        private const val OUTLIER_MIN_POINTS = 20

        /**
         * Box of the bulk of the model, or null when the model is compact (the common case: every IFC file and
         * drawing tried so far has a full diagonal within 1.3 times of the bulk one). Looks at the vertices of
         * the triangles and of the lines (at most [OUTLIER_SAMPLES] of them, evenly spread), drops the
         * outermost [OUTLIER_CUT] on both sides of every axis, adds [OUTLIER_MARGIN] and clips to [lo]..[hi].
         * Returns `[lo, hi]` of the bulk box.
         */
        internal fun robustBox(
            vertexData: ByteBuffer, nv: Int, lineData: ByteBuffer, nl: Int, lo: FloatArray, hi: FloatArray,
        ): Array<FloatArray>? {
            val total = nv.toLong() + nl
            if (total < OUTLIER_MIN_POINTS) return null
            val step = ((total + OUTLIER_SAMPLES - 1) / OUTLIER_SAMPLES).toInt().coerceAtLeast(1)
            val capacity = ((nv + step - 1) / step) + ((nl + step - 1) / step)
            val xs = FloatArray(capacity)
            val ys = FloatArray(capacity)
            val zs = FloatArray(capacity)
            var n = 0
            for (src in 0..1) {
                val buf = if (src == 0) vertexData else lineData
                val count = if (src == 0) nv else nl
                var v = 0
                while (v < count) {
                    val o = v * STRIDE
                    xs[n] = buf.getFloat(o)
                    ys[n] = buf.getFloat(o + 4)
                    zs[n] = buf.getFloat(o + 8)
                    n++
                    v += step
                }
            }
            java.util.Arrays.sort(xs, 0, n)
            java.util.Arrays.sort(ys, 0, n)
            java.util.Arrays.sort(zs, 0, n)
            val cut = (n * OUTLIER_CUT).toInt()
            val plo = floatArrayOf(xs[cut], ys[cut], zs[cut])
            val phi = floatArrayOf(xs[n - 1 - cut], ys[n - 1 - cut], zs[n - 1 - cut])
            val span = maxOf(phi[0] - plo[0], phi[1] - plo[1], phi[2] - plo[2])
            val margin = (OUTLIER_MARGIN * span).toFloat()
            val rlo = FloatArray(3) { maxOf(plo[it] - margin, lo[it]) }
            val rhi = FloatArray(3) { minOf(phi[it] + margin, hi[it]) }
            fun diag(a: FloatArray, b: FloatArray): Double {
                var s = 0.0
                for (k in 0..2) s += (b[k] - a[k]).toDouble() * (b[k] - a[k]).toDouble()
                return Math.sqrt(s)
            }
            val full = diag(lo, hi)
            return if (full > OUTLIER_RATIO * diag(rlo, rhi)) arrayOf(rlo, rhi) else null
        }

        /** Parses an SKMB blob. [ids] is the `ids` array of the JSON reply of the same request. */
        fun parse(bytes: ByteArray, ids: List<String>): MeshModel {
            require(bytes.size >= HEADER) { "bad_skmb: ${bytes.size} bytes is shorter than the header" }
            require(bytes.size <= MAX_BYTES) { "bad_skmb: buffer too large (${bytes.size} bytes)" }
            val src = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
            require(src.get(0) == 'S'.code.toByte() && src.get(1) == 'K'.code.toByte() &&
                src.get(2) == 'M'.code.toByte() && src.get(3) == 'B'.code.toByte()) { "bad_skmb: wrong magic" }
            val version = src.getInt(4)
            require(version == 1) { "bad_skmb: unsupported version $version" }
            val ne = src.getInt(8)
            val nv = src.getInt(12)
            val ni = src.getInt(16)
            val nl = src.getInt(20)
            require(ne >= 0 && nv >= 0 && ni >= 0 && nl >= 0) { "bad_skmb: negative count" }
            val centre = doubleArrayOf(src.getDouble(24), src.getDouble(32), src.getDouble(40))
            val posAt = HEADER.toLong() + ne.toLong() * RECORD
            val idxAt = posAt + nv.toLong() * 12
            val linAt = idxAt + ni.toLong() * 4
            val end = linAt + nl.toLong() * 12
            require(end <= bytes.size) { "bad_skmb: truncated ($end bytes expected, ${bytes.size} received)" }

            class Rec(
                val id: Int, val firstV: Int, val vCount: Int, val firstI: Int, val iCount: Int,
                val firstL: Int, val lCount: Int, val flags: Int, val rgba: FloatArray, val m: FloatArray,
            )

            val recs = ArrayList<Rec>(ne)
            for (k in 0 until ne) {
                val o = HEADER + k * RECORD
                val rgba = FloatArray(4) { src.getFloat(o + 32 + it * 4) }
                val m = FloatArray(16) { src.getFloat(o + 48 + it * 4) }
                val r = Rec(
                    src.getInt(o), src.getInt(o + 4), src.getInt(o + 8), src.getInt(o + 12), src.getInt(o + 16),
                    src.getInt(o + 20), src.getInt(o + 24), src.getInt(o + 28), rgba, m,
                )
                require(r.firstV >= 0 && r.vCount >= 0 && r.firstV.toLong() + r.vCount <= nv) { "bad_skmb: element $k vertex range" }
                require(r.firstI >= 0 && r.iCount >= 0 && r.firstI.toLong() + r.iCount <= ni) { "bad_skmb: element $k index range" }
                require(r.firstL >= 0 && r.lCount >= 0 && r.firstL.toLong() + r.lCount <= nl) { "bad_skmb: element $k line range" }
                require(r.id > 0) { "bad_skmb: element $k has id ${r.id}" }
                recs.add(r)
            }

            // Opaque elements first, translucent ones after them (stable order inside each group).
            val order = recs.filter { it.rgba[3] >= MeshElement.OPAQUE_ALPHA } + recs.filter { it.rgba[3] < MeshElement.OPAQUE_ALPHA }

            val vertexData = ByteBuffer.allocateDirect(nv * STRIDE).order(ByteOrder.LITTLE_ENDIAN)
            val indexData = ByteBuffer.allocateDirect(ni * 4).order(ByteOrder.LITTLE_ENDIAN)
            val lineData = ByteBuffer.allocateDirect(nl * STRIDE).order(ByteOrder.LITTLE_ENDIAN)

            val elements = ArrayList<MeshElement>(ne)
            val transparent = ArrayList<TransparentRange>()
            val lo = floatArrayOf(Float.POSITIVE_INFINITY, Float.POSITIVE_INFINITY, Float.POSITIVE_INFINITY)
            val hi = floatArrayOf(Float.NEGATIVE_INFINITY, Float.NEGATIVE_INFINITY, Float.NEGATIVE_INFINITY)
            var outV = 0
            var outI = 0
            var outL = 0
            var opaqueIndexCount = -1
            var dropped = 0

            for (r in order) {
                val translucent = r.rgba[3] < MeshElement.OPAQUE_ALPHA
                if (translucent && opaqueIndexCount < 0) opaqueIndexCount = outI
                val closed = r.flags and MeshElement.FLAG_CLOSED != 0
                val flipped = r.flags and MeshElement.FLAG_FLIPPED != 0
                val idWord = r.id or (if (closed) ID_CLOSED_BIT else 0)
                val c = IntArray(4) { (r.rgba[it].coerceIn(0f, 1f) * 255f + 0.5f).toInt() }
                val elo = floatArrayOf(Float.POSITIVE_INFINITY, Float.POSITIVE_INFINITY, Float.POSITIVE_INFINITY)
                val ehi = floatArrayOf(Float.NEGATIVE_INFINITY, Float.NEGATIVE_INFINITY, Float.NEGATIVE_INFINITY)
                val m = r.m

                fun put(buf: ByteBuffer, at: Int, x: Float, y: Float, z: Float) {
                    val o = at * STRIDE
                    buf.putFloat(o, x); buf.putFloat(o + 4, y); buf.putFloat(o + 8, z)
                    buf.putInt(o + 12, idWord)
                    buf.put(o + 16, c[0].toByte()); buf.put(o + 17, c[1].toByte())
                    buf.put(o + 18, c[2].toByte()); buf.put(o + 19, c[3].toByte())
                }

                // placed vertices
                for (v in 0 until r.vCount) {
                    val p = (posAt + (r.firstV + v).toLong() * 12).toInt()
                    val x = src.getFloat(p)
                    val y = src.getFloat(p + 4)
                    val z = src.getFloat(p + 8)
                    val wx = m[0] * x + m[4] * y + m[8] * z + m[12]
                    val wy = m[1] * x + m[5] * y + m[9] * z + m[13]
                    val wz = m[2] * x + m[6] * y + m[10] * z + m[14]
                    put(vertexData, outV + v, wx, wy, wz)
                    if (wx < elo[0]) elo[0] = wx
                    if (wy < elo[1]) elo[1] = wy
                    if (wz < elo[2]) elo[2] = wz
                    if (wx > ehi[0]) ehi[0] = wx
                    if (wy > ehi[1]) ehi[1] = wy
                    if (wz > ehi[2]) ehi[2] = wz
                }

                // bars: every ring of vertices has its middle on the axis
                val sides = (r.flags shr 8) and 0xFF
                if (sides > 2) {
                    var ring = 0
                    while (ring + sides <= r.vCount) {
                        val c3 = FloatArray(3)
                        for (v in 0 until sides) for (k in 0..2) c3[k] += vertexData.getFloat((outV + ring + v) * STRIDE + k * 4) / sides
                        for (v in 0 until sides) {
                            val o = (outV + ring + v) * STRIDE
                            val d = FloatArray(3) { vertexData.getFloat(o + it * 4) - c3[it] }
                            val len = Math.sqrt((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).toDouble()).toFloat()
                            if (len > 0f) for (k in 0..2) vertexData.put(o + 20 + k, Math.round((d[k] / len * 0.5f + 0.5f) * 255f).toByte())
                            vertexData.put(o + 23, Math.round(len / RADIUS_STEP).coerceIn(1, 255).toByte())
                        }
                        ring += sides
                    }
                }

                // triangles: local -> global indices, mirrored elements re-wound
                val firstIndexOfElement = outI
                var tris = 0
                var t = 0
                while (t + 2 < r.iCount) {
                    val ip = (idxAt + (r.firstI + t).toLong() * 4).toInt()
                    val a = src.getInt(ip)
                    val b = src.getInt(ip + 4)
                    val d = src.getInt(ip + 8)
                    t += 3
                    if (a < 0 || b < 0 || d < 0 || a >= r.vCount || b >= r.vCount || d >= r.vCount) {
                        dropped++
                        continue
                    }
                    indexData.putInt(outI * 4, outV + a)
                    indexData.putInt((outI + 1) * 4, outV + (if (flipped) d else b))
                    indexData.putInt((outI + 2) * 4, outV + (if (flipped) b else d))
                    outI += 3
                    tris++
                }

                // line segments (pairs of vertices); an odd tail is ignored
                val lineVerts = r.lCount - (r.lCount % 2)
                for (v in 0 until lineVerts) {
                    val p = (linAt + (r.firstL + v).toLong() * 12).toInt()
                    val x = src.getFloat(p)
                    val y = src.getFloat(p + 4)
                    val z = src.getFloat(p + 8)
                    val wx = m[0] * x + m[4] * y + m[8] * z + m[12]
                    val wy = m[1] * x + m[5] * y + m[9] * z + m[13]
                    val wz = m[2] * x + m[6] * y + m[10] * z + m[14]
                    put(lineData, outL + v, wx, wy, wz)
                    if (wx < elo[0]) elo[0] = wx
                    if (wy < elo[1]) elo[1] = wy
                    if (wz < elo[2]) elo[2] = wz
                    if (wx > ehi[0]) ehi[0] = wx
                    if (wy > ehi[1]) ehi[1] = wy
                    if (wz > ehi[2]) ehi[2] = wz
                }

                if (tris == 0 && lineVerts == 0) {
                    // nothing to draw: keep the slot out of the model
                    outV += r.vCount
                    continue
                }
                val e = MeshElement(r.id, r.flags, r.rgba, tris, lineVerts, elo, ehi)
                elements.add(e)
                if (translucent && tris > 0) transparent.add(TransparentRange(e, firstIndexOfElement, outI - firstIndexOfElement))
                for (k in 0..2) {
                    if (elo[k] < lo[k]) lo[k] = elo[k]
                    if (ehi[k] > hi[k]) hi[k] = ehi[k]
                }
                outV += r.vCount
                outL += lineVerts
            }
            if (opaqueIndexCount < 0) opaqueIndexCount = outI
            if (elements.isEmpty()) {
                for (k in 0..2) { lo[k] = 0f; hi[k] = 0f }
            }
            vertexData.position(0).limit(nv * STRIDE)
            indexData.position(0).limit(outI * 4)
            lineData.position(0).limit(outL * STRIDE)
            val fit = if (elements.isEmpty()) null else robustBox(vertexData, nv, lineData, outL, lo, hi)
            return MeshModel(
                centre, ids, elements, nv, outL, vertexData, indexData, outI, lineData,
                opaqueIndexCount, transparent, lo, hi,
                fit?.get(0) ?: lo.copyOf(), fit?.get(1) ?: hi.copyOf(), fit != null, dropped,
            )
        }
    }
}
