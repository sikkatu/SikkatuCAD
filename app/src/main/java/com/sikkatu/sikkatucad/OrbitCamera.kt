// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.math.tan

/**
 * Orbit camera of the 3D viewer (phase 4B). Pure maths: no Android classes, so the unit tests
 * run on a plain JVM.
 *
 * It is the camera of the Rust `view` operation (`raster/camera.rs`): world Z is up, X east,
 * Y north, the azimuth runs clockwise from +Y (azimuth 0 = the eye is north of the target) and
 * `eye = target + distance * (sin az * cos el, cos az * cos el, sin el)`.
 *
 * All coordinates are relative to the model centre (`MeshModel.centre`), the same space as the
 * vertex buffer, so float32 on the GPU keeps millimetre precision far from the world origin.
 */
class OrbitCamera {

    var targetX = 0.0
    var targetY = 0.0
    var targetZ = 0.0

    /** Degrees clockwise from +Y. Kept in [0, 360). */
    var azimuthDeg = DEFAULT_AZIMUTH
        private set

    /** Degrees above the horizon, limited to +-[MAX_ELEVATION]. */
    var elevationDeg = DEFAULT_ELEVATION
        private set

    var distance = 10.0
        private set

    /** Vertical field of view in degrees. */
    var fovDeg = DEFAULT_FOV
        private set

    /** Radius of the model's bounding sphere; sets the zoom limits and near / far planes. */
    var sceneRadius = 10.0
        private set

    private var homeX = 0.0
    private var homeY = 0.0
    private var homeZ = 0.0

    /**
     * Frames a bounding box (centre-relative corners) the way `Camera::orbit` of the Rust core
     * does: the bounding sphere fits with an 8 % margin. Resets the angles.
     */
    fun fitBox(lo: FloatArray, hi: FloatArray) {
        homeX = 0.5 * (lo[0] + hi[0]).toDouble()
        homeY = 0.5 * (lo[1] + hi[1]).toDouble()
        homeZ = 0.5 * (lo[2] + hi[2]).toDouble()
        val dx = (hi[0] - lo[0]).toDouble()
        val dy = (hi[1] - lo[1]).toDouble()
        val dz = (hi[2] - lo[2]).toDouble()
        sceneRadius = max(0.5 * sqrt(dx * dx + dy * dy + dz * dz), MIN_RADIUS)
        fit()
    }

    /** Back to the start view of the current box. */
    fun fit() {
        targetX = homeX
        targetY = homeY
        targetZ = homeZ
        azimuthDeg = DEFAULT_AZIMUTH
        elevationDeg = DEFAULT_ELEVATION
        distance = sceneRadius / sin(Math.toRadians(fovDeg) * 0.5) * 1.08
    }

    /** Looks at the box from where it stands, near enough to see it well; the start view stays that of [fitBox]. */
    fun lookAt(lo: FloatArray, hi: FloatArray) {
        targetX = 0.5 * (lo[0] + hi[0])
        targetY = 0.5 * (lo[1] + hi[1])
        targetZ = 0.5 * (lo[2] + hi[2])
        val d = DoubleArray(3) { (hi[it] - lo[it]).toDouble() }
        val radius = 0.5 * sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2])
        distance = max(radius * 2.4, 1.5) / sin(Math.toRadians(fovDeg) * 0.5)
    }

    /**
     * Stands so near that the box just fills [room] (left, top, right, bottom in pixels) of a view of [w] x [h] pixels, in the
     * middle of it, seen from the side where the camera is. Every corner counts with its own depth, so nothing is cut off and
     * no room is lost: a sphere round a flat floor or a row of columns leaves half of a wide screen empty.
     */
    fun frame(lo: FloatArray, hi: FloatArray, w: Int, h: Int, room: FloatArray) {
        if (w <= 0 || h <= 0 || room[2] - room[0] < 1f || room[3] - room[1] < 1f) return
        val b = basis()
        val c = DoubleArray(3) { 0.5 * (lo[it] + hi[it]) }
        val half = DoubleArray(3) { max(0.5 * (hi[it] - lo[it]), MIN_RADIUS) }
        // so many pixels has a thing that is as large as it is far
        val f = h / (2.0 * tan(Math.toRadians(fovDeg) * 0.5))
        val left = (room[0] - 0.5 * w) / f
        val right = (room[2] - 0.5 * w) / f
        val down = (0.5 * h - room[3]) / f
        val up = (0.5 * h - room[1]) / f
        // a corner at (x, y, z) to the right, up and away stands at (x - sx) / (z + distance): what that asks of sx, sy and the distance
        var x0 = Double.NEGATIVE_INFINITY
        var x1 = Double.POSITIVE_INFINITY
        var y0 = Double.NEGATIVE_INFINITY
        var y1 = Double.POSITIVE_INFINITY
        var front = Double.POSITIVE_INFINITY
        for (i in 0 until 8) {
            val p = DoubleArray(3) { if (i shr it and 1 == 0) -half[it] else half[it] }
            val x = p[0] * b[0] + p[1] * b[1] + p[2] * b[2]
            val y = p[0] * b[3] + p[1] * b[4] + p[2] * b[5]
            val z = p[0] * b[6] + p[1] * b[7] + p[2] * b[8]
            x0 = max(x0, x - right * z)
            x1 = min(x1, x - left * z)
            y0 = max(y0, y - up * z)
            y1 = min(y1, y - down * z)
            front = min(front, z)
        }
        val radius = sqrt(half[0] * half[0] + half[1] * half[1] + half[2] * half[2])
        distance = maxOf((x0 - x1) / (right - left), (y0 - y1) / (up - down), 0.05 * radius - front)
            .coerceIn(sceneRadius * MIN_DISTANCE_RATIO, sceneRadius * MAX_DISTANCE_RATIO)
        val sx = 0.5 * (x0 - right * distance + x1 - left * distance)
        val sy = 0.5 * (y0 - up * distance + y1 - down * distance)
        targetX = c[0] + sx * b[0] + sy * b[3]
        targetY = c[1] + sx * b[1] + sy * b[4]
        targetZ = c[2] + sx * b[2] + sy * b[5]
    }

    /**
     * Whether the box is seen well in [room]: no corner lies outside of it, and it is not lost in it (it takes at least [part]
     * of its width or of its height).
     */
    fun sees(lo: FloatArray, hi: FloatArray, w: Int, h: Int, room: FloatArray, part: Double): Boolean {
        val at = List(8) { i ->
            fun k(a: Int) = (if (i shr a and 1 == 0) lo[a] else hi[a]).toDouble()
            project(k(0), k(1), k(2), w, h) ?: return false
        }
        val x = at.minOf { it[0] }..at.maxOf { it[0] }
        val y = at.minOf { it[1] }..at.maxOf { it[1] }
        val inside = x.start >= room[0] && x.endInclusive <= room[2] && y.start >= room[1] && y.endInclusive <= room[3]
        return inside && (x.endInclusive - x.start >= part * (room[2] - room[0]) || y.endInclusive - y.start >= part * (room[3] - room[1]))
    }

    /** The eye is that of a person in the model ([stand]): it sees what is close to it. */
    var walks = false
        private set

    /**
     * Puts the eye at [eye] and looks along [heading] (degrees clockwise from +Y) and [pitch] (up is positive), as a person does:
     * the camera turns about a point a metre before the eye, so that everything that asks where a pixel lies goes on as before.
     */
    fun stand(eye: DoubleArray, heading: Double, pitch: Double, fov: Double) {
        walks = true
        fovDeg = fov
        setAngles(heading + 180.0, -pitch)
        distance = 1.0
        targetX = 0.0
        targetY = 0.0
        targetZ = 0.0
        val e = eye(DoubleArray(3))
        targetX = eye[0] - e[0]
        targetY = eye[1] - e[1]
        targetZ = eye[2] - e[2]
    }

    /** Again the camera that turns about the model; where it stands the next [fitBox] or [restore] says. */
    fun stopWalking() {
        walks = false
        fovDeg = DEFAULT_FOV
    }

    fun setAngles(azimuth: Double, elevation: Double) {
        azimuthDeg = ((azimuth % 360.0) + 360.0) % 360.0
        elevationDeg = elevation.coerceIn(-MAX_ELEVATION, MAX_ELEVATION)
    }

    /** One-finger drag: the model follows the finger (drag right = the model turns right). */
    fun orbitByPixels(dxPx: Float, dyPx: Float) {
        setAngles(azimuthDeg + dxPx * DEG_PER_PIXEL, elevationDeg + dyPx * DEG_PER_PIXEL)
    }

    /** Two-finger drag: the scene follows the fingers in the screen plane. */
    fun panByPixels(dxPx: Float, dyPx: Float, viewHeightPx: Int) {
        if (viewHeightPx <= 0) return
        val perPixel = 2.0 * distance * tan(Math.toRadians(fovDeg) * 0.5) / viewHeightPx
        val b = basis()
        targetX -= (b[0] * dxPx - b[3] * dyPx) * perPixel
        targetY -= (b[1] * dxPx - b[4] * dyPx) * perPixel
        targetZ -= (b[2] * dxPx - b[5] * dyPx) * perPixel
        // Stay within reach of the model: panning into the void only gets the user lost.
        val limit = 1.5 * sceneRadius
        targetX = targetX.coerceIn(homeX - limit, homeX + limit)
        targetY = targetY.coerceIn(homeY - limit, homeY + limit)
        targetZ = targetZ.coerceIn(homeZ - limit, homeZ + limit)
    }

    /** Pinch: `factor` > 1 zooms in. */
    fun zoomBy(factor: Float) {
        if (!(factor > 0f) || factor.isInfinite()) return
        distance = (distance / factor).coerceIn(sceneRadius * MIN_DISTANCE_RATIO, sceneRadius * MAX_DISTANCE_RATIO)
    }

    fun eye(out: DoubleArray = DoubleArray(3)): DoubleArray {
        val az = Math.toRadians(azimuthDeg)
        val el = Math.toRadians(elevationDeg)
        out[0] = targetX + distance * sin(az) * cos(el)
        out[1] = targetY + distance * cos(az) * cos(el)
        out[2] = targetZ + distance * sin(el)
        return out
    }

    /** Right, up (3 + 3 numbers) and forward (3 more) unit vectors, as `Camera::basis` in Rust. */
    private fun basis(): DoubleArray {
        val az = Math.toRadians(azimuthDeg)
        val el = Math.toRadians(elevationDeg)
        // forward = normalize(target - eye)
        val f0 = -sin(az) * cos(el)
        val f1 = -cos(az) * cos(el)
        val f2 = -sin(el)
        // right = normalize(forward x worldUp); worldUp = (0, 0, 1)
        var r0 = f1
        var r1 = -f0
        var rl = sqrt(r0 * r0 + r1 * r1)
        if (rl < 1e-6) {
            // straight up / down: fall back to north like the Rust core does
            r0 = 1.0
            r1 = 0.0
            rl = 1.0
        }
        r0 /= rl
        r1 /= rl
        // up = right x forward
        val u0 = r1 * f2
        val u1 = -r0 * f2
        val u2 = r0 * f1 - r1 * f0
        return doubleArrayOf(r0, r1, 0.0, u0, u1, u2, f0, f1, f2)
    }

    fun near(): Double = if (walks) WALK_NEAR else max(distance - 3.0 * sceneRadius, 0.002 * far())

    // the ground goes on behind a small house, and the depth has room for a large one
    fun far(): Double = if (walks) (6.0 * sceneRadius).coerceIn(300.0, 3000.0) else distance + 3.0 * sceneRadius

    /** Column-major 4x4 view matrix (OpenGL convention, camera looks down -Z). */
    fun viewMatrix(out: FloatArray = FloatArray(16)): FloatArray {
        val b = basis()
        val e = eye()
        val rx = b[0]; val ry = b[1]; val rz = b[2]
        val ux = b[3]; val uy = b[4]; val uz = b[5]
        val fx = b[6]; val fy = b[7]; val fz = b[8]
        out[0] = rx.toFloat(); out[4] = ry.toFloat(); out[8] = rz.toFloat()
        out[12] = (-(rx * e[0] + ry * e[1] + rz * e[2])).toFloat()
        out[1] = ux.toFloat(); out[5] = uy.toFloat(); out[9] = uz.toFloat()
        out[13] = (-(ux * e[0] + uy * e[1] + uz * e[2])).toFloat()
        out[2] = (-fx).toFloat(); out[6] = (-fy).toFloat(); out[10] = (-fz).toFloat()
        out[14] = (fx * e[0] + fy * e[1] + fz * e[2]).toFloat()
        out[3] = 0f; out[7] = 0f; out[11] = 0f; out[15] = 1f
        return out
    }

    /** Column-major perspective matrix; `aspect` = width / height. */
    fun projectionMatrix(aspect: Float, out: FloatArray = FloatArray(16)): FloatArray {
        val n = near()
        val f = far()
        val t = 1.0 / tan(Math.toRadians(fovDeg) * 0.5)
        java.util.Arrays.fill(out, 0f)
        out[0] = (t / aspect).toFloat()
        out[5] = t.toFloat()
        out[10] = ((f + n) / (n - f)).toFloat()
        out[11] = -1f
        out[14] = (2.0 * f * n / (n - f)).toFloat()
        return out
    }

    /**
     * Where the ray through the pixel ([xPx], [yPx]) meets the horizontal plane at height [z] (centre-relative, like every
     * coordinate here), as `[x, y]`. Null when the ray runs level with the plane or the plane is behind the camera.
     * The inverse of [project] on that plane; the 3D viewer uses it to carry an element with a finger.
     */
    fun hitHorizontalPlane(xPx: Float, yPx: Float, widthPx: Int, heightPx: Int, z: Double): DoubleArray? {
        if (widthPx <= 0 || heightPx <= 0) return null
        val b = basis()
        val e = eye()
        val k = tan(Math.toRadians(fovDeg) * 0.5)
        val aspect = widthPx.toDouble() / heightPx
        val nx = (xPx.toDouble() / widthPx - 0.5) * 2.0
        val ny = (0.5 - yPx.toDouble() / heightPx) * 2.0
        val rx = nx * k * aspect
        val ry = ny * k
        val dx = b[6] + b[0] * rx + b[3] * ry
        val dy = b[7] + b[1] * rx + b[4] * ry
        val dz = b[8] + b[2] * rx + b[5] * ry
        if (abs(dz) < 1e-9) return null
        val t = (z - e[2]) / dz
        if (!(t > 0.0)) return null
        return doubleArrayOf(e[0] + t * dx, e[1] + t * dy)
    }

    /**
     * The ray through the pixel ([xPx], [yPx]): `[ox, oy, oz, dx, dy, dz]`, the eye and the direction of unit length (centre-relative,
     * like every coordinate here). Null for a view with no size. A measurement in the 3D view casts it at the model ([MeshRay]).
     */
    fun ray(xPx: Float, yPx: Float, widthPx: Int, heightPx: Int): DoubleArray? {
        if (widthPx <= 0 || heightPx <= 0) return null
        val b = basis()
        val e = eye()
        val k = tan(Math.toRadians(fovDeg) * 0.5)
        val aspect = widthPx.toDouble() / heightPx
        val nx = (xPx.toDouble() / widthPx - 0.5) * 2.0
        val ny = (0.5 - yPx.toDouble() / heightPx) * 2.0
        val rx = nx * k * aspect
        val ry = ny * k
        val dx = b[6] + b[0] * rx + b[3] * ry
        val dy = b[7] + b[1] * rx + b[4] * ry
        val dz = b[8] + b[2] * rx + b[5] * ry
        val n = sqrt(dx * dx + dy * dy + dz * dz)
        if (!(n > 0.0)) return null
        return doubleArrayOf(e[0], e[1], e[2], dx / n, dy / n, dz / n)
    }

    /** How long one pixel is in the world at [distance] along a ray (a snap radius of a few pixels is made of it). */
    fun pixelSizeAt(distance: Double, heightPx: Int): Double =
        if (heightPx <= 0) 0.0 else 2.0 * distance * tan(Math.toRadians(fovDeg) * 0.5) / heightPx

    /**
     * The height on the vertical line through ([ax], [ay]) that the pixel ([xPx], [yPx]) points at: the point of that line
     * nearest to the ray. A finger that slides up and down carries an element up and down by the difference of two such
     * heights (the 3D move with Z). Null when the view looks straight along the line (it has no height to give).
     */
    fun heightOnVertical(xPx: Float, yPx: Float, widthPx: Int, heightPx: Int, ax: Double, ay: Double): Double? {
        val r = ray(xPx, yPx, widthPx, heightPx) ?: return null
        val dz = r[5]
        val denom = 1.0 - dz * dz
        if (denom < 1e-6) return null
        val w0x = r[0] - ax
        val w0y = r[1] - ay
        val w0z = r[2]
        val dw = r[3] * w0x + r[4] * w0y + r[5] * w0z
        return (w0z - dz * dw) / denom
    }

    /**
     * World (centre-relative) point -> pixel `(x, y, depth)`, y downwards, pixel centres at +0.5;
     * the pixel convention of the Rust `Projector`. `null` behind the camera. Used by the tests
     * and by anything that needs to place a label on the model.
     */
    fun project(x: Double, y: Double, z: Double, widthPx: Int, heightPx: Int): DoubleArray? {
        val b = basis()
        val e = eye()
        val qx = x - e[0]
        val qy = y - e[1]
        val qz = z - e[2]
        val cr = qx * b[0] + qy * b[1] + qz * b[2]
        val cu = qx * b[3] + qy * b[4] + qz * b[5]
        val cf = qx * b[6] + qy * b[7] + qz * b[8]
        if (cf < 1e-9) return null
        val k = tan(Math.toRadians(fovDeg) * 0.5)
        val aspect = widthPx.toDouble() / max(heightPx, 1)
        val nx = cr / (cf * k * aspect)
        val ny = cu / (cf * k)
        return doubleArrayOf((nx * 0.5 + 0.5) * widthPx, (0.5 - ny * 0.5) * heightPx, cf)
    }

    /** Where the camera stands, in world coordinates, so that it survives a new model (a rebuild after an edit). */
    fun pose(centre: DoubleArray): CameraPose =
        CameraPose(targetX + centre[0], targetY + centre[1], targetZ + centre[2], azimuthDeg, elevationDeg, distance)

    /**
     * Puts the camera back where [p] says, for a model whose centre is [centre]. The box of the model has to be set
     * first ([fitBox]): the limits of the target and of the distance follow it, so a pose from an older, larger or
     * smaller model never leaves the camera lost.
     */
    fun restore(p: CameraPose, centre: DoubleArray) {
        val limit = 1.5 * sceneRadius
        targetX = (p.targetX - centre[0]).coerceIn(homeX - limit, homeX + limit)
        targetY = (p.targetY - centre[1]).coerceIn(homeY - limit, homeY + limit)
        targetZ = (p.targetZ - centre[2]).coerceIn(homeZ - limit, homeZ + limit)
        setAngles(p.azimuthDeg, p.elevationDeg)
        distance = p.distance.coerceIn(sceneRadius * MIN_DISTANCE_RATIO, sceneRadius * MAX_DISTANCE_RATIO)
    }

    companion object {
        const val DEFAULT_AZIMUTH = 45.0
        const val DEFAULT_ELEVATION = 30.0
        const val DEFAULT_FOV = 50.0
        const val MAX_ELEVATION = 89.0
        const val DEG_PER_PIXEL = 0.35

        /** Nearer than a person can come to a wall, also in the corner of the view. */
        const val WALK_NEAR = 0.07
        const val MIN_DISTANCE_RATIO = 0.02
        const val MAX_DISTANCE_RATIO = 30.0
        const val MIN_RADIUS = 0.05
    }
}

/** A camera in world coordinates (the model centre added back): the target and the angles and distance of the orbit. */
class CameraPose(
    val targetX: Double,
    val targetY: Double,
    val targetZ: Double,
    val azimuthDeg: Double,
    val elevationDeg: Double,
    val distance: Double,
)
