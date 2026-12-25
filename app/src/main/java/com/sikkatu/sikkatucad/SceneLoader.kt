// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import android.content.Context
import android.net.Uri
import org.json.JSONObject
import java.io.File

/**
 * Loads a drawing through the shared Rust bridge session (spec 5.3.2).
 *
 * The session stays open after loading — translation panel and future
 * edit/view calls reuse it (`currentSession`), only an explicit close or the
 * next file open releases it.
 */
object SceneLoader {

    data class LoadedScene(
        val document: DxfDocument,
        val sessionId: Long,
        val sourceFormat: String
    )

    /**
     * Copy [uri] to the cache dir, open the bridge and build the scene. A file of the API directory (a `file:` Uri,
     * from the Inbox) is opened where it lies: the session then knows its real name and the passport of a saved edit
     * names the file the edit started from.
     */
    fun load(context: Context, uri: Uri, fileName: String): Result<LoadedScene> = runCatching {
        val inPlace = apiFileOf(context, uri)
        val path = if (inPlace != null) {
            inPlace.absolutePath
        } else {
            val ext = fileName.substringAfterLast('.', "dwg")
            val tmp = File(context.cacheDir, "scene_src.$ext")
            context.contentResolver.openInputStream(uri)?.use { input ->
                tmp.outputStream().use { output -> input.copyTo(output) }
            } ?: error("cannot read $uri")
            tmp.absolutePath
        }

        val sessionId = CadBridge.open(path).getOrThrow()
        try {
            // The core has opened a copy. Pictures and drawings that this one refers to lie beside the file itself, and it
            // looks for them when it builds the scene.
            if (inPlace == null) NoteBook.tell(sessionId, NoteBook.fileOf(context, uri, fileName))
            val format = CadBridge.sourceFormat(sessionId).getOrDefault("dxf")
            LoadedScene(DrawingEditor(sessionId).scene(fileName).getOrThrow(), sessionId, format)
        } catch (t: Throwable) {
            runCatching { CadBridge.close(sessionId) }   // E3: no orphan Rust session on a failed load
            throw t
        }
    }

    /** The file of [uri] when it is a `file:` Uri of a file inside the API directory, else null. */
    fun apiFileOf(context: Context, uri: Uri): File? {
        if (uri.scheme != "file") return null
        val f = File(uri.path ?: return null)
        if (!f.isFile) return null
        val root = ApiRuntime.apiDir(context).canonicalPath + File.separator
        return f.takeIf { it.canonicalPath.startsWith(root) }
    }

    /**
     * Map the Rust `Scene` JSON (spec 5.1) to a Kotlin `DxfDocument`. A scene that says only what has changed since [had]
     * (`parts`) takes the objects that have not from there.
     */
    fun fromSceneJson(fileName: String, scene: JSONObject, had: DxfDocument? = null): DxfDocument {
        val parts = scene.optJSONArray("parts")
        if (parts == null) return document(fileName, scene, entitiesOf(scene.optJSONArray("prims")), emptyList())
        val old = requireNotNull(had) { "the scene is told as changes to one that is not there" }.entities
        val entities = ArrayList<DxfEntity>(old.size + 16)
        val fresh = ArrayList<DxfEntity>()
        for (i in 0 until parts.length()) {
            val part = parts.getJSONObject(i)
            val prims = part.optJSONArray("prims")
            if (prims == null) {
                val from = part.getInt("from")
                entities.addAll(old.subList(from, from + part.getInt("count")))
            } else {
                entitiesOf(prims).let {
                    entities.addAll(it)
                    fresh.addAll(it)
                }
            }
        }
        return document(fileName, scene, entities, fresh)
    }

    private fun entitiesOf(list: org.json.JSONArray?): List<DxfEntity> {
        val prims = list ?: org.json.JSONArray()
        val entities = ArrayList<DxfEntity>(prims.length())
        val patterns = LinePattern.Interner()
        // tens of thousands of objects lie on a few layers: one name each
        val names = HashMap<String, String>()
        for (i in 0 until prims.length()) {
            val p = prims.getJSONObject(i)
            // B4: org.json's optString renders JSON null as the literal
            // "null" on Android — route every optional string through str().
            val handle = p.str("h")
            val guid = p.str("g")
            val layer = p.str("l")?.let { names.getOrPut(it) { it } }
            val color = p.optInt("col", -1).takeIf { it >= 0 }
            val dash = p.optJSONArray("lt")?.let { a ->
                patterns.of(List(a.length()) { k -> a.optDouble(k, 0.0) })
            }
            when (p.optString("k")) {
                "LINE" -> {
                    val v = p.getJSONArray("p")
                    entities += DxfLine(
                        start = Point2(v.getDouble(0), v.getDouble(1)),
                        end = Point2(v.getDouble(3), v.getDouble(4)),
                        layer = layer,
                        handle = handle,
                        guid = guid,
                        lineWeight = p.optInt("lw", LineWeights.DEFAULT),
                        color = color,
                        dash = dash
                    )
                }
                "POLY" -> {
                    val v = p.getJSONArray("p")
                    val pts = ArrayList<Point2>(v.length() / 3)
                    for (k in 0 until v.length() step 3) {
                        pts += Point2(v.getDouble(k), v.getDouble(k + 1))
                    }
                    entities += DxfPolyline(
                        points = pts,
                        closed = p.optBoolean("closed", false),
                        layer = layer,
                        handle = handle,
                        guid = guid,
                        lineWeight = p.optInt("lw", LineWeights.DEFAULT),
                        geomWidth = p.optDouble("gw", 0.0),
                        color = color,
                        dash = dash
                    )
                }
                "CIRCLE" -> {
                    val c = p.getJSONArray("c")
                    entities += DxfCircle(
                        center = Point2(c.getDouble(0), c.getDouble(1)),
                        radius = p.getDouble("r"),
                        layer = layer,
                        handle = handle,
                        guid = guid,
                        lineWeight = p.optInt("lw", LineWeights.DEFAULT),
                        color = color,
                        dash = dash
                    )
                }
                "ARC" -> {
                    val c = p.getJSONArray("c")
                    entities += DxfArc(
                        center = Point2(c.getDouble(0), c.getDouble(1)),
                        radius = p.getDouble("r"),
                        startAngle = p.getDouble("a0"),
                        endAngle = p.getDouble("a1"),
                        layer = layer,
                        handle = handle,
                        guid = guid,
                        lineWeight = p.optInt("lw", LineWeights.DEFAULT),
                        color = color,
                        dash = dash
                    )
                }
                "TEXT" -> {
                    val v = p.getJSONArray("p")
                    entities += DxfText(
                        position = Point2(v.getDouble(0), v.getDouble(1)),
                        text = p.optString("s"),
                        // H1: "h" is the handle; text height travels in "ht".
                        height = p.optDouble("ht", 1.0),
                        layer = layer,
                        rotationDegrees = p.optDouble("rot", 0.0),
                        // B5: k is always "TEXT"; the source entity type
                        // (TEXT/MTEXT/ATTRIB/DIMENSION) lives in ty.
                        dxfType = p.str("ty") ?: "TEXT",
                        handle = handle,
                        guid = guid,
                        color = color,
                        // С22: the width the core placed the row by (centred, right, fitted); absent for a plain row
                        width = if (p.has("w") && !p.isNull("w")) p.optDouble("w").takeIf { it.isFinite() && it > 0.0 } else null
                    )
                }
                "POINT" -> {
                    val v = p.getJSONArray("p")
                    entities += DxfPoint(
                        position = Point3(v.getDouble(0), v.getDouble(1), v.getDouble(2)),
                        layer = layer,
                        handle = handle,
                        guid = guid,
                        color = color
                    )
                }
                "FILL" -> {
                    // Flat x,y,z per point, as for POLY/FACE; a loop with fewer than three points paints nothing.
                    val ls = p.getJSONArray("loops")
                    val loops = ArrayList<List<Point2>>(ls.length())
                    for (i in 0 until ls.length()) {
                        val a = ls.getJSONArray(i)
                        if (a.length() < 9) continue
                        val pts = ArrayList<Point2>(a.length() / 3)
                        for (k in 0 until a.length() - 2 step 3) pts += Point2(a.getDouble(k), a.getDouble(k + 1))
                        loops += pts
                    }
                    entities += DxfFill(loops = loops, layer = layer, handle = handle, guid = guid, color = color, mask = p.str("ty") == "WIPEOUT")
                }
                "FACE" -> {
                    val v = p.getJSONArray("p")
                    val pts = ArrayList<Point3>(v.length() / 3)
                    for (k in 0 until v.length() step 3) {
                        pts += Point3(v.getDouble(k), v.getDouble(k + 1), v.getDouble(k + 2))
                    }
                    entities += DxfFace(
                        points = pts,
                        filled = p.optBoolean("fill", false),
                        invisibleMask = p.optInt("inv", 0),
                        layer = layer,
                        handle = handle,
                        guid = guid,
                        color = color
                    )
                }
                "IMAGE" -> {
                    fun points(key: String): List<Point2> {
                        val a = p.getJSONArray(key)
                        return (0 until a.length() - 2 step 3).map { k -> Point2(a.getDouble(k), a.getDouble(k + 1)) }
                    }
                    val file = p.getString("file")
                    SheetImages.load(file) // here and not while the sheet is drawn: this is not the thread of the screen
                    entities += DxfPicture(file, points("at"), points("edge"), layer, handle, guid)
                }
                // The core counts its primitives when it tells what has changed (`parts`): each has an object here. The surface
                // of a body is seen in 3D only, on the sheet its edges stand for it.
                else -> entities += DxfFace(points = emptyList(), filled = false, invisibleMask = 0, layer = layer, handle = handle, guid = guid, color = color)
            }
        }

        return entities
    }

    private fun document(fileName: String, scene: JSONObject, entities: List<DxfEntity>, fresh: List<DxfEntity>): DxfDocument {
        val layersArr = scene.optJSONArray("layers") ?: org.json.JSONArray()
        val layerInfos = ArrayList<DxfLayerInfo>(layersArr.length())
        for (i in 0 until layersArr.length()) {
            val l = layersArr.getJSONObject(i)
            layerInfos += DxfLayerInfo(
                name = l.optString("name"),
                lineType = l.optString("type").takeIf { it.isNotBlank() },
                isOff = l.optBoolean("off", false),
                isFrozen = l.optBoolean("frozen", false)
            )
        }

        val declaredBounds = scene.optJSONArray("declared_bounds")?.let { b ->
            if (b.length() >= 6) {
                RectBounds(b.getDouble(0), b.getDouble(1), b.getDouble(3), b.getDouble(4))
            } else null
        }

        // H2: robust initial viewport; absent for ordinary drawings.
        val viewBounds = scene.optJSONArray("view_bounds")?.let { b ->
            if (b.length() >= 4) {
                RectBounds(b.getDouble(0), b.getDouble(1), b.getDouble(2), b.getDouble(3))
            } else null
        }

        return DxfDocument(
            fileName = fileName,
            entities = entities,
            units = scene.optString("units").takeIf { it.isNotBlank() },
            declaredBounds = declaredBounds,
            viewBoundsOverride = viewBounds,
            layerInfos = layerInfos,
            metadata = mapOf(
                "counts" to scene.optJSONObject("counts")?.toString().orEmpty(),
                "unsupported" to scene.optJSONObject("unsupported")?.toString().orEmpty(),
                // B1: solid3d_not_meshed & co. (spec 5.6 / fix A6).
                "warnings" to scene.optJSONArray("warnings")?.toString().orEmpty()
            ),
            rev = if (scene.has("rev")) scene.getLong("rev") else null,
            fresh = fresh,
        )
    }

    /** Android's org.json renders JSON null as the literal "null" in
     *  optString — decode nullable strings strictly (fix B4). */
    private fun JSONObject.str(key: String): String? =
        if (isNull(key)) null else optString(key).takeIf { it.isNotBlank() }
}

/** The numbers by type of object that the core gave with the scene: [key] is `counts` or `unsupported`. */
fun DxfDocument.numbersOf(key: String): Map<String, Int> {
    val o = runCatching { JSONObject(metadata[key].orEmpty()) }.getOrNull() ?: return emptyMap()
    return o.keys().asSequence().associateWith { o.optInt(it) }
}

/**
 * How many objects of each type the drawing has that are not drawn (pictures, masks, references to other files), the
 * ones inside blocks too. A type that the core gave up on stands behind a mark (`PANIC::LINE`); a block that holds itself
 * (`CYCLE::NAME`) is not an object of the drawing.
 */
fun DxfDocument.notShown(): Map<String, Int> {
    val out = LinkedHashMap<String, Int>()
    for ((type, n) in numbersOf("unsupported").entries.sortedBy { it.key }) {
        if (n > 0 && !type.startsWith("CYCLE::")) out.merge(type.substringAfter("::"), n, Int::plus)
    }
    return out
}
