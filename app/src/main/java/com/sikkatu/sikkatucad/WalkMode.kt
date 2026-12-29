// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.view.KeyEvent
import android.view.View
import android.widget.FrameLayout
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity
import com.sikkatu.sikkatucad.databinding.ActivityViewer3dBinding
import org.json.JSONObject

/**
 * "Walk": the model as a person sees it who goes up to the house, in at the door, up the stairs and from room to room. The bars
 * of the viewer make room for a pad, the storeys and the rooms; where one is stands above. The moving itself is in [Walker].
 */
class WalkMode(private val screen: AppCompatActivity, private val b: ActivityViewer3dBinding, private val host: Host) {

    interface Host {
        val session: Long
        val loaded: Viewer3dLoader.Loaded?
        fun work(job: () -> Unit)
        fun tell(message: String)

        /** Whether an element is on the screen. */
        fun shown(id: Int): Boolean

        /** The bars at the bottom, the cut and the panels are those of a walk ([on]) or of the viewer again. */
        fun walks(on: Boolean)
    }

    /** A walk is under way, or is being prepared. */
    var on = false
        private set

    private var plan: WalkPlan? = null
    private var of: Viewer3dLoader.Loaded? = null
    private var rooms: WalkRooms? = null
    private var turn = 0
    private val held = HashSet<Int>()

    init {
        b.walkPad.onPush = { ahead, aside -> b.glView.stride(ahead, aside) }
        b.btnWalkOut.setOnClickListener { stop() }
        b.btnWalkStorey.setOnClickListener { chooseStorey() }
        b.btnWalkRooms.setOnClickListener { chooseRoom() }
        b.btnWalkThrough.setOnClickListener { through(!b.btnWalkThrough.isActivated) }
        b.glView.onWalk = ::tellPlace
        b.glView.onNoWay = { host.tell(screen.getString(R.string.walk_no_way)) }
        b.glView.onLow = { host.tell(screen.getString(R.string.walk_low, AppLanguage.formatNumber(it, 2))) }
        for ((v, tip) in listOf(b.btnWalkOut to R.string.tip_walk_out, b.btnWalkStorey to R.string.tip_walk_storey, b.btnWalkRooms to R.string.tip_walk_rooms, b.btnWalkThrough to R.string.tip_walk_through)) {
            CadUi.tip(v, screen.getString(tip))
        }
    }

    fun start() {
        if (on) return
        on = true
        host.walks(true)
        b.walkBar.visibility = View.VISIBLE
        through(false)
        prepare(hint = true)
    }

    fun stop() {
        if (!on) return
        on = false
        turn++
        plan = null
        rooms = null
        told = null
        held.clear()
        b.glView.stopWalking()
        b.walkBar.visibility = View.GONE
        b.walkPad.visibility = View.GONE
        b.walkPlace.visibility = View.GONE
        host.walks(false)
    }

    /** The model was made anew by an edit: one goes on where one stands. */
    fun modelChanged() {
        if (on) prepare(hint = false)
    }

    private fun prepare(hint: Boolean) {
        val l = host.loaded ?: return
        val now = ++turn
        val sid = host.session
        b.glView.cameraPose(l.mesh.centre) { pose ->
            host.work {
                val p = WalkPlan.of(l.mesh, l.groups, host::shown, pose.azimuthDeg)
                screen.runOnUiThread {
                    if (screen.isDestroyed || now != turn || host.loaded !== l) return@runOnUiThread
                    plan = p
                    of = l
                    b.glView.walk(p)
                    b.walkPad.visibility = View.VISIBLE
                    b.btnWalkStorey.visibility = if (p.storeys.size > 1) View.VISIBLE else View.GONE
                    layout()
                    if (hint) host.tell(screen.getString(R.string.walk_hint))
                }
                // the names of the rooms take longer on a large model, and one can walk without them
                val r = CadBridge.call(sid, JSONObject().put("op", "rooms").put("max_reply_bytes", 0)).map(WalkRooms::parse).getOrNull()
                screen.runOnUiThread {
                    if (screen.isDestroyed || now != turn) return@runOnUiThread
                    rooms = r
                    b.btnWalkRooms.visibility = if (r?.all.isNullOrEmpty()) View.GONE else View.VISIBLE
                    told?.let { at -> if (b.bannerText.visibility != View.VISIBLE) tellPlace(at) }
                }
            }
        }
    }

    /** The pad stands above the bar at the bottom, or above the card of what is selected. */
    fun layout() {
        for (v in listOf(b.walkPad)) {
            val lp = v.layoutParams as FrameLayout.LayoutParams
            val want = b.bottomArea.height + CadUi.dp(screen, 16)
            if (lp.bottomMargin != want) {
                lp.bottomMargin = want
                v.layoutParams = lp
            }
        }
    }

    private fun through(yes: Boolean) {
        b.btnWalkThrough.isActivated = yes
        b.btnWalkThrough.isSelected = yes
        b.btnWalkThrough.setBackgroundColor(if (yes) screen.getColor(R.color.accent) and 0x59FFFFFF else 0)
        b.glView.throughWalls(yes)
    }

    // ---- where one is

    private var told: DoubleArray? = null

    private fun tellPlace(at: DoubleArray) {
        // who walks knows how
        if (told != null && b.bannerText.text.toString() == screen.getString(R.string.walk_hint)) b.bannerText.visibility = View.GONE
        told = at
        val p = plan ?: return
        val c = of?.mesh?.centre ?: return
        val room = rooms?.at(at[0] + c[0], at[1] + c[1], at[2] + c[2])
        val inside = room != null || p.world.floors.any { at[0] > it[0] && at[1] > it[1] && at[0] < it[2] && at[1] < it[3] }
        val storey = if (inside) p.storeyAt(at[2])?.name?.ifBlank { null } else screen.getString(R.string.walk_outside)
        val words = listOfNotNull(storey, room?.let(::words)).joinToString(" · ")
        b.walkPlace.text = words
        b.walkPlace.visibility = if (words.isEmpty() || !on) View.GONE else View.VISIBLE
    }

    private fun words(r: WalkRooms.Room): String =
        "${r.name.ifBlank { screen.getString(R.string.walk_room) }}, ${AppLanguage.formatNumber(r.area, 1)} ${screen.getString(R.string.scale_unit_m)}²"

    private fun chooseStorey() {
        val p = plan ?: return
        // from above, as the storeys lie
        val rows = p.storeys.asReversed()
        choose(R.string.walk_storey, rows.map { it.name.ifBlank { "—" } }) { i -> go(rows[i].floor) }
    }

    private fun chooseRoom() {
        val all = rooms?.all ?: return
        val c = of?.mesh?.centre ?: return
        choose(R.string.walk_rooms, all.map { r -> listOf(words(r), r.storey).filter { it.isNotBlank() }.joinToString(" · ") }) { i ->
            val r = all[i]
            go(r.floor - c[2], doubleArrayOf(r.at[0] - c[0], r.at[1] - c[1]))
        }
    }

    private fun go(floor: Double, near: DoubleArray? = null) = b.glView.standOn(floor - BELOW, floor + ABOVE, near) { host.tell(screen.getString(R.string.walk_no_floor)) }

    private fun choose(title: Int, names: List<String>, then: (Int) -> Unit) {
        AlertDialog.Builder(screen).setTitle(title).setAdapter(CadUi.dialogItems(screen, names)) { _, i -> then(i) }.setNegativeButton(R.string.s0134, null).show()
    }

    // ---- a keyboard: the arrows or W, A, S, D; Q and E turn the head, and so do the arrows to the sides

    fun key(code: Int, down: Boolean): Boolean {
        if (!on || code !in KEYS) return false
        if (down) held += code else held -= code
        fun any(vararg k: Int) = k.any { it in held }
        fun way(plus: Boolean, minus: Boolean) = (if (plus) 1f else 0f) - (if (minus) 1f else 0f)
        b.glView.stride(
            way(any(KeyEvent.KEYCODE_W, KeyEvent.KEYCODE_DPAD_UP), any(KeyEvent.KEYCODE_S, KeyEvent.KEYCODE_DPAD_DOWN)),
            way(any(KeyEvent.KEYCODE_D), any(KeyEvent.KEYCODE_A)),
            way(any(KeyEvent.KEYCODE_E, KeyEvent.KEYCODE_DPAD_RIGHT), any(KeyEvent.KEYCODE_Q, KeyEvent.KEYCODE_DPAD_LEFT)),
        )
        return true
    }

    private companion object {
        /** A floor lies between these round the height of its storey: under a screed, or on a slab above it. */
        const val BELOW = 0.35
        const val ABOVE = 0.45
        val KEYS = setOf(
            KeyEvent.KEYCODE_W, KeyEvent.KEYCODE_A, KeyEvent.KEYCODE_S, KeyEvent.KEYCODE_D, KeyEvent.KEYCODE_Q, KeyEvent.KEYCODE_E,
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
        )
    }
}
