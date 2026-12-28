// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import java.io.File

import org.json.JSONArray
import org.json.JSONObject

/** One field of the form of a ready element, as the core's `palette` gives it (the words are in the app's language). */
data class PaletteField(val key: String, val kind: String, val label: String, val default: String)

/**
 * One ready element of the palette (stage C10): what the button shows and what the form asks. [kind] is `point`
 * (placed with a tap), `run` (a route of taps), `embed` (cast into the concrete that is touched), `linear`, `outline` or
 * `stair` (their points come in the form).
 */
data class PaletteItem(
    val id: String,
    val icon: String,
    val label: String,
    val kind: String,
    val ifcClass: String,
    val fields: List<PaletteField>,
    val ports: Int,
    val elevation: Double,
    /** A run: the kind of its ports (PIPE, DUCT, CABLECARRIER) and its system type. */
    val portKind: String = "",
    val systemType: String = "",
    /** An item of the person's own palette (C13.3). */
    val user: Boolean = false,
    /** C12.13: where it goes by default (floor, wall, ceiling, top). */
    val mount: String = "",
) {
    val isPoint: Boolean get() = kind == "point"
    val isRun: Boolean get() = kind == "run"
    val isEmbed: Boolean get() = kind == "embed"
}

data class PaletteCategory(val id: String, val label: String, val items: List<PaletteItem>)

/** The palette of the core (`palette`), read once per language: the same list an agent gets. */
object PaletteModel {

    fun parse(data: JSONObject): List<PaletteCategory> {
        val cats = data.optJSONArray("categories") ?: JSONArray()
        return List(cats.length()) { i ->
            val c = cats.getJSONObject(i)
            val items = c.optJSONArray("items") ?: JSONArray()
            PaletteCategory(
                c.optString("id"),
                c.optString("label"),
                List(items.length()) { j -> item(items.getJSONObject(j)) },
            )
        }
    }

    private fun item(o: JSONObject): PaletteItem {
        val fields = o.optJSONArray("fields") ?: JSONArray()
        return PaletteItem(
            id = o.optString("id"),
            icon = o.optString("icon"),
            label = o.optString("label"),
            kind = o.optString("kind", "point"),
            ifcClass = o.optString("class"),
            fields = List(fields.length()) { k ->
                val f = fields.getJSONObject(k)
                PaletteField(f.optString("key"), f.optString("kind"), f.optString("label"), f.optString("default"))
            },
            ports = o.optJSONArray("ports")?.length() ?: 0,
            elevation = o.optDouble("elevation", 0.0),
            portKind = o.optString("port_kind").takeUnless { o.isNull("port_kind") }.orEmpty(),
            systemType = o.optString("system_type").takeUnless { o.isNull("system_type") }.orEmpty(),
            user = o.optBoolean("user", false),
            mount = o.optString("mount").takeUnless { o.isNull("mount") }.orEmpty(),
        )
    }

    private val cache = HashMap<String, List<PaletteCategory>>()
    private var userAdded = false

    /** C13.3: where the person's own palette is kept (`palette.user.json`, the format of `assets/palette.json`). */
    fun userFile(ctx: Context): File = File(ctx.filesDir, "palette.user.json")

    /** The palette in [lang] ("en", "ru", "zh", "es", "th"), with the person's own items. Blocks: call it from a worker thread. */
    @Synchronized
    fun load(ctx: Context, lang: String): Result<List<PaletteCategory>> = runCatching {
        if (!userAdded) {
            userAdded = true
            val f = userFile(ctx)
            if (f.isFile) add(f) // a broken file is left out: the built-in palette still comes
        }
        cache[lang] ?: parse(ApiReply.data(CadBridge.api(JSONObject().put("op", "palette").put("lang", lang).toString(), false)))
            .also { cache[lang] = it }
    }

    private fun add(f: File): Result<Int> = runCatching {
        val reply = CadBridge.api(JSONObject().put("op", "palette_add").put("path", f.absolutePath).toString(), true)
        ApiReply.data(reply).optInt("added")
    }

    /** A palette file of the person's own: checked by the core, then kept for the next starts. The items it added. */
    @Synchronized
    fun importUser(ctx: Context, bytes: ByteArray): Result<Int> {
        val tmp = File(ctx.filesDir, "palette.user.json.tmp")
        tmp.writeBytes(bytes)
        val got = add(tmp)
        if (got.isSuccess) {
            val dst = userFile(ctx)
            if (dst.exists()) dst.delete()
            tmp.renameTo(dst)
            cache.clear()
            userAdded = true
        } else {
            tmp.delete()
        }
        return got
    }

    fun kindOf(kind: String): FormField.Kind = when (kind) {
        "number" -> FormField.Kind.NUMBER
        "int" -> FormField.Kind.INT
        "point" -> FormField.Kind.POINT
        "point3" -> FormField.Kind.POINT3
        "points" -> FormField.Kind.POINTS
        "flag" -> FormField.Kind.FLAG
        else -> FormField.Kind.TEXT
    }

    /** The form of an item, with the defaults of the palette. */
    fun formFields(item: PaletteItem): List<FormField> =
        item.fields.map { f -> FormField(f.key, f.label, kindOf(f.kind), f.default) }

    /**
     * The parameters of `add_preset` (or `add_run`) from the values of the form: a size that is the preset's own is
     * left out (the preset keeps its type), a bend radius of 0 means "let the core choose".
     */
    fun params(item: PaletteItem, form: JSONObject): JSONObject {
        val p = JSONObject().put("preset", item.id)
        val keys = form.keys()
        while (keys.hasNext()) {
            val k = keys.next()
            p.put(k, form.get(k))
        }
        val sizeField = item.fields.firstOrNull { it.key == "size" }
        if (sizeField != null && p.has("size")) {
            val want = p.optJSONArray("size")
            val have = sizeField.default.split(',').mapNotNull { it.trim().toDoubleOrNull() }
            if (want != null && have.size == 3 && (0 until 3).all { Math.abs(want.optDouble(it) - have[it]) < 1e-9 }) p.remove("size")
        }
        // the form gives a pair of numbers with a height that it does not show
        if (item.isEmbed) for (f in item.fields.filter { it.kind == "point" }) {
            p.optJSONArray(f.key)?.takeIf { it.length() > 2 }?.let { a -> p.put(f.key, JSONArray().put(a.get(0)).put(a.get(1))) }
        }
        if (p.optDouble("bend_radius", 1.0) == 0.0) p.remove("bend_radius")
        if (p.optString("name").isBlank()) p.remove("name")
        return p
    }
}
