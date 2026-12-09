// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu
package com.sikkatu.sikkatucad

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * A 3D model from nothing (stage C10): the core's `new_ifc` (an IFC4 project, site, building and storeys), written at
 * once into the app's Drawings folder and put into the recent list, as "New drawing" does with a DXF.
 */
object NewModel {

    /** Blocks: call it from a worker thread. [storeys] levels, [height] metres apart; [levelName] names level n (from 1). */
    fun create(context: Context, name: String, storeys: Int, height: Double, levelName: (Int) -> String): Result<File> = runCatching {
        require(height.isFinite() && height > 0.0) { "height" }
        val levels = JSONArray()
        for (i in 0 until storeys.coerceIn(1, 200)) {
            levels.put(JSONObject().put("name", levelName(i + 1)).put("elevation", i * height))
        }
        val request = JSONObject().put("op", "new_ifc").put("name", name).put("units", "m").put("storeys", levels)
        val session = ApiReply.session(CadBridge.api(request.toString(), false))
        try {
            val store = FileLibraryStore(context)
            val file = store.newModelFile(name)
            CadBridge.call(
                session,
                JSONObject().put("op", "save").put("session", session).put("path", file.absolutePath).put("overwrite", true)
            ).getOrThrow()
            check(file.length() > 0L) { file.absolutePath }
            store.registerDrawing(file)
            file
        } finally {
            CadBridge.close(session)
        }
    }
}
