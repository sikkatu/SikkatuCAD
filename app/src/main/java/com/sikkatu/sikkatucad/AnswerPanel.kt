// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.annotation.StringRes
import androidx.appcompat.app.AlertDialog

/**
 * The answer to a sheet of plans, for the person: stars for every variant, the one to build, remarks, also at a place of
 * the plan. What is given shows on the sheet too, and stays when the sheet is closed; [send] hands it to Sikkatu, [share]
 * to any other app.
 */
class AnswerPanel(
    private val host: SheetHost,
    private val drafts: AnswerDrafts,
    private val send: (PlanSheet, SheetAnswer) -> Unit,
    private val share: (PlanSheet, SheetAnswer) -> Unit,
) {
    private var sheet: PlanSheet? = null
    private var answer = SheetAnswer()
    private var strip: View? = null

    private fun say(@StringRes id: Int, vararg args: Any): String = host.screen.getString(id, *args)

    /** [doc] is on the sheet now: when Sikkatu asks with it, a strip under it says so. */
    fun on(doc: DxfDocument?) {
        strip?.let { host.over.removeView(it) }
        strip = null
        sheet = doc?.let { PlanSheet.of(it) }
        val s = sheet ?: return
        answer = SheetAnswer()
        host.work({ drafts.of(s.run) }) { read ->
            if (sheet !== s) return@work
            read.onSuccess { answer = it }
            show()
        }
    }

    val isAsked: Boolean get() = sheet != null

    /** Something lies over the strip or needs its place, or does not any more. */
    fun covered(by: Boolean) {
        strip?.visibility = if (by) View.GONE else View.VISIBLE
    }

    /** The strip and the marks over the sheet say what the answer is now. */
    private fun show() {
        val s = sheet ?: return
        host.canvas.notes = AnswerMarks(s, answer, say(R.string.an_chosen))
        strip?.let { host.over.removeView(it) }
        val seen = strip?.visibility ?: View.VISIBLE
        strip = CadUi.strip(host.over, state(), say(R.string.an_answer), ButtonGlyphs.of(R.string.an_answer)) { open() }.apply { visibility = seen }
    }

    private fun state(): String = when {
        answer.isEmpty -> say(R.string.an_asked)
        answer.sent -> say(R.string.an_state_sent)
        else -> say(R.string.an_state_draft)
    }

    private fun change(a: SheetAnswer, again: Boolean = true) {
        val s = sheet ?: return
        answer = a
        show()
        host.work({ drafts.put(s.run, a) }) { done -> done.onFailure { host.say(it.message.orEmpty()) } }
        if (again) open()
    }

    /** It lies where Sikkatu reads it. */
    fun sent() = change(answer.copy(sent = true))

    // ---- the panel

    fun open() {
        val s = sheet ?: return
        val sc = host.panel(say(R.string.an_title)) { open() }
        sc.addView(text(say(R.string.an_how), 13f, secondary = true))
        s.variants.forEach { sc.addView(cardOf(it)) }
        if (answer.notes.isNotEmpty()) sc.addView(text(say(R.string.an_notes), 14f))
        answer.notes.forEachIndexed { i, n ->
            sc.addView(CadUi.listRow(host.screen, "${i + 1}. ${AnswerWords.place(n.place, ::saying)}: ${n.text}") { editNote(i) })
        }
        sc.newGroup()
        sc.addView(button(R.string.an_note_add) { addNote() })
        if (!answer.isEmpty) sc.addView(text(state(), 13f, secondary = true))
        sc.newGroup()
        sc.addView(button(R.string.an_send, CadUi.Look.PRIMARY) { hand(send) })
        sc.addView(button(R.string.an_share) { hand(share) })
    }

    private fun saying(id: Int, args: Array<Any>): String = host.screen.getString(id, *args)

    private fun hand(how: (PlanSheet, SheetAnswer) -> Unit) {
        val s = sheet ?: return
        if (answer.isEmpty) host.say(say(R.string.an_nothing)) else how(s, answer)
    }

    private fun cardOf(v: PlanSheet.Variant): View {
        val c = host.screen
        val chosen = answer.choice == v.id
        val pills = FlowLayout(c).apply {
            hGap = CadUi.dp(c, 6)
            vGap = CadUi.dp(c, 6)
            setPadding(0, CadUi.dp(c, 6), 0, 0)
        }
        pills.addView(button(if (chosen) R.string.an_chosen else R.string.an_choose, if (chosen) CadUi.Look.PRIMARY else CadUi.Look.NORMAL) { change(answer.choosing(v.id)) })
        pills.addView(button(R.string.an_remark) { askRemark(v) })
        pills.addView(button(R.string.an_show) {
            host.closePanel()
            // the row of buttons and the strip lie over the top and the bottom of the sheet
            val room = v.area.height * 0.08
            host.canvas.showArea(v.area.copy(minY = v.area.minY - room, maxY = v.area.maxY + room))
        })
        val views = listOfNotNull(
            text(v.title, 15f),
            stars(v),
            answer.remarks[v.id]?.let { text(it, 13f) },
            pills,
        )
        return CadUi.frame(c, *views.toTypedArray())
    }

    private fun stars(v: PlanSheet.Variant): View = LinearLayout(host.screen).apply {
        orientation = LinearLayout.HORIZONTAL
        val given = answer.scores[v.id] ?: 0
        val side = CadUi.dp(context, 40)
        for (n in 1..5) {
            addView(ImageView(context).apply {
                setImageResource(if (n <= given) R.drawable.ic_star_full else R.drawable.ic_star)
                imageTintList = context.getColorStateList(if (n <= given) R.color.accent else R.color.panelTextSecondary)
                scaleType = ImageView.ScaleType.CENTER
                contentDescription = say(R.string.an_star, v.title, n)
                isClickable = true
                isFocusable = true
                isSelected = n <= given
                setOnClickListener { change(answer.scoring(v.id, n)) }
            }, LinearLayout.LayoutParams(side, side))
        }
    }

    private fun text(words: String, size: Float, secondary: Boolean = false) = TextView(host.screen).apply {
        text = words
        textSize = size
        CadUi.darkText(this, secondary)
        setPadding(0, CadUi.dp(context, 4), 0, CadUi.dp(context, 4))
    }

    private fun button(@StringRes label: Int, look: CadUi.Look = CadUi.Look.NORMAL, onClick: () -> Unit) =
        CadUi.pill(host.screen, say(label), look, ButtonGlyphs.of(label), onClick)

    // ---- remarks

    private fun askRemark(v: PlanSheet.Variant) {
        val field = FormField("text", say(R.string.an_text), FormField.Kind.TEXT, answer.remarks[v.id].orEmpty())
        host.ask(v.title, listOf(field), say(R.string.ed_apply)) { change(answer.remarking(v.id, it.optString("text"))) }
    }

    private fun addNote() {
        val s = sheet ?: return
        host.closePanel()
        host.askPlace(say(R.string.an_note_where)) { p ->
            if (p == null) return@askPlace
            val place = s.placeOf(p)
            host.ask(AnswerWords.place(place, ::saying), listOf(FormField("text", say(R.string.an_text), FormField.Kind.TEXT, "")), say(R.string.ed_add)) {
                val words = it.optString("text").trim()
                if (words.isEmpty()) open() else change(answer.noting(SheetAnswer.Note(place, p, words)))
            }
        }
    }

    private fun editNote(i: Int) {
        val n = answer.notes.getOrNull(i) ?: return
        AlertDialog.Builder(host.screen)
            .setTitle(AnswerWords.place(n.place, ::saying))
            .setMessage(n.text)
            .setPositiveButton(say(R.string.an_note_change)) { _, _ ->
                val field = FormField("text", say(R.string.an_text), FormField.Kind.TEXT, n.text)
                host.ask(AnswerWords.place(n.place, ::saying), listOf(field), say(R.string.ed_apply)) { change(answer.changing(i, it.optString("text"))) }
            }
            .setNeutralButton(say(R.string.s0359)) { _, _ -> change(answer.changing(i, "")) }
            .setNegativeButton(say(R.string.s0134), null)
            .show()
    }
}

/** The answer over the sheet: the stars and the choice beside the heading of a variant, a number at the place of a remark. */
class AnswerMarks(private val sheet: PlanSheet, private val answer: SheetAnswer, private val chosen: String) : SheetMarks {

    override fun on(screen: SheetScreen): List<SheetMark> {
        val size = 13f * screen.dp
        val heads = sheet.variants.mapNotNull { v ->
            val words = listOfNotNull(
                answer.scores[v.id]?.let { "\u2605".repeat(it) + "\u2606".repeat(5 - it) },
                chosen.takeIf { answer.choice == v.id },
            ).joinToString("  ")
            if (words.isEmpty()) return@mapNotNull null
            val (x, y) = screen.at(Point2(v.head.position.x, v.head.position.y + v.head.height / 2))
            val end = x + screen.rowWidth(v.head.text, v.head.height, v.head.width)
            SheetMark(end + 14f * screen.dp + screen.measure(words, size) / 2, y, words, size, SheetMark.Tone.ANSWER)
        }
        return heads + answer.notes.mapIndexed { i, n -> screen.at(n.at).let { (x, y) -> SheetMark(x, y, "${i + 1}", size, SheetMark.Tone.PLACE) } }
    }
}

/** An answer in sentences, in the language of the app. */
object AnswerWords {
    /** "Variant c1, storey 2, near "Kitchen"". */
    fun place(p: PlanSheet.Place, say: Say): String = listOfNotNull(
        say(R.string.an_w_variant, arrayOf(p.variant)),
        p.storey?.let { say(R.string.an_w_storey, arrayOf(it)) },
        p.near?.let { say(R.string.an_w_near, arrayOf(it)) },
    ).joinToString(", ")

    fun of(sheet: PlanSheet, a: SheetAnswer, say: Say): String = buildList {
        add(say(R.string.an_w_head, arrayOf(sheet.run)))
        a.choice?.let { add(say(R.string.an_w_choice, arrayOf(it))) }
        sheet.variants.forEach { v ->
            a.scores[v.id]?.let { add(say(R.string.an_w_score, arrayOf(v.id, it))) }
            a.remarks[v.id]?.let { add(say(R.string.an_w_remark, arrayOf(v.id, it))) }
        }
        a.notes.forEach { add(place(it.place, say) + ": " + it.text) }
    }.joinToString("\n")
}
