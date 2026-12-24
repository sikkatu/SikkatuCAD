// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import kotlin.math.abs
import kotlin.math.hypot
import org.json.JSONArray
import org.json.JSONObject

/**
 * The place of a new note: a finger points at it, or draws there, a cloud around what is meant, an arrow to it, a line of
 * the hand. [write] gets the place and what was drawn, as `add_note` takes it. What was drawn stays until the note is there:
 * a person who comes back without having saved it goes on from it.
 */
class NoteTool(tools: SheetTools, private val write: (Point2, JSONArray) -> Unit) : SheetTool(tools) {
    enum class Kind(val key: String) { POINT(""), CLOUD("cloud"), ARROW("arrow"), LINE("line") }

    private class Shape(val kind: Kind, val points: List<Point2>)

    private var kind = Kind.POINT
    private var at: Point2? = null
    private val shapes = ArrayList<Shape>()
    private val way = ArrayList<Point2>()
    private var reach = 0.0

    /** The words are being written to the place that was shown. */
    var written = false
        private set

    /** The hand draws a line, and looks for a place with everything else. */
    override val seeks: Boolean get() = kind != Kind.LINE

    override fun open() = show(
        word(R.string.nt_where), hint(), steps = steps(), applyLabel = R.string.nt_write,
        apply = {
            val p = at
            if (p == null) card.setInfo(word(R.string.nt_no_place)) else {
                written = true
                write(p, JSONArray().apply { shapes.forEach { s -> put(JSONObject().put("kind", s.kind.key).put("points", JSONArray().apply { s.points.forEach { put(xy(it)) } })) } })
            }
        },
    )

    private fun hint() = word(
        when (kind) {
            Kind.POINT -> R.string.nt_hint_point
            Kind.CLOUD -> R.string.nt_hint_cloud
            Kind.ARROW -> R.string.nt_hint_arrow
            Kind.LINE -> R.string.nt_hint_line
        }
    )

    private fun steps() = listOfNotNull(
        step(R.string.nt_point, kind == Kind.POINT) { turn(Kind.POINT) },
        step(R.string.nt_cloud, kind == Kind.CLOUD) { turn(Kind.CLOUD) },
        step(R.string.nt_arrow, kind == Kind.ARROW) { turn(Kind.ARROW) },
        step(R.string.nt_line, kind == Kind.LINE) { turn(Kind.LINE) },
        step(R.string.nt_undo) { undo() }.takeIf { shapes.isNotEmpty() },
    )

    private fun turn(to: Kind) {
        kind = to
        card.setHint(hint())
        card.setSteps(steps())
    }

    private fun undo() {
        shapes.removeAt(shapes.size - 1)
        card.setSteps(steps())
        host.canvas.invalidate()
    }

    override fun down(at: Aim) {
        reach = at.reach
        way.clear()
        way += at.point
        host.canvas.invalidate()
    }

    override fun move(at: Aim) {
        if (way.isEmpty()) return
        when (kind) {
            Kind.POINT -> way[0] = at.point
            Kind.CLOUD, Kind.ARROW -> if (way.size < 2) way += at.point else way[1] = at.point
            Kind.LINE -> if (distance(way.last(), at.point) > reach * 0.15 && way.size < MOST) way += at.point
        }
        host.canvas.invalidate()
    }

    override fun up(at: Aim) {
        if (way.isEmpty()) return
        move(at)
        val p = way.toList()
        way.clear()
        val far = p.maxOf { hypot(it.x - p[0].x, it.y - p[0].y) } > reach
        // a tap points at a place, whatever is to be drawn
        if (kind == Kind.POINT || !far) this.at = p.last()
        else if (kind != Kind.CLOUD || (abs(p[1].x - p[0].x) > reach && abs(p[1].y - p[0].y) > reach)) {
            shapes += Shape(kind, p)
            // the pin stands where it hides nothing of what was drawn: at a corner of the cloud, at the tail of the arrow
            if (this.at == null || shapes.size == 1) this.at = if (kind == Kind.CLOUD) Point2(maxOf(p[0].x, p[1].x), maxOf(p[0].y, p[1].y)) else p[0]
        }
        card.setInfo("")
        card.setSteps(steps())
        host.canvas.invalidate()
    }

    override fun drop() {
        way.clear()
        host.canvas.invalidate()
    }

    override fun draw(pen: SheetPen) {
        shapes.forEach { draw(pen, it.kind, it.points) }
        if (way.isNotEmpty()) draw(pen, kind, way)
        at?.takeIf { way.isEmpty() || kind != Kind.POINT }?.let { pen.dot(it, SheetPen.Tone.GONE) }
    }

    private fun draw(pen: SheetPen, kind: Kind, p: List<Point2>) = when {
        kind == Kind.POINT || p.size < 2 -> pen.dot(p[0], SheetPen.Tone.GONE)
        kind == Kind.CLOUD -> pen.frame(p[0], p[1], SheetPen.Tone.GONE)
        else -> {
            pen.way(p, SheetPen.Tone.GONE)
            if (kind == Kind.ARROW) pen.dot(p.last(), SheetPen.Tone.GONE) else Unit
        }
    }

    private companion object {
        const val MOST = 4000
    }
}
