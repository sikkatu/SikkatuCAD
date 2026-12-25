// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import androidx.annotation.StringRes
import org.json.JSONArray
import org.json.JSONObject

/**
 * Editing of the open drawing (DXF / DWG) through its Rust session.
 *
 * Every change is one API request (`edit`, `add`, `undo`, ...); the screen is rebuilt from the `scene`
 * afterwards. No Kotlin document is changed in place: the session is the only truth, so what the user
 * sees, what is saved and what an agent reads through the API are the same drawing.
 * All methods block: call them from the worker thread, never from the UI thread.
 */
class DrawingEditor(val session: Long) {

    /** `status`: the cheap poll. [rev] is the number of the state the drawing is in: another number, another state. */
    data class Status(
        val rev: Long,
        val unsaved: Boolean,
        val canUndo: Boolean,
        val canRedo: Boolean,
        /** SHA-256 of the file as the session read it; null for a drawing made from nothing. */
        val sourceSha256: String? = null,
        /** The length or the time of the file under the session is not what it was: compare [sourceSha256] with its hash (С4.5). */
        val diskChanged: Boolean = false,
    )

    private fun request(op: String, build: JSONObject.() -> Unit = {}): Result<JSONObject> =
        CadBridge.call(session, JSONObject().put("op", op).put("session", session).apply(build))

    fun status(): Result<Status> = request("status").map { it.toStatus() }

    /** The properties and geometry of one entity: `{h, ty, layer, color, linetype, lineweight, geom, geom_editable, bbox}`. */
    fun get(handle: String): Result<JSONObject> = request("get") { put("handle", handle) }

    /**
     * What is under a touch (`pick_at`): `{hits:[{h, g, ty, layer, dist, bbox:[x0,y0,x1,y1], geom}]}`, nearest first;
     * [tolerance] is in drawing units. With [geom] each hit carries the shapes to outline (see [Picked]). Nothing on
     * the [hidden] layers answers, everything on the others does, whatever the file says of them: as on the screen.
     */
    fun pickAt(x: Double, y: Double, tolerance: Double, hidden: Set<String>, geom: Boolean = false): Result<JSONObject> = request("pick_at") {
        put("hidden_layers", JSONArray(hidden))
        put("x", x)
        put("y", y)
        put("tol", tolerance)
        if (geom) put("geom", true)
    }

    /**
     * Where a point near `(x, y)` is drawn to (`snap_at`): `{snap: {x, y, kind, h, dist}}`, or `{snap: null}` when nothing
     * is within [tolerance] (drawing units). [kind] is one of `end`, `intersection`, `mid`, `center`, `node`, `nearest`.
     * The [hidden] layers are those that the screen does not show, as in [pickAt].
     */
    fun snapAt(x: Double, y: Double, tolerance: Double, hidden: Set<String>, kinds: Collection<String>? = null): Result<JSONObject> = request("snap_at") {
        kinds?.let { put("kinds", JSONArray(it)) }
        put("hidden_layers", JSONArray(hidden))
        put("x", x)
        put("y", y)
        put("tol", tolerance)
    }

    /**
     * The numbers of a measurement (`measure_points`): `distance` takes two points (`{distance, dx, dy, angle}`), `angle`
     * three, the vertex second (`{degrees}`), `area` three or more (`{area, perimeter, points}`).
     */
    fun measurePoints(kind: String, points: List<Point2>): Result<JSONObject> = request("measure_points") {
        put("kind", kind)
        put("points", JSONArray().apply { points.forEach { put(JSONArray().put(it.x).put(it.y)) } })
    }

    /** `target` is a handle; for something inside a block it is the handle of the INSERT. */
    fun edit(target: String, action: String, params: JSONObject = JSONObject()): Result<JSONObject> =
        request("edit") {
            put("target", target)
            put("action", action)
            put("params", params)
        }

    /** The same edit of many entities, one step of the history; of one it is [edit]. A tool that looks round itself names none. */
    fun change(targets: Collection<String>, action: String, params: JSONObject = JSONObject()): Result<JSONObject> =
        request("edit") {
            if (targets.size == 1) put("target", targets.first()) else if (targets.isNotEmpty()) put("targets", JSONArray(targets))
            put("action", action)
            put("params", params)
        }

    /** What an edit of the tools of the sheet would do (`preview`): `gone` and `come` are shapes, see [PickShape.listOf]. */
    fun preview(action: String, params: JSONObject, targets: Collection<String> = emptyList()): Result<JSONObject> =
        request("preview") {
            if (targets.size == 1) put("target", targets.first()) else if (targets.isNotEmpty()) put("targets", JSONArray(targets))
            put("action", action)
            put("params", params)
        }

    /** The objects that answer to all of [ask] (`select`): `{count, handles, by_type, length, area, ...}`. */
    fun select(hidden: Set<String>, ask: JSONObject.() -> Unit): Result<JSONObject> = request("select") {
        put("hidden_layers", JSONArray(hidden))
        ask()
    }

    /** Walls, openings and rooms of a plan without a sketch (`find_walls`), see [FoundWalls]; [layers] null: the likeliest one. */
    fun findWalls(layers: List<String>?, hidden: Set<String>): Result<JSONObject> = request("find_walls") {
        layers?.let { put("layers", JSONArray(it)) }
        put("hidden_layers", JSONArray(hidden))
    }

    /** Many [edits] (`{action, target?, params}`) as one step of the history: all of them or none. */
    fun batch(edits: JSONArray): Result<JSONObject> = request("edit_batch") { put("edits", edits) }

    /** Which pages [save_as_pdf][savePdf] would write ([PlotPlan]), or with `about` what can be chosen ([PlotAbout]). */
    fun plot(ask: JSONObject): Result<JSONObject> = request("plot") { ask.keys().forEach { put(it, ask.get(it)) } }

    /** The drawing on paper as a PDF at [path]; the drawing itself stays as it is, and what is unsaved in it. */
    fun savePdf(ask: JSONObject, path: String): Result<JSONObject> = request("save_as_pdf") {
        ask.keys().forEach { put(it, ask.get(it)) }
        put("path", path)
    }

    /** Where the words [text] stand (`find_text`): `{count, places, elsewhere, hits:[{h, part, ty, text, n, bbox}]}`. */
    fun findText(text: String, case: Boolean, whole: Boolean, hidden: Set<String>): Result<JSONObject> = request("find_text") {
        put("text", text)
        put("case", case)
        put("whole_word", whole)
        put("hidden_layers", JSONArray(hidden))
    }

    /** Actions that name no entity: `add_layer`, `set_layer_props`, `delete_layer`. */
    fun editLayerTable(action: String, params: JSONObject): Result<JSONObject> =
        request("edit") {
            put("action", action)
            put("params", params)
        }

    /** `add {type, layer?, params}`: LINE, CIRCLE, ARC, LWPOLYLINE, RECT, POLYGON, ELLIPSE, TEXT, MTEXT, POINT, DIMENSION, LEADER, INSERT. */
    fun add(type: String, layer: String?, params: JSONObject): Result<JSONObject> =
        request("add") {
            put("type", type)
            if (!layer.isNullOrBlank()) put("layer", layer)
            put("params", params)
        }

    /** The blocks of the drawing that can be inserted: names, in the order of `blocks` (by name). */
    fun blocks(): Result<List<String>> = request("blocks").map { reply ->
        val rows = reply.optJSONArray("blocks")
        (0 until (rows?.length() ?: 0)).mapNotNull { rows?.optJSONObject(it)?.optString("name")?.takeIf { n -> n.isNotBlank() } }
    }

    /** A block of the drawing: [count] of it stand in the model, [twice] of them exactly on another one. */
    data class BlockCount(val name: String, val count: Int, val twice: Int)

    fun blockCounts(): Result<List<BlockCount>> = request("blocks").map { reply ->
        val rows = reply.optJSONArray("blocks") ?: JSONArray()
        (0 until rows.length()).map { rows.getJSONObject(it) }.map { BlockCount(it.optString("name"), it.optInt("count"), it.optInt("duplicates")) }
    }

    /** The linetypes for a picker (`linetypes`): the ones the drawing has, then the standard ones it can get. */
    fun linetypes(): Result<List<LinetypeEntry>> = request("linetypes").map { LinetypeEntry.listFrom(it) }

    /** Length, perimeter and area of one entity (`measure`); fails for what is not measured (a text, a dimension). */
    fun measure(handle: String): Result<JSONObject> = request("measure") { put("handle", handle) }

    /** Turn the entities [handles] into the block [name] and put one reference of it where they were (`make_block`). */
    fun makeBlock(name: String, handles: List<String>): Result<JSONObject> =
        editLayerTable("make_block", JSONObject().put("name", name).put("handles", JSONArray(handles)))

    /** The circle or arc that the line [handle] is a piece of becomes a real one (`make_circles`); null: every such curve of the drawing. */
    fun makeCircles(handle: String?): Result<JSONObject> =
        editLayerTable("make_circles", JSONObject().apply { if (handle == null) put("all", true) else put("handles", JSONArray().put(handle)) })

    /** The same for the circles and arcs of the block [name] and of the blocks in it. */
    fun makeBlockCircles(name: String): Result<JSONObject> = editLayerTable("make_circles", JSONObject().put("block", name))

    /** How many circles and arcs made of lines the block [name] has, with those of the blocks in it (`line_circles`). */
    fun lineCirclesOf(name: String): Result<Int> = request("line_circles") { put("block", name) }.map { it.optInt("total") }

    /** С25: one part of the house sketch, one step of the history (`edit` `sketch_add`; see [HouseSketch.params]). */
    fun sketchAdd(params: JSONObject): Result<JSONObject> = editLayerTable("sketch_add", params)

    /** С25: what the house sketch holds, its numbers and its findings (`sketch`). */
    fun sketch(): Result<JSONObject> = request("sketch")

    /** The units of the drawing (`$INSUNITS` code), one step of the history (`edit` `set_units`). */
    fun setUnits(insunits: Int): Result<JSONObject> = editLayerTable("set_units", JSONObject().put("insunits", insunits))

    fun undo(): Result<JSONObject> = request("undo")

    fun redo(): Result<JSONObject> = request("redo")

    /** The scene that the screen has: the core tells the next one as what has changed since. */
    @Volatile private var shown: DxfDocument? = null

    /** The screen has [document] of this session: what [scene] gave another editor of it. */
    fun has(document: DxfDocument?) {
        shown = document?.takeIf { it.rev != null }
    }

    /** The drawing as the canvas draws it: the whole of it the first time, then only what has changed goes over from the core. */
    fun scene(fileName: String): Result<DxfDocument> {
        val had = shown
        return request("scene") {
            put("keep", true)
            had?.rev?.let { put("since", it) }
        }.mapCatching { SceneLoader.fromSceneJson(fileName, it, had).prepared() }.onSuccess { shown = it }
    }

    /** С30: a paper layout of the drawing; [scales] are the model units per paper unit of its viewports (50 = 1:50). */
    data class Sheet(val name: String, val scales: List<Double>)

    /** С30: the paper layouts of the drawing, in the order of their tabs. */
    fun sheets(): Result<List<Sheet>> = request("layouts").map { r ->
        val list = r.optJSONArray("layouts") ?: org.json.JSONArray()
        (0 until list.length()).mapNotNull { i -> list.optJSONObject(i) }.map { l ->
            val vps = l.optJSONArray("viewports") ?: org.json.JSONArray()
            Sheet(l.optString("name"), (0 until vps.length()).map { vps.optJSONObject(it)?.optDouble("scale", 1.0) ?: 1.0 })
        }
    }

    /** С30: the scene of a layout and the handles of the sheet's own entities (the rest come from the model). */
    fun sheetScene(fileName: String, name: String): Result<Pair<DxfDocument, Set<String>>> = request("scene") { put("layout", name) }.map { r ->
        val own = r.optJSONArray("paper_handles") ?: org.json.JSONArray()
        SceneLoader.fromSceneJson(fileName, r) to (0 until own.length()).map { own.optString(it) }.toSet()
    }

    /**
     * Write the drawing to [path] (`dxf` or `dwg`). The caller moves the file to where the user wants it. With [texts] (id
     * of a text to its new words) the file is a translated copy: the open drawing keeps its own words.
     */
    fun saveAs(
        format: String,
        path: String,
        allowLoss: Boolean,
        passport: Boolean = false,
        appVersion: String? = null,
        texts: Map<String, String>? = null,
    ): Result<JSONObject> =
        request(if (format == "dwg") "save_as_dwg" else "save_as_dxf") {
            put("path", path)
            put("overwrite", true)
            if (allowLoss) put("allow_loss", true)
            texts?.let { put("texts", textList(it)) }
            if (passport) {
                put("passport", true) // the passport goes beside the file: NAME.json
                appVersion?.let { put("app_version", it) }
            }
        }

    /** Make this session visible to an agent (`sessions`); a session of the app's screen is private until then. */
    fun share(): Result<JSONObject> = request("share")

    companion object {
        /** The `texts` of a request: `[{id, text}]`. */
        fun textList(texts: Map<String, String>): JSONArray =
            JSONArray().apply { texts.forEach { (id, text) -> put(JSONObject().put("id", id).put("text", text)) } }

        /** "1:50" for 50 model units per unit of paper, "2:1" for 0.5. */
        fun scaleText(scale: Double): String = when {
            scale <= 0.0 || scale.isNaN() -> "?"
            scale >= 1.0 -> "1:" + trim(scale)
            else -> trim(1.0 / scale) + ":1"
        }

        private fun trim(x: Double): String {
            val r = Math.round(x * 100.0) / 100.0
            return if (r == Math.floor(r)) r.toLong().toString() else r.toString()
        }

        fun JSONObject.toStatus() = Status(
            rev = optLong("rev", 0L),
            unsaved = optBoolean("unsaved", false),
            canUndo = optBoolean("can_undo", false),
            canRedo = optBoolean("can_redo", false),
            sourceSha256 = if (isNull("source_sha256")) null else optString("source_sha256").takeIf { it.isNotEmpty() },
            diskChanged = optBoolean("disk_changed", false),
        )

        /**
         * A drawing from nothing (`new_dxf`); returns the session. The caller owns it and closes it. [template]
         * `house_sketch` makes the house sketch for Sikkatu (С25).
         */
        fun newDrawing(units: String = "mm", template: String? = null): Result<Long> {
            val req = JSONObject().put("op", "new_dxf").put("units", units)
            template?.let { req.put("template", it) }
            return CadBridge.newForScreen(req)
        }

        /** [page] of the PDF at [path] as a drawing in millimetres, [scale] times as large as on paper; returns the session. */
        fun fromPdf(path: String, page: Int, scale: Double): Result<Long> =
            CadBridge.newForScreen(JSONObject().put("op", "new_dxf").put("pdf", JSONObject().put("path", path).put("page", page).put("scale", scale)))

        /**
         * The text of an error for the status line: `code=bad_args msg=...` becomes `...`, in the language of the app
         * (see [CoreMessages]).
         */
        fun message(t: Throwable): String = CoreMessages.text(t.message ?: t.javaClass.simpleName, AppLanguage.current)

        /** Why a file did not open: the reason when the core names one that the person can act on, else [other] with its text. */
        fun whyNotOpened(context: Context, t: Throwable, @StringRes other: Int): String =
            CoreMessages.whyNotOpened(t.message.orEmpty(), AppLanguage.current) ?: context.getString(other, message(t))

        /** Is the error `lossy_save` (the writer would drop objects)? */
        fun isLossy(t: Throwable): Boolean = (t.message ?: "").contains("code=lossy_save")

        /** The handle an edit must name: a block's inner handle `A/B` is edited through its INSERT `A`. */
        fun targetOf(handle: String?): String? = handle?.substringBefore('/')?.takeIf { it.isNotBlank() }

        fun numbers(a: JSONArray?): List<Double> =
            if (a == null) emptyList() else List(a.length()) { a.optDouble(it, 0.0) }
    }
}
