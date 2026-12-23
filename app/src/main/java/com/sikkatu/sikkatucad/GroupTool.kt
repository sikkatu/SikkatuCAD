// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.view.View
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject

/**
 * Many objects at once. A finger draws a frame: from left to right it takes what lies in it as a whole, from right to left all
 * that it touches; a tap takes one object or lets it go. The card says how many there are, how long together and how large;
 * its button opens the panel with everything that can be done with them, each one step of the history.
 */
class GroupTool(tools: SheetTools, first: Collection<String> = emptyList(), private val look: GroupLook) : SheetTool(tools) {

    /** What the screen has and the tool needs: the words of types and units, the layers, the pickers. */
    interface GroupLook {
        fun type(type: String): String
        fun length(v: Double): String
        fun area(v: Double): String
        fun row(key: String, value: String): View
        val layers: List<String>
        fun askColor(then: (JSONObject) -> Unit)
        fun askLinetype(then: (String) -> Unit)
    }

    private val chosen = LinkedHashSet(first)

    /** What the core says of them: how many of each type, their lengths and areas. */
    private var about: JSONObject? = null
    private var start: Point2? = null
    private var corner: Point2? = null

    /** The finger rested on the sheet before the tool came: lifting it is no tap. */
    private var rested = false
    private var panelOpen = false

    /** The one that was taken last: "like this one" goes by it. */
    private var newest: String? = first.lastOrNull()

    override fun open() {
        showCard()
        tell()
    }

    /** A finger that rested on the sheet goes on as a frame. */
    fun from(p: Point2) {
        tools.newTouch()
        start = p
        rested = true
    }

    /** One more object, that a finger rested on. */
    fun also(h: String) {
        newest = h
        set(chosen + h)
    }

    private fun title() = if (chosen.isEmpty()) word(R.string.tool_group) else counted()

    private fun counted() = host.screen.resources.getQuantityString(R.plurals.tool_chosen, chosen.size, AppLanguage.formatNumber(chosen.size.toDouble(), 0))

    private fun showCard() = show(
        title(), word(R.string.tool_group_hint),
        steps = listOf(
            step(R.string.tool_like) { like() },
            step(R.string.tool_all) { take(add = true) {} },
            step(R.string.tool_none) { set(emptyList()) },
        ),
        applyLabel = R.string.tool_group_actions, apply = { if (chosen.isEmpty()) card.setInfo(word(R.string.tool_group_empty)) else openPanel() },
    )

    // ---- choosing

    override fun down(at: Aim) {
        from(at.point)
        rested = false
        corner = null
    }

    override fun move(at: Aim) {
        val s = start ?: return
        if (corner != null || distance(s, at.point) > at.reach * 0.35) corner = at.point
    }

    override fun up(at: Aim) {
        val s = start ?: return
        start = null
        val framed = corner != null
        corner = null
        if (!framed) {
            if (!rested) tap(at)
            return
        }
        val e = at.point
        val touches = e.x < s.x
        take(add = true) {
            put("box", JSONArray().put(s.x).put(s.y).put(e.x).put(e.y))
            put("mode", if (touches) "touch" else "inside")
        }
    }

    private fun tap(at: Aim) {
        val away = host.canvas.layersAway
        tools.ask(passing = false, { it.pickAt(at.point.x, at.point.y, at.reach, away).getOrThrow() }) { r ->
            val h = r.getOrNull()?.optJSONArray("hits")?.optJSONObject(0)?.optString("h")?.takeIf { it.isNotBlank() }
            when {
                h == null -> card.setInfo(word(R.string.tool_nothing_here))
                h in chosen -> set(chosen - h)
                else -> {
                    newest = h
                    set(chosen + h)
                }
            }
        }
    }

    private fun like() {
        val h = newest?.takeIf { it in chosen } ?: chosen.lastOrNull()
        if (h == null) card.setInfo(word(R.string.tool_like_first)) else take(add = true) { put("like", h) }
    }

    /** The objects that the core finds join those that are chosen. */
    fun take(add: Boolean, ask: JSONObject.() -> Unit) {
        val away = host.canvas.layersAway
        host.work({ host.canvas.core?.select(away, ask)?.getOrThrow() ?: throw IllegalStateException() }) { r ->
            if (tools.active !== this) return@work
            r.onSuccess {
                val found = handles(it, "handles")
                val locked = it.optInt("locked")
                if (found.isNotEmpty()) newest = found.last()
                set(if (add) chosen + found else found)
                card.setInfo(if (locked > 0) word(R.string.tool_locked, locked) else if (found.isEmpty()) word(R.string.tool_nothing_here) else "")
            }.onFailure { card.setInfo(DrawingEditor.message(it)) }
        }
    }

    private fun set(all: Collection<String>) {
        val list = all.toList()
        chosen.clear()
        chosen += list
        tell()
    }

    /** The sheet, the card and the panel show what is chosen now. */
    private fun tell(note: String = "") {
        host.canvas.chosen = chosen.toSet()
        card.setTitle(title())
        about = null
        val asked = chosen.toList()
        if (asked.isEmpty()) {
            card.setInfo(note)
            if (panelOpen) host.closePanel()
            return
        }
        host.work({ host.canvas.core?.select(emptySet()) { put("handles", JSONArray(asked)) }?.getOrThrow() ?: throw IllegalStateException() }) { r ->
            if (tools.active !== this || asked != chosen.toList()) return@work
            about = r.getOrNull()
            // what an edit of somebody else took away is not chosen any more
            val there = about?.let { handles(it, "handles").toSet() }.orEmpty()
            if (r.isSuccess && there.size < chosen.size && chosen.retainAll(there)) {
                val locked = about?.optInt("locked") ?: 0
                tell(if (locked > 0) word(R.string.tool_locked, locked) else "")
                return@work
            }
            card.setInfo(note.ifEmpty { sums().joinToString(" · ") { "${it.first}: ${it.second}" } })
            if (panelOpen) openPanel()
        }
    }

    private fun sums(): List<Pair<String, String>> = listOfNotNull(
        about?.optDouble("length")?.takeIf { it.isFinite() }?.let { word(R.string.ed_m_length) to look.length(it) },
        about?.optDouble("area")?.takeIf { it.isFinite() }?.let { word(R.string.ed_m_area) to look.area(it) },
    )

    override fun drop() {
        tools.dropTouch()
        start = null
        corner = null
    }

    override fun draw(pen: SheetPen) {
        val (a, b) = (start ?: return) to (corner ?: return)
        pen.frame(a, b, if (b.x < a.x) SheetPen.Tone.TOUCH else SheetPen.Tone.INSIDE)
    }

    // ---- the panel

    override fun changed() {
        if (chosen.isNotEmpty()) tell()
    }

    override fun panelGone() {
        if (!panelOpen) return
        panelOpen = false
        showCard()
        card.setInfo(sums().joinToString(" · ") { "${it.first}: ${it.second}" })
    }

    override fun back() {
        if (panelOpen) host.closePanel() else super.back()
    }

    private fun openPanel() {
        val sc = tools.panel(counted()) { openPanel() }
        panelOpen = true
        val types = about?.optJSONObject("by_type")
        types?.keys()?.asSequence()?.map { it to types.optInt(it) }?.sortedByDescending { it.second }?.toList()?.let { list ->
            sc.addView(look.row(word(R.string.tool_group_types), list.joinToString(", ") { "${look.type(it.first)} ${it.second}" }))
        }
        sums().forEach { (k, v) -> sc.addView(look.row(k, v)) }
        fun button(@StringRes label: Int, danger: Boolean = false, act: () -> Unit) =
            sc.addView(CadUi.pill(host.screen, word(label), if (danger) CadUi.Look.DANGER else CadUi.Look.NORMAL, ButtonGlyphs.of(label), act))
        sc.newGroup()
        button(R.string.ed_move) { carry(R.string.ed_move, "move") }
        button(R.string.ed_copy) { carry(R.string.ed_copy, "clone") }
        button(R.string.ed_rotate) { ask(R.string.ed_rotate, "rotate", number("deg", R.string.ed_deg, "90"), point("about", R.string.ed_about)) }
        button(R.string.ed_scale) { ask(R.string.ed_scale, "scale", number("factor", R.string.ed_factor, "2"), point("about", R.string.ed_about)) }
        button(R.string.ed_mirror) { chosen.toList().let { who -> tools.open(MirrorTool(tools, who) { reply -> again(who, reply) }) } }
        button(R.string.tool_join) { ask(R.string.tool_join, "join", number("gap", R.string.tool_gap, "0")) }
        button(R.string.ed_explode) { change(R.string.ed_explode, "explode") }
        sc.newGroup()
        button(R.string.ed_set_layer) { askLayer() }
        button(R.string.ed_set_color) { look.askColor { change(R.string.ed_set_color, "set_color", it) } }
        button(R.string.ed_set_linetype) { look.askLinetype { change(R.string.ed_set_linetype, "set_linetype", JSONObject().put("name", it)) } }
        button(R.string.ed_set_lineweight) { ask(R.string.ed_set_lineweight, "set_lineweight", FormField("value", word(R.string.ed_lweight), FormField.Kind.INT, "-1")) }
        button(R.string.ed_make_block) { askBlock() }
        sc.newGroup()
        button(R.string.tool_like) { like() }
        button(R.string.ed_delete, danger = true) { change(R.string.ed_delete, "delete") }
        button(R.string.ed_close) { host.closePanel() }
    }

    private fun number(key: String, @StringRes label: Int, first: String) = FormField(key, word(label), FormField.Kind.NUMBER, first)

    private fun point(key: String, @StringRes label: Int) = FormField(key, word(label), FormField.Kind.POINT)

    private fun ask(@StringRes label: Int, action: String, vararg fields: FormField) =
        host.ask(word(label), fields.toList(), word(R.string.ed_apply)) { p ->
            if (action == "join" && p.optDouble("gap", 0.0) == 0.0) p.remove("gap")
            change(label, action, p)
        }

    private fun askLayer() {
        val names = look.layers
        AlertDialog.Builder(host.screen)
            .setTitle(word(R.string.ed_set_layer))
            .setAdapter(CadUi.dialogItems(host.screen, names)) { _, i -> change(R.string.ed_set_layer, "set_layer", JSONObject().put("layer", names[i])) }
            .setNeutralButton(word(R.string.ed_layer_add)) { _, _ -> ask(R.string.ed_set_layer, "set_layer", FormField("layer", word(R.string.ed_f_layer), FormField.Kind.TEXT)) }
            .setNegativeButton(word(R.string.s0134), null)
            .show()
    }

    private fun askBlock() = host.ask(word(R.string.ed_make_block), listOf(FormField("name", word(R.string.ed_block_name), FormField.Kind.TEXT)), word(R.string.ed_make_block)) { p ->
        val who = chosen.toList()
        val name = p.optString("name").trim()
        if (name.isNotEmpty()) run(R.string.ed_make_block) { it.makeBlock(name, who) }
    }

    private fun change(@StringRes label: Int, action: String, params: JSONObject = JSONObject()) {
        val who = chosen.toList()
        run(label) { it.change(who, action, params) }
    }

    /** One edit of them all; what came of it is chosen afterwards. */
    private fun run(@StringRes label: Int, what: (DrawingEditor) -> Result<JSONObject>) {
        host.change(word(label), then = { reply ->
            val left = reply.optInt("left")
            if (left > 0) host.say(word(R.string.tool_group_left, left))
            set(remaining(chosen, reply))
        }, failed = { card.setInfo(it) }, what = what)
    }

    private fun carry(@StringRes label: Int, action: String) {
        val who = chosen.toList()
        tools.open(CarryTool(tools, who, label, action) { reply -> again(who, reply) })
    }

    /** Back from a tool that had the finger in between. */
    private fun again(who: List<String>, reply: JSONObject?) =
        tools.open(GroupTool(tools, if (reply == null) who else remaining(who, reply), look))

    companion object {
        fun handles(reply: JSONObject, key: String): List<String> = reply.optJSONArray(key)?.let { a -> List(a.length()) { a.optString(it) } }.orEmpty()

        /** What of [who] is there after an edit, or what came in their place: copies, a block, the parts of what was taken apart. */
        fun remaining(who: Collection<String>, reply: JSONObject): List<String> {
            val gone = handles(reply, "deleted").toSet()
            val made = handles(reply, "created")
            return if (gone.isEmpty() && made.isNotEmpty()) made else who.filter { it !in gone } + made
        }
    }
}

/** A finger carries objects, or two taps say from where to where; the numbers can be typed. A copy can be put down many times over. */
class CarryTool(
    tools: SheetTools, private val who: List<String>, @StringRes private val label: Int, private val action: String, private val after: (JSONObject?) -> Unit,
) : SheetTool(tools) {
    private var by = Point2(0.0, 0.0)
    private var drag = Point2(0.0, 0.0)
    private var count = 1

    override fun open() {
        host.canvas.chosen = who.toSet()
        val fields = listOf(LivePanel.Field("dx", word(R.string.ed_dx), 0.0), LivePanel.Field("dy", word(R.string.ed_dy), 0.0))
        show(
            word(label), word(R.string.live_2d_hint),
            if (action == "clone") fields + LivePanel.Field("count", word(R.string.ed_count), 1.0, 0) else fields,
            onTyped = { key, v ->
                when {
                    v == null -> Unit
                    key == "count" -> count = v.toInt().coerceIn(1, 500)
                    else -> {
                        by = if (key == "dx") Point2(v, by.y) else Point2(by.x, v)
                        told()
                    }
                }
            },
            apply = { apply() },
        )
        // the canvas carries what is moved: the same finger as for one object
        host.canvas.hold(null)
        host.canvas.startMove(object : DxfCanvasView.MoveListener {
            override fun onMoveProgress(dx: Double, dy: Double) {
                card.stopTyping()
                drag = Point2(dx, dy)
                told()
            }

            override fun onMoveBy(dx: Double, dy: Double) {
                card.stopTyping()
                drag = Point2(0.0, 0.0)
                by = Point2(by.x + dx, by.y + dy)
                told()
            }
        }, who.toSet())
        told()
    }

    private fun told() {
        val (x, y) = by.x + drag.x to by.y + drag.y
        card.setValue("dx", x)
        card.setValue("dy", y)
        card.setInfo(word(R.string.live_2d_info, LivePanel.format(Math.hypot(x, y), 3)))
        host.canvas.setMoveShift(by.x, by.y)
    }

    override fun closed() = host.canvas.stopMove()

    private fun apply() {
        val d = by
        if (d.x == 0.0 && d.y == 0.0) return
        val p = JSONObject().put("dx", d.x).put("dy", d.y)
        if (action == "clone") p.put("count", count)
        host.change(word(label), then = { reply ->
            tools.close()
            after(reply)
        }, failed = { card.setInfo(it) }) { it.change(who, action, p) }
    }

    override fun back() {
        tools.close()
        after(null)
    }

    override fun down(at: Aim) = Unit
    override fun move(at: Aim) = Unit
    override fun up(at: Aim) = Unit
    override fun drop() = Unit
}
