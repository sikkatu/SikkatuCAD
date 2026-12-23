// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import androidx.annotation.StringRes
import kotlin.math.hypot
import org.json.JSONArray
import org.json.JSONObject

/**
 * The tools that change what is drawn: to cut and to lengthen lines, to round corners, to draw parallels, to stretch, to
 * mirror, to measure into the drawing, to choose many objects. One of them holds the finger at a time ([SheetHand]) and has
 * the card at the bottom of the sheet ([LivePanel]).
 *
 * What a tool would do is asked of the core while the finger is on the sheet (`preview`): red goes, green comes. An edit is
 * one step of the history, and the tool stays for the next one until it is closed.
 */
class SheetTools(val host: SheetHost) {
    private val answers = LiveAnswers()
    private var stroke = LiveAnswers.Stroke()

    var active: SheetTool? = null
        private set

    val isOn: Boolean get() = active != null

    /** The panel at the side is the tool's own: its coming does not put the tool away. */
    var opensPanel = false
        private set

    /** Numbers that a tool starts with: those of the last time. */
    val last = HashMap<String, Double>()

    fun open(tool: SheetTool) {
        close()
        host.makeRoom()
        active = tool
        host.canvas.hold(tool)
        host.modeChanged()
        tool.open()
    }

    fun close() {
        val tool = active ?: return
        active = null
        stroke.over = true
        host.canvas.hold(null)
        host.canvas.chosen = emptySet()
        host.live.hide()
        tool.closed()
        host.modeChanged()
    }

    /** The person goes one step back: out of the tool, or to where it was opened from. */
    fun back() {
        active?.back()
    }

    /** The drawing on the sheet is another one now (an edit, an undo, a new version of the file). */
    fun sheetChanged() {
        active?.changed()
    }

    /** The panel at the side is gone; a tool that had it shows its card again. */
    fun panelGone() {
        active?.panelGone()
    }

    fun panel(title: String, again: () -> Unit): SideColumn {
        opensPanel = true
        try {
            host.live.hide()
            return host.panel(title, again)
        } finally {
            opensPanel = false
        }
    }

    // ---- asking the core

    fun newTouch() {
        stroke.over = true
        stroke = LiveAnswers.Stroke()
    }

    fun dropTouch() {
        stroke.over = true
    }

    /** [what] is asked of the core apart from the screen; its answer comes back unless the touch is over by then. */
    fun <T> ask(passing: Boolean, what: (DrawingEditor) -> T, then: (Result<T>) -> Unit) {
        val ed = host.canvas.core ?: return
        answers.ask(stroke, passing, { runCatching { what(ed) } }, then)
    }
}

/** One of the [SheetTools]. [from]: where the person comes back to when the tool is closed; null: the sheet. */
abstract class SheetTool(protected val tools: SheetTools, private val from: (() -> Unit)? = null) : SheetHand {
    protected val host: SheetHost get() = tools.host
    protected val card: LivePanel get() = host.live
    protected val hidden: JSONArray get() = JSONArray(host.canvas.layersAway)

    /** The lines that would go and those that would come. */
    protected var gone: List<PickShape> = emptyList()
    protected var come: List<PickShape> = emptyList()

    /** The tool has the finger now: it shows its card. */
    abstract fun open()

    open fun closed() = Unit

    open fun changed() = Unit

    open fun panelGone() = Unit

    open fun back() {
        tools.close()
        from?.invoke()
    }

    protected fun word(@StringRes id: Int, vararg args: Any): String = host.screen.getString(id, *args)

    protected fun step(@StringRes label: Int, on: Boolean = false, act: () -> Unit) =
        LivePanel.Step(word(label), label, if (on) CadUi.Look.PRIMARY else CadUi.Look.NORMAL, act)

    /** The card of the tool; without [apply] the finger does the work and the card only says how. */
    protected fun show(
        title: String, hint: String, fields: List<LivePanel.Field> = emptyList(), steps: List<LivePanel.Step> = emptyList(),
        @StringRes applyLabel: Int = R.string.ed_apply, onTyped: (String, Double?) -> Unit = { _, _ -> }, apply: (() -> Unit)? = null,
    ) = card.show(
        title, hint, fields, steps, apply?.let { word(applyLabel) }, word(R.string.tool_close), CadUi.dp(host.screen, 12), 0,
        onTyped, { apply?.invoke() }, { back() },
    )

    protected fun distance(a: Point2, b: Point2) = hypot(a.x - b.x, a.y - b.y)

    protected fun xy(p: Point2): JSONArray = JSONArray().put(p.x).put(p.y)

    /** Asks what [action] would do and shows it; a refusal says why in the card. */
    protected fun look(action: String, params: JSONObject, targets: Collection<String> = emptyList(), passing: Boolean = true, then: (JSONObject) -> Unit = {}) =
        tools.ask(passing, { it.preview(action, params, targets).getOrThrow() }) { r ->
            shown(r)
            r.onSuccess(then)
        }

    protected fun shown(r: Result<JSONObject>) {
        r.onSuccess {
            gone = PickShape.listOf(it.optJSONArray("gone"))
            come = PickShape.listOf(it.optJSONArray("come"))
            card.setInfo("")
        }.onFailure {
            clear()
            card.setInfo(DrawingEditor.message(it))
        }
        host.canvas.invalidate()
    }

    protected fun clear() {
        gone = emptyList()
        come = emptyList()
        host.canvas.invalidate()
    }

    override fun drop() {
        tools.dropTouch()
        clear()
    }

    override fun draw(pen: SheetPen) {
        pen.shapes(gone, SheetPen.Tone.GONE)
        pen.shapes(come, SheetPen.Tone.COME)
    }

    /** The first object under a finger that is made of lines, with its outline; null: there is none. */
    protected fun lineAt(ed: DrawingEditor, p: Point2, reach: Double, away: Set<String>, only: Set<String> = LINES): Picked? {
        val hits = ed.pickAt(p.x, p.y, reach, away, geom = true).getOrNull()?.optJSONArray("hits") ?: return null
        return (0 until hits.length()).asSequence().mapNotNull { Picked.fromHit(hits.optJSONObject(it)) }.firstOrNull { it.kind in only }
    }

    companion object {
        val STRAIGHT = setOf("LINE", "LWPOLYLINE", "POLYLINE2D")
        val LINES = STRAIGHT + setOf("ARC", "CIRCLE")
    }
}

/**
 * Cuts a line away between the lines that cross it, or draws its end on to the next line. A tap does it at one place; a finger
 * that slides at once cuts or lengthens all that it crosses; one that rests first looks for its place in the magnifier.
 */
class CutTool(tools: SheetTools, private var longer: Boolean = false) : SheetTool(tools) {
    private val way = ArrayList<Point2>()
    private var sweeps = false
    private var aims = false
    private var reach = 0.0

    override fun open() = show(
        word(if (longer) R.string.tool_extend else R.string.tool_trim), word(if (longer) R.string.tool_extend_hint else R.string.tool_trim_hint),
        steps = listOf(step(R.string.tool_trim, !longer) { turn(false) }, step(R.string.tool_extend, longer) { turn(true) }),
    )

    private fun turn(to: Boolean) {
        longer = to
        clear()
        open()
    }

    private val action get() = if (longer) "extend" else "trim"

    private fun params() = JSONObject().put("path", JSONArray().apply { way.forEach { put(xy(it)) } }).put("tol", reach).put("hidden_layers", hidden)

    override fun down(at: Aim) {
        tools.newTouch()
        way.clear()
        way += at.point
        sweeps = false
        aims = false
        reach = at.reach
        look(action, params())
    }

    override fun move(at: Aim) {
        if (way.isEmpty()) return
        if (!sweeps && !aims) {
            if (distance(way[0], at.point) < at.reach * SLIDES) return
            if (at.held < RESTS_MS) sweeps = true else aims = true
        }
        if (aims) way[0] = at.point else if (distance(way.last(), at.point) > at.reach * 0.1 && way.size < MOST_POINTS) way += at.point else return
        look(action, params())
    }

    override fun up(at: Aim) {
        if (way.isEmpty()) return
        if (aims) way[0] = at.point else if (sweeps) way += at.point
        val p = params()
        tools.dropTouch()
        way.clear()
        clear()
        val (label, act) = word(if (longer) R.string.tool_extend else R.string.tool_trim) to action
        host.change(label, failed = { card.setInfo(it) }) { it.change(emptyList(), act, p) }
    }

    override fun drop() {
        super.drop()
        way.clear()
    }

    override fun draw(pen: SheetPen) {
        if (sweeps) pen.way(way, SheetPen.Tone.WAY)
        super.draw(pen)
    }

    private companion object {
        /** A finger that goes this part of its reach is no tap any more. */
        const val SLIDES = 0.3
        const val RESTS_MS = 260L
        const val MOST_POINTS = 1500
    }
}

/** Rounds a corner, or cuts it straight: a tap at the corner, of one polyline or of two lines that meet there or would. */
class CornerTool(tools: SheetTools) : SheetTool(tools) {
    private var straight = false
    private var all = false
    private var point: Point2? = null
    private var reach = 0.0

    private fun size(key: String): Double = tools.last.getOrPut(key) { roundLength(host.canvas.niceSpan() / 10, host.canvas.niceSpan() / 50) }

    override fun open() {
        val fields = if (straight) {
            listOf(LivePanel.Field("cut_a", word(R.string.tool_cut_a), size("cut_a")), LivePanel.Field("cut_b", word(R.string.tool_cut_b), size("cut_b")))
        } else {
            listOf(LivePanel.Field("radius", word(R.string.dr_f_radius), size("radius")))
        }
        show(
            word(if (straight) R.string.tool_chamfer else R.string.tool_fillet), word(if (all) R.string.tool_corner_all_hint else R.string.tool_corner_hint), fields,
            listOf(
                step(R.string.tool_fillet, !straight) { set { straight = false } },
                step(R.string.tool_chamfer, straight) { set { straight = true } },
                step(R.string.tool_corner_all, all) { set { all = !all } },
            ),
            onTyped = { key, v -> v?.takeIf { it >= 0 }?.let { tools.last[key] = it } },
        )
    }

    private fun set(what: () -> Unit) {
        what()
        clear()
        open()
    }

    private val action get() = if (straight) "chamfer" else "fillet"

    private fun params(p: Point2) = JSONObject().put("tol", reach).put("hidden_layers", hidden).apply {
        if (straight) put("distance", size("cut_a")).put("distance2", size("cut_b")) else put("radius", size("radius"))
        if (!all) put("at", xy(p))
    }

    /** The polyline whose corners are all meant. */
    private fun target(ed: DrawingEditor, p: Point2, away: Set<String>): List<String> =
        if (!all) emptyList() else listOf(lineAt(ed, p, reach, away, STRAIGHT - "LINE")?.handle ?: throw IllegalStateException(word(R.string.tool_corner_no_polyline)))

    private fun aim(at: Aim) {
        point = at.point
        reach = at.reach * FARTHER
        val (p, away) = params(at.point) to host.canvas.layersAway
        val (where, act) = at.point to action
        tools.ask(passing = true, { it.preview(act, p, target(it, where, away)).getOrThrow() }) { shown(it) }
    }

    override fun down(at: Aim) {
        card.stopTyping()
        tools.newTouch()
        aim(at)
    }

    override fun move(at: Aim) {
        if (point != null) aim(at)
    }

    override fun up(at: Aim) {
        if (point == null) return
        point = null
        reach = at.reach * FARTHER
        val (p, away) = params(at.point) to host.canvas.layersAway
        val act = action
        tools.dropTouch()
        clear()
        host.change(word(if (straight) R.string.tool_chamfer else R.string.tool_fillet), failed = { card.setInfo(it) }) { ed ->
            runCatching { target(ed, at.point, away) }.fold({ ed.change(it, act, p) }, { Result.failure(it) })
        }
    }

    override fun drop() {
        super.drop()
        point = null
    }

    private companion object {
        /** Two lines that do not reach the corner yet are farther from the finger than one that it touches. */
        const val FARTHER = 1.6
    }
}

/**
 * Draws a line beside a line: the finger takes the line and pulls the new one out of it, to a point of the drawing when one is
 * near. The distance can be typed; then the finger only says the side.
 */
class ParallelTool(tools: SheetTools, private var held: Picked? = null, from: (() -> Unit)? = null) : SheetTool(tools, from) {
    private var side: Point2? = null
    private var length: Double? = null
    private var typed = false
    private var count = 1
    private var start: Point2? = null
    private var pulls = false

    /** Where the finger is, or was last: the core may answer what line it took after the finger has gone on. */
    private var last: Point2? = null

    override fun open() {
        show(
            word(R.string.tool_parallel), word(if (held == null) R.string.tool_parallel_pick else R.string.tool_parallel_pull),
            listOf(LivePanel.Field("distance", word(R.string.tool_distance), length ?: 0.0), LivePanel.Field("count", word(R.string.ed_count), count.toDouble(), 0)),
            if (held == null) emptyList() else listOf(step(R.string.tool_other_line) { again() }),
            onTyped = { key, v ->
                if (key == "count") {
                    count = v?.toInt()?.coerceIn(1, 500) ?: 1
                } else {
                    typed = v != null && v > 0
                    if (typed) length = v
                }
                refresh()
            },
            apply = { apply() },
        )
    }

    private fun again() {
        held = null
        side = null
        clear()
        open()
    }

    private fun params(d: Double, s: Point2) = JSONObject().put("distance", d).put("side", xy(s)).put("count", count)

    /** The line as it would be with the numbers of the card. */
    private fun refresh() {
        val (h, d, s) = Triple(held ?: return, length ?: return, side ?: return)
        look("offset", params(d, s), listOf(h.handle), passing = true)
    }

    private fun pull(to: Point2, passing: Boolean) = host.canvas.drawnTo(to, passing, pulls = true, own = held?.handle) { p, found ->
        val h = held ?: return@drawnTo
        side = p
        if (typed) {
            refresh()
            return@drawnTo
        }
        val off = host.canvas.pxToModelUnits(4f)
        val n = count
        tools.ask(passing, { ed ->
            val exact = ed.preview("offset", JSONObject().put("through", xy(p)).put("count", n), listOf(h.handle)).getOrThrow()
            val d = exact.optDouble("distance")
            // a finger gives a number that a person would write; a point of the drawing gives its own
            val round = if (found) d else roundLength(d, off).takeIf { it > 0 } ?: d
            round to if (round == d) exact else ed.preview("offset", JSONObject().put("distance", round).put("side", xy(p)).put("count", n), listOf(h.handle)).getOrThrow()
        }) { r ->
            if (typed) return@ask // the person has written a number by now
            shown(r.map { it.second })
            r.onSuccess { (d, _) ->
                length = d
                card.setValue("distance", d)
            }
        }
    }

    override fun down(at: Aim) {
        card.stopTyping()
        tools.newTouch()
        start = at.point
        last = at.point
        // with a line in hand a touch says where the new one goes
        pulls = held != null
        if (pulls) {
            pull(at.point, passing = true)
            return
        }
        val away = host.canvas.layersAway
        tools.ask(passing = false, { lineAt(it, at.point, at.reach, away) }) { r ->
            val found = r.getOrNull()
            if (found == null) card.setInfo(word(R.string.tool_no_line)) else take(found)
        }
    }

    private fun take(line: Picked) {
        held = line
        card.setInfo("")
        card.setHint(word(R.string.tool_parallel_pull))
        card.setSteps(listOf(step(R.string.tool_other_line) { again() }))
        host.canvas.invalidate()
        last?.takeIf { pulls }?.let { pull(it, passing = start != null) }
    }

    override fun move(at: Aim) {
        val s = start ?: return
        last = at.point
        if (!pulls && distance(s, at.point) > at.reach * 0.3) pulls = true
        if (pulls && held != null) pull(at.point, passing = true)
    }

    override fun up(at: Aim) {
        start = null
        last = at.point
        if (held != null && pulls) pull(at.point, passing = false)
    }

    /** A second finger moves the sheet; the line stays where it was pulled to. */
    override fun drop() {
        tools.dropTouch()
        start = null
    }

    private fun apply() {
        val (h, d, s) = Triple(held ?: return, length?.takeIf { it > 0 } ?: return, side ?: return)
        val p = params(d, s)
        host.change(word(R.string.tool_parallel), failed = { card.setInfo(it) }) { it.change(listOf(h.handle), "offset", p) }
        again()
    }

    override fun draw(pen: SheetPen) {
        held?.let { pen.shapes(it.shapes, SheetPen.Tone.HELD) }
        super.draw(pen)
    }
}

/** Stretches what a frame crosses: first the finger draws the frame, then it carries what lies in it; the rest stays. */
class StretchTool(tools: SheetTools) : SheetTool(tools) {
    private var frame: Pair<Point2, Point2>? = null
    private var done = false
    private var start: Point2? = null

    /** The point of the drawing that the finger took hold of: it goes exactly to the point where the finger ends, if that is one too. */
    private var grip: Point2? = null
    private var by = Point2(0.0, 0.0)
    private var pulled = Point2(0.0, 0.0)

    override fun open() = show(
        word(R.string.tool_stretch), word(if (done) R.string.tool_stretch_pull else R.string.tool_stretch_frame),
        if (!done) emptyList() else listOf(LivePanel.Field("dx", word(R.string.ed_dx), by.x), LivePanel.Field("dy", word(R.string.ed_dy), by.y)),
        if (!done) emptyList() else listOf(step(R.string.tool_other_frame) { again() }),
        onTyped = { key, v ->
            if (v != null) {
                by = if (key == "dx") Point2(v, by.y) else Point2(by.x, v)
                refresh()
            }
        },
        apply = if (done) ({ apply() }) else null,
    )

    private fun again() {
        frame = null
        done = false
        by = Point2(0.0, 0.0)
        clear()
        open()
    }

    private fun params(d: Point2): JSONObject {
        val (a, b) = frame!!
        return JSONObject().put("box", JSONArray().put(a.x).put(a.y).put(b.x).put(b.y)).put("dx", d.x).put("dy", d.y).put("hidden_layers", hidden)
    }

    private fun now() = Point2(by.x + pulled.x, by.y + pulled.y)

    private fun refresh() {
        val d = now()
        if (d.x == 0.0 && d.y == 0.0) clear() else look("stretch", params(d))
    }

    override fun down(at: Aim) {
        card.stopTyping()
        tools.newTouch()
        pulled = Point2(0.0, 0.0)
        start = at.point
        grip = null
        if (!done) frame = at.point to at.point else host.canvas.drawnTo(at.point, passing = false, pulls = true) { p, found -> grip = p.takeIf { found } }
    }

    override fun move(at: Aim) {
        val s = start ?: return
        if (!done) {
            frame = s to at.point
            return
        }
        host.canvas.drawnTo(at.point, passing = true, pulls = true) { p, found ->
            pulled = step(s, p, found)
            card.setValue("dx", now().x)
            card.setValue("dy", now().y)
            refresh()
        }
    }

    /** From point to point of the drawing the way is exact; else it is a round one, and straight when it is nearly so. */
    private fun step(from: Point2, to: Point2, found: Boolean): Point2 {
        if (found) return (grip ?: from).let { Point2(to.x - it.x, to.y - it.y) }
        val off = host.canvas.pxToModelUnits(3f)
        val p = levelled(from, to)
        return Point2(roundLength(p.x - from.x, off), roundLength(p.y - from.y, off))
    }

    override fun up(at: Aim) {
        val s = start ?: return
        if (!done) {
            start = null
            val (a, b) = s to at.point
            if (distance(a, b) < at.reach * 0.5) {
                frame = null
                return
            }
            frame = a to b
            done = true
            open()
            return
        }
        host.canvas.drawnTo(at.point, passing = false, pulls = true) { p, found ->
            start = null
            if (distance(s, p) > at.reach * 0.1) {
                val d = step(s, p, found)
                by = Point2(by.x + d.x, by.y + d.y)
            }
            pulled = Point2(0.0, 0.0)
            card.setValue("dx", by.x)
            card.setValue("dy", by.y)
            refresh()
        }
    }

    override fun drop() {
        tools.dropTouch()
        start = null
        pulled = Point2(0.0, 0.0)
        if (!done) frame = null
    }

    private fun apply() {
        val d = by
        if (d.x == 0.0 && d.y == 0.0) return
        val p = params(d)
        host.change(word(R.string.tool_stretch), then = { reply ->
            val left = reply.optJSONArray("left")?.length() ?: 0
            if (left > 0) host.say(word(R.string.tool_stretch_left, left))
        }, failed = { card.setInfo(it) }) { it.change(emptyList(), "stretch", p) }
        again()
    }

    override fun draw(pen: SheetPen) {
        frame?.let { (a, b) -> pen.frame(a, b, SheetPen.Tone.TOUCH) }
        super.draw(pen)
    }
}

/** Mirrors objects over a line that the finger draws; [who] are their handles. */
class MirrorTool(tools: SheetTools, private val who: List<String>, private val after: (JSONObject?) -> Unit) : SheetTool(tools) {
    private var a: Point2? = null
    private var b: Point2? = null
    private var keep = true

    override fun open() {
        host.canvas.chosen = who.toSet()
        show(word(R.string.ed_mirror), word(R.string.tool_mirror_hint), steps = listOf(step(R.string.tool_mirror_keep, keep) {
            keep = !keep
            open()
        }), apply = { apply() })
    }

    override fun down(at: Aim) {
        tools.newTouch()
        host.canvas.drawnTo(at.point, passing = false, pulls = true) { p, _ ->
            a = p
            b = null
        }
    }

    override fun move(at: Aim) {
        host.canvas.drawnTo(at.point, passing = true, pulls = true) { p, found -> b = a?.let { level(it, p, found) } }
    }

    override fun up(at: Aim) = host.canvas.drawnTo(at.point, passing = false, pulls = true) { p, found -> b = a?.let { level(it, p, found) } }

    /** A line that is nearly level or upright is meant to be, unless it goes to a point of the drawing. */
    private fun level(a: Point2, p: Point2, found: Boolean): Point2? = if (p == a) null else if (found) p else levelled(a, p)

    override fun drop() = tools.dropTouch()

    private fun apply() {
        val (p, q) = (a ?: return) to (b ?: return)
        val params = JSONObject().put("p1", xy(p)).put("p2", xy(q)).put("keep", keep)
        host.change(word(R.string.ed_mirror), then = { reply ->
            tools.close()
            after(reply)
        }, failed = { card.setInfo(it) }) { it.change(who, "mirror", params) }
    }

    override fun back() {
        tools.close()
        after(null)
    }

    override fun draw(pen: SheetPen) {
        val (p, q) = (a ?: return) to (b ?: return)
        pen.mirrored(who.toSet(), p, q)
        pen.way(listOf(p, q), SheetPen.Tone.HELD)
        pen.dot(p, SheetPen.Tone.HELD)
        pen.dot(q, SheetPen.Tone.HELD)
    }
}

/** [p], or the place beside it that is exactly level with [a] or upright over it, when it is so within five degrees. */
private fun levelled(a: Point2, p: Point2): Point2 {
    val (dx, dy) = Math.abs(p.x - a.x) to Math.abs(p.y - a.y)
    return when {
        dy < dx * NEARLY -> Point2(p.x, a.y)
        dx < dy * NEARLY -> Point2(a.x, p.y)
        else -> p
    }
}

/** Five degrees. */
private const val NEARLY = 0.0875

/**
 * A dimension of what is touched: the finger takes a line, an arc or a circle and pulls the dimension out of it. A second line
 * makes it the angle between the two, or how far they are apart.
 */
class DimensionTool(tools: SheetTools, private val layer: () -> String) : SheetTool(tools) {
    private val held = ArrayList<Pair<Picked, Point2>>()
    private var place: Point2? = null

    /** The person said where the dimension stands; before that it stands where there is room for the finger to take it. */
    private var placed = false
    private var kind: String? = null
    private var shown: String? = null
    private var start: Point2? = null
    private var pulls = false

    /** Where the finger is, or was last: the core may answer what it took after the finger has gone on. */
    private var last: Point2? = null

    override fun open() = show(
        word(R.string.tool_dimension), word(if (held.isEmpty()) R.string.tool_dimension_pick else R.string.tool_dimension_pull),
        steps = if (held.isEmpty()) emptyList() else kinds() + step(R.string.tool_other_line) { again() }, apply = { apply() },
    )

    /** What else the same objects can be measured by. */
    private fun kinds(): List<LivePanel.Step> {
        val round = held.singleOrNull()?.first?.shapes?.singleOrNull()
        val list = when (shown) {
            "aligned", "horizontal", "vertical" -> listOf("aligned" to R.string.tool_dim_aligned, "horizontal" to R.string.tool_dim_horizontal, "vertical" to R.string.tool_dim_vertical)
            "radius", "diameter", "arc" -> listOf("radius" to R.string.tool_dim_radius, "diameter" to R.string.tool_dim_diameter) +
                if (round is PickShape.Circle) emptyList() else listOf("arc" to R.string.tool_dim_arc)
            else -> emptyList()
        }
        return list.map { (k, label) ->
            step(label, k == shown) {
                kind = k
                refresh(passing = false)
            }
        }
    }

    private fun again() {
        held.clear()
        place = null
        placed = false
        kind = null
        shown = null
        clear()
        open()
    }

    private fun geom(at: Point2) = JSONObject().put("at", xy(at)).apply {
        put("of", JSONArray().apply { held.forEach { (p, q) -> put(JSONObject().put("h", p.handle).put("at", xy(q))) } })
        kind?.let { put("kind", it) }
    }

    private fun refresh(passing: Boolean) {
        val at = place ?: return
        if (held.isEmpty()) return
        val p = JSONObject().put("type", "DIMENSION").put("geom", geom(at))
        look("add", p, passing = passing) { r ->
            val now = r.optString("kind")
            card.setInfo(r.optString("text"))
            if (now != shown || !passing) {
                shown = now
                card.setSteps(kinds() + step(R.string.tool_other_line) { again() })
            }
        }
    }

    override fun down(at: Aim) {
        tools.newTouch()
        start = at.point
        pulls = false
        if (held.isEmpty()) take(at)
    }

    /** The object under the finger is what is measured, or the second one of two. */
    private fun take(at: Aim, other: () -> Unit = { card.setInfo(word(R.string.tool_no_line)) }) {
        val away = host.canvas.layersAway
        tools.ask(passing = false, { lineAt(it, at.point, at.reach, away) }) { r ->
            val found = r.getOrNull()
            val again = found != null && held.any { (p, q) -> p.handle == found.handle && (p.kind in setOf("LINE", "ARC", "CIRCLE") || distance(q, at.point) < at.reach) }
            if (found == null || again) {
                other()
                return@ask
            }
            held += found to at.point
            kind = null
            shown = null
            if (pulls) {
                place = last
                placed = true
            }
            if (!placed) place = Point2(at.point.x + at.reach * 0.6, at.point.y + at.reach * 1.6)
            card.setHint(word(R.string.tool_dimension_pull))
            refresh(passing = false)
        }
    }

    override fun move(at: Aim) {
        val s = start ?: return
        last = at.point
        if (!pulls && distance(s, at.point) > at.reach * 0.3) pulls = true
        if (pulls && held.isNotEmpty()) put(at.point, passing = true)
    }

    private fun put(p: Point2, passing: Boolean) {
        place = p
        placed = true
        refresh(passing)
    }

    override fun up(at: Aim) {
        val s = start ?: return
        start = null
        last = at.point
        when {
            held.isEmpty() -> Unit
            pulls -> put(at.point, passing = false)
            // the touch that took the first object is over: this one is for the second, or says where
            held.size == 1 && held[0].second != s -> take(at) { put(at.point, passing = false) }
            held.size == 2 && held[1].second != s -> put(at.point, passing = false)
        }
    }

    override fun drop() {
        tools.dropTouch()
        start = null
    }

    private fun apply() {
        val at = place ?: return
        if (held.isEmpty()) return
        val g = geom(at)
        val on = layer()
        host.change(word(R.string.tool_dimension), failed = { card.setInfo(it) }) { it.add("DIMENSION", on, g) }
        again()
    }

    override fun draw(pen: SheetPen) {
        held.forEach { (p, _) -> pen.shapes(p.shapes, SheetPen.Tone.HELD) }
        super.draw(pen)
    }
}
