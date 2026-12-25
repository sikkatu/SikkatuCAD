// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.app.Activity
import android.widget.FrameLayout
import androidx.annotation.StringRes
import org.json.JSONObject

/** What the parts of the main screen that live in files of their own ([UnderlayPanel], [AnswerPanel]) ask of it. */
interface SheetHost {
    val screen: Activity
    val canvas: DxfCanvasView

    /** What lies over the sheet: cards and strips. */
    val over: FrameLayout

    /** The side panel, empty, under [title]; [again] fills it anew when the drawing under it changes. */
    fun panel(title: String, again: () -> Unit): SideColumn

    fun closePanel()

    /** Brings [area] of the drawing to the middle of what the panel leaves of the sheet; on a phone that is too little, and the panel goes. */
    fun showPlace(area: RectBounds)

    /** The line at the bottom of the screen. */
    fun say(text: String)

    /** Does [task] on the thread that works for the drawing; [then] gets what came of it on the screen, if it is there. */
    fun <T> work(task: () -> T, then: (Result<T>) -> Unit)

    fun ask(title: String, fields: List<FormField>, ok: String, onOk: (JSONObject) -> Unit)

    /**
     * One edit of the drawing, named [label] in the line at the bottom; [then] gets the reply once the sheet shows it.
     * [select]: the panel of what was edited comes back, else that of the tools.
     */
    fun edit(label: String, select: Boolean = true, then: (JSONObject) -> Unit = {}, what: (DrawingEditor) -> Result<JSONObject>)

    /** A finger carries the object [handle] ([Carry]); "Apply" is one edit. */
    fun carry(handle: String, how: Carry)

    /** The panel with everything an object of a drawing has, whatever it is of a sketch. */
    fun openAsObject(handle: String)

    /** Nothing is picked any more, and its panel goes. */
    fun letGo()

    /** A finger draws a shape of [kind] that is not for the drawing: [then] gets its points; null: the person left it. */
    fun draw(kind: String, words: DrawWords, then: (List<Point2>?) -> Unit)

    /** The next touch of the sheet is a place for [then], under the words [hint]; null: the person left it. */
    fun askPlace(hint: String, then: (Point2?) -> Unit)

    /** The card with the numbers of a move, at the bottom of the sheet. */
    val live: LivePanel

    /** A move of something on the sheet began or ended: the buttons over it follow. */
    fun modeChanged()

    /** Whatever else a finger did on the sheet is put away, and so is the panel at the side. */
    fun makeRoom()

    /** An edit named [label] that opens no panel: [then] gets the reply once the sheet shows it, [failed] why there is none. */
    fun change(label: String, then: (JSONObject) -> Unit = {}, failed: (String) -> Unit = {}, what: (DrawingEditor) -> Result<JSONObject>)
}

/**
 * The words of a shape that is drawn to say something and not to be added: the button that takes it, and what to do. [snaps]:
 * the finger is drawn to the ends of the lines on the sheet, as when it draws one.
 */
class DrawWords(@StringRes val confirm: Int, val prompts: Map<DrawTool.Prompt, Int>, val snaps: Boolean = false)

/**
 * What a finger carries over the sheet: the edit that comes of it ([action] with `dx` and `dy` and what is in [params]),
 * the objects [parts] that go along, the step [grid] of the finger, and where the ghost stands at first.
 */
class Carry(@StringRes val label: Int, val action: String, val params: JSONObject = JSONObject(), val parts: Set<String> = emptySet(), val grid: Double = 0.0, val first: Point2 = Point2(0.0, 0.0))
