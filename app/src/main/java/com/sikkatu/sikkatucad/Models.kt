// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.cos
import kotlin.math.sin

data class Point2(
    val x: Double,
    val y: Double
)

data class DxfLayerInfo(
    val name: String,
    val colorIndex: Int? = null,
    val lineType: String? = null,
    val isOff: Boolean = false,
    val isFrozen: Boolean = false
)

sealed interface DxfEntity {
    val layer: String?
    /** Original DXF handle (uppercase hex, no 0x) or null; for INSERT
     * descendants this is "<insert>/<child>" per spec 5.1. */
    val handle: String? get() = null
    /** GUID from SKT XDATA or null. */
    val guid: String? get() = null
    /** The colour `0xRRGGBB` the entity is drawn with (by layer already resolved by the core), null when the scene gives none. */
    val color: Int? get() = null
    /** The linetype pattern in drawing units (positive dash, negative gap, zero dot), null for a solid line. */
    val dash: List<Double>? get() = null
}
data class DxfLine(
    val start: Point2,
    val end: Point2,
    override val layer: String?,
    override val handle: String? = null,
    override val guid: String? = null,
    /** Weight in 1/100 mm that the file gives the line (`lw` of the scene; the default 0.25 mm when absent). */
    val lineWeight: Int = LineWeights.DEFAULT,
    override val color: Int? = null,
    override val dash: List<Double>? = null
) : DxfEntity
data class DxfPolyline(
    val points: List<Point2>,
    val closed: Boolean,
    override val layer: String?,
    override val handle: String? = null,
    override val guid: String? = null,
    val lineWeight: Int = LineWeights.DEFAULT,
    /** Width of the polyline itself in drawing units (`gw` of the scene; 0 = none). */
    val geomWidth: Double = 0.0,
    override val color: Int? = null,
    override val dash: List<Double>? = null
) : DxfEntity
data class DxfCircle(
    val center: Point2,
    val radius: Double,
    override val layer: String?,
    override val handle: String? = null,
    override val guid: String? = null,
    val lineWeight: Int = LineWeights.DEFAULT,
    override val color: Int? = null,
    override val dash: List<Double>? = null
) : DxfEntity
data class DxfArc(
    val center: Point2,
    val radius: Double,
    val startAngle: Double,
    val endAngle: Double,
    override val layer: String?,
    override val handle: String? = null,
    override val guid: String? = null,
    val lineWeight: Int = LineWeights.DEFAULT,
    override val color: Int? = null,
    override val dash: List<Double>? = null
) : DxfEntity
data class DxfText(
    /** С22: the left end of the baseline of this row, the alignment of the file already applied by the core. */
    val position: Point2,
    val text: String,
    /** The height of a capital, in drawing units. */
    val height: Double,
    override val layer: String?,
    val rotationDegrees: Double = 0.0,
    val dxfType: String = "TEXT",
    override val handle: String? = null,
    override val guid: String? = null,
    override val color: Int? = null,
    /** С22: the width the core laid the row out with (`w` of the scene); null when the row is left on its baseline. */
    val width: Double? = null
) : DxfEntity
/** 3D point (scene coordinate, WCS, spec 5.3). */
data class Point3(val x: Double, val y: Double, val z: Double)
/** Scene POINT primitive (review item 20 / spec 5.3). */
data class DxfPoint(
    val position: Point3,
    override val layer: String?,
    override val handle: String? = null,
    override val guid: String? = null,
    override val color: Int? = null
) : DxfEntity
/** Scene FACE primitive (SOLID filled / 3DFACE / mesh faces; spec 5.3). */
data class DxfFace(
    val points: List<Point3>,
    val filled: Boolean,
    val invisibleMask: Int,
    override val layer: String?,
    override val handle: String? = null,
    override val guid: String? = null,
    override val color: Int? = null
) : DxfEntity

/** Scene FILL primitive (hatch regions, table cell fills): closed XY loops painted with the even-odd rule. */
data class DxfFill(
    val loops: List<List<Point2>>,
    override val layer: String?,
    override val handle: String? = null,
    override val guid: String? = null,
    override val color: Int? = null
) : DxfEntity

data class DxfDocument(
    val fileName: String,
    val entities: List<DxfEntity>,
    val units: String? = null,
    val declaredBounds: RectBounds? = null,
    val layerInfos: List<DxfLayerInfo> = emptyList(),
    val metadata: Map<String, String> = emptyMap(),
    /** H2: robust initial viewport from the Rust scene (`view_bounds`); null
     *  for ordinary drawings. Only the canvas fit uses it — `bounds` stays the
     *  honest extents shown in the info panel. */
    val viewBoundsOverride: RectBounds? = null
) {
    val bounds: RectBounds by lazy { declaredBounds ?: RectBounds.fromEntities(entities) }
    val viewBounds: RectBounds get() = viewBoundsOverride ?: bounds
    val entityBounds: RectBounds by lazy { RectBounds.fromEntities(entities) }
    val layers: List<String> by lazy {
        (layerInfos.map { it.name } + entities.mapNotNull { it.layer?.takeIf(String::isNotBlank) })
            .distinct()
            .sorted()
    }
    /** How many objects draw something on each layer: a block or a dimension is one, however many lines it is made of. */
    val entityCountByLayer: Map<String, Int> by lazy {
        entities.groupBy({ it.layer?.takeIf(String::isNotBlank) ?: "0" }, { it.handle?.substringBefore('/') })
            .mapValues { (_, handles) -> handles.count { it == null } + handles.filterNotNull().toSet().size }
    }
}

data class RectBounds(
    val minX: Double,
    val minY: Double,
    val maxX: Double,
    val maxY: Double
) {
    val width: Double get() = (maxX - minX).coerceAtLeast(1.0)
    val height: Double get() = (maxY - minY).coerceAtLeast(1.0)

    /** The two together. */
    fun with(other: RectBounds?): RectBounds =
        if (other == null) this else RectBounds(minOf(minX, other.minX), minOf(minY, other.minY), maxOf(maxX, other.maxX), maxOf(maxY, other.maxY))

    companion object {
        fun fromEntities(entities: List<DxfEntity>): RectBounds {
            val xs = mutableListOf<Double>()
            val ys = mutableListOf<Double>()
            entities.forEach { entity ->
                when (entity) {
                    is DxfLine -> {
                        xs += entity.start.x
                        xs += entity.end.x
                        ys += entity.start.y
                        ys += entity.end.y
                    }

                    is DxfPolyline -> {
                        entity.points.forEach {
                            xs += it.x
                            ys += it.y
                        }
                    }

                    is DxfCircle -> {
                        xs += entity.center.x - entity.radius
                        xs += entity.center.x + entity.radius
                        ys += entity.center.y - entity.radius
                        ys += entity.center.y + entity.radius
                    }

                    is DxfArc -> {
                        // its ends, and the four outermost points of its circle that it goes through
                        val sweep = (entity.endAngle - entity.startAngle).let { if (it <= 0.0) it + 360.0 else it }
                        val within = (0..3).map { it * 90.0 }.filter { (it - entity.startAngle).mod(360.0) <= sweep }
                        for (deg in within + entity.startAngle + entity.endAngle) {
                            xs += entity.center.x + entity.radius * cos(Math.toRadians(deg))
                            ys += entity.center.y + entity.radius * sin(Math.toRadians(deg))
                        }
                    }

                    is DxfText -> {
                        xs += entity.position.x
                        ys += entity.position.y
                    }
                    is DxfPoint -> {
                        xs += entity.position.x
                        ys += entity.position.y
                    }
                    is DxfFace -> {
                        entity.points.forEach {
                            xs += it.x
                            ys += it.y
                        }
                    }
                    is DxfFill -> {
                        entity.loops.forEach { loop ->
                            loop.forEach {
                                xs += it.x
                                ys += it.y
                            }
                        }
                    }
                }
            }
            if (xs.isEmpty() || ys.isEmpty()) {
                return RectBounds(0.0, 0.0, 100.0, 100.0)
            }
            return RectBounds(xs.min(), ys.min(), xs.max(), ys.max())
        }
    }
}

data class DwgPreview(
    val fileName: String,
    val versionCode: String,
    val readableVersion: String,
    val note: String
)

sealed interface ParsedCadFile {
    /** Live Rust bridge session of a file opened through `SceneLoader` (block D); null for a document built in the
     *  app and for a DWG that the bridge refused. */
    val sessionId: Long?

    data class Dxf(val document: DxfDocument, override val sessionId: Long? = null) : ParsedCadFile
    data class Dwg(
        val preview: DwgPreview,
        val document: DxfDocument? = null,
        override val sessionId: Long? = null
    ) : ParsedCadFile
}


