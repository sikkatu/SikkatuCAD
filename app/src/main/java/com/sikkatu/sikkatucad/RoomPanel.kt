// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.widget.TextView
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog
import org.json.JSONArray
import org.json.JSONObject

/**
 * A room of a house sketch as one thing: its outline with its name, its doors and its windows. They are objects of their
 * own in the file, and a room that was moved by its outline alone left them behind and had no name any more.
 * [askName] is the dialog with the names of rooms.
 */
class RoomPanel(private val host: SheetHost, private val askName: ((String, String) -> Unit) -> Unit) {

    private fun say(@StringRes id: Int, vararg args: Any): String = host.screen.getString(id, *args)

    private fun whole(vararg more: Pair<String, Any>) = JSONObject().put("with_parts", true).apply { more.forEach { (k, v) -> put(k, v) } }

    private fun xy(p: Point2) = JSONArray().put(p.x).put(p.y)

    /** [units] are those of the drawing: a sketch of the app is in millimetres, one of another program need not be. */
    fun open(room: HouseSketch.Room, units: String?, again: () -> Unit) {
        val metre = (ScaleBar.mmPerUnit(units) ?: 1.0) / 1000.0
        val grid = HouseSketch.gridOf(units)
        val sc = host.panel(if (room.name.isEmpty()) say(R.string.sk_room_no_name) else say(R.string.sk_room_named, room.name), again)
        val box = room.box
        sc.addView(line(say(R.string.sk_storey_n, room.storey) + " · " + say(R.string.sk_area, AppLanguage.formatNumber(room.areaM2, 1))))
        sc.addView(line(say(R.string.sk_room_size, DrawingUnits.number((box.maxX - box.minX) * metre, 2), DrawingUnits.number((box.maxY - box.minY) * metre, 2))))
        sc.newGroup()
        val named = room.name.isNotEmpty()
        sc.addView(button(R.string.sk_room_rename, if (named) CadUi.Look.NORMAL else CadUi.Look.PRIMARY) {
            askName { kind, name ->
                host.edit(say(R.string.sk_room_rename)) { it.edit(room.handle, "sketch_name", JSONObject().put("kind", kind).put("name", name)) }
            }
        })
        sc.addView(button(R.string.sk_room_move) {
            host.carry(room.handle, Carry(R.string.sk_room_move, "move", whole(), room.parts, grid))
        })
        sc.addView(button(R.string.sk_room_copy) {
            // the copy stands beside the room at first: on the room itself nobody would see it
            host.carry(room.handle, Carry(R.string.sk_room_copy, "clone", whole(), room.parts, grid, HouseSketch.onGrid(Point2(box.maxX - box.minX, 0.0), grid)))
        })
        sc.addView(button(R.string.sk_room_turn) { askTurn(room, grid) })
        sc.addView(button(R.string.sk_room_mirror) { askMirror(room) })
        sc.newGroup()
        sc.addView(button(R.string.sk_room_delete, CadUi.Look.DANGER) {
            host.edit(say(R.string.sk_room_delete), select = false) { it.edit(room.handle, "delete", whole()) }
        })
        sc.addView(button(R.string.sk_room_outline) { host.openAsObject(room.handle) })
        sc.addView(button(R.string.ed_close) { host.letGo() })
    }

    private fun line(text: String) = TextView(host.screen).apply {
        this.text = text
        textSize = 14f
        CadUi.darkText(this)
        setPadding(0, CadUi.dp(context, 2), 0, CadUi.dp(context, 2))
    }

    private fun button(@StringRes label: Int, look: CadUi.Look = CadUi.Look.NORMAL, onClick: () -> Unit) =
        CadUi.pill(host.screen, say(label), look, ButtonGlyphs.of(label), onClick)

    private fun choose(@StringRes title: Int, items: List<Pair<String, () -> Unit>>) {
        AlertDialog.Builder(host.screen)
            .setTitle(say(title))
            .setAdapter(CadUi.dialogItems(host.screen, items.map { it.first })) { _, i -> items[i].second() }
            .setNegativeButton(say(R.string.s0134), null)
            .show()
    }

    private fun askTurn(room: HouseSketch.Room, grid: Double) {
        val turn = { degrees: Double ->
            val p = whole("deg" to degrees, "about" to xy(HouseSketch.turnCentre(room.box, grid)))
            host.edit(say(R.string.sk_room_turn)) { it.edit(room.handle, "rotate", p) }
        }
        choose(R.string.sk_room_turn, listOf(
            say(R.string.sk_turn_left) to { turn(90.0) },
            say(R.string.sk_turn_right) to { turn(-90.0) },
            say(R.string.sk_turn_half) to { turn(180.0) },
            say(R.string.sk_turn_other) to {
                host.ask(say(R.string.sk_room_turn), listOf(FormField("deg", say(R.string.ed_deg), FormField.Kind.NUMBER, "45")), say(R.string.ed_apply)) { turn(it.optDouble("deg")) }
            },
        ))
    }

    private fun askMirror(room: HouseSketch.Room) {
        val c = room.box.let { Point2((it.minX + it.maxX) / 2, (it.minY + it.maxY) / 2) }
        val mirror = { other: Point2 ->
            host.edit(say(R.string.sk_room_mirror)) { it.edit(room.handle, "mirror", whole("p1" to xy(c), "p2" to xy(other), "keep" to false)) }
        }
        choose(R.string.sk_room_mirror, listOf(
            say(R.string.sk_mirror_across) to { mirror(Point2(c.x, c.y + 1000)) },
            say(R.string.sk_mirror_down) to { mirror(Point2(c.x + 1000, c.y)) },
        ))
    }

    /**
     * The storey [from] again on another one: the rooms with their names, and their doors and windows when these are
     * wanted. [taken] are the storeys with something on them: what is there goes only when the person says so.
     */
    fun askCopyStorey(from: Int, taken: Set<Int>, then: (Int) -> Unit) {
        val others = (1..HouseSketch.STOREYS).filter { it != from }
        val best = others.firstOrNull { it > from && it !in taken } ?: others.firstOrNull { it !in taken } ?: others.first()
        val order = listOf(best) + (others - best)
        val fields = listOf(
            FormField("to", say(R.string.sk_copy_to), FormField.Kind.CHOICE, "$best", options = order.map { "$it" }, labels = order.map { say(R.string.sk_storey_n, it) }),
            FormField("openings", say(R.string.sk_copy_openings), FormField.Kind.FLAG, "true"),
        )
        host.ask(say(R.string.sk_copy_storey_title, from), fields, say(R.string.ed_copy)) { p ->
            val to = p.optString("to").toInt()
            val copy = { replace: Boolean ->
                val params = JSONObject().put("from", from).put("to", to).put("openings", p.optBoolean("openings", true)).put("replace", replace)
                host.edit(say(R.string.sk_copy_storey), select = false, then = { reply ->
                    then(to)
                    val left = reply.optInt("doors_left")
                    host.say(say(R.string.sk_copied, from, to) + if (left > 0) " " + say(R.string.sk_copied_doors_left) else "")
                }) { it.editLayerTable("sketch_copy_storey", params) }
            }
            if (to !in taken) {
                copy(false)
                return@ask
            }
            AlertDialog.Builder(host.screen)
                .setTitle(say(R.string.sk_copy_storey))
                .setMessage(say(R.string.sk_copy_replace_ask, to))
                .setPositiveButton(say(R.string.sk_copy_replace)) { _, _ -> copy(true) }
                .setNegativeButton(say(R.string.s0134), null)
                .show()
        }
    }
}
