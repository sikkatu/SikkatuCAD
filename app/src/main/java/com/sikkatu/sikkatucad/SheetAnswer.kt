// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

package com.sikkatu.sikkatucad

import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/**
 * What the person says to a sheet of plans ([PlanSheet]): a mark and a remark for every variant, the one that is chosen,
 * remarks at places of the plan. It goes to Sikkatu as a file beside the sheet; docs/API.md has its format. Plain Kotlin.
 */
data class SheetAnswer(
    /** The variant that is to be built; null while none is. */
    val choice: String? = null,
    /** 1 (bad) to 5 (good), by variant. */
    val scores: Map<String, Int> = emptyMap(),
    val remarks: Map<String, String> = emptyMap(),
    val notes: List<Note> = emptyList(),
    /** It was handed over as it is now. */
    val sent: Boolean = false,
) {
    data class Note(val place: PlanSheet.Place, val at: Point2, val text: String)

    val isEmpty: Boolean get() = choice == null && scores.isEmpty() && remarks.isEmpty() && notes.isEmpty()

    /** The same variant again takes the choice back. */
    fun choosing(id: String): SheetAnswer = copy(choice = id.takeIf { it != choice }, sent = false)

    /** The same mark again takes it back. */
    fun scoring(id: String, score: Int): SheetAnswer = copy(scores = if (scores[id] == score) scores - id else scores + (id to score), sent = false)

    fun remarking(id: String, text: String): SheetAnswer = copy(remarks = if (text.isBlank()) remarks - id else remarks + (id to text.trim()), sent = false)

    fun noting(note: Note): SheetAnswer = copy(notes = notes + note, sent = false)

    /** Another text for the remark [i]; an empty one takes it away. */
    fun changing(i: Int, text: String): SheetAnswer =
        copy(notes = if (text.isBlank()) notes.filterIndexed { k, _ -> k != i } else notes.mapIndexed { k, n -> if (k == i) n.copy(text = text.trim()) else n }, sent = false)

    /**
     * The answer to [sheet] as the file that Sikkatu reads. [words] is the same in sentences ([AnswerWords]), for a person
     * or a program that reads no format.
     */
    fun toFile(sheet: PlanSheet, source: Source, words: String, language: String, time: String, app: String): JSONObject = JSONObject()
        .put("format", FORMAT).put("version", VERSION)
        .put("sheet", JSONObject().put("name", source.name).put("sha256", source.sha256))
        .put("run", sheet.run)
        .put("choice", choice ?: JSONObject.NULL)
        .put("variants", JSONArray().apply {
            sheet.variants.forEach { v ->
                put(JSONObject().put("id", v.id).put("score", scores[v.id] ?: JSONObject.NULL).put("remark", remarks[v.id] ?: JSONObject.NULL))
            }
        })
        .put("notes", JSONArray().apply { notes.forEach { put(json(it)) } })
        .put("text", words).put("language", language).put("time", time).put("app", app)

    /** The sheet that was answered: its file. */
    data class Source(val name: String, val sha256: String)

    fun toDraft(): JSONObject = JSONObject()
        .put("choice", choice ?: JSONObject.NULL).put("scores", JSONObject(scores)).put("remarks", JSONObject(remarks))
        .put("notes", JSONArray().apply { notes.forEach { put(json(it)) } }).put("sent", sent)

    companion object {
        const val FORMAT = "sikkatucad-answer"
        const val VERSION = 1

        /** The end of the name of an answer; the sheet `variants.dxf` has it beside it as `variants.answer.json`. */
        const val ENDING = ".answer.json"

        fun fileName(sheet: String): String = sheet.substringBeforeLast('.') + ENDING

        private fun json(n: Note): JSONObject = JSONObject()
            .put("variant", n.place.variant).put("storey", n.place.storey ?: JSONObject.NULL).put("near", n.place.near ?: JSONObject.NULL)
            .put("at", JSONArray().put(Math.round(n.at.x)).put(Math.round(n.at.y))).put("text", n.text)

        private fun JSONObject.textOrNull(key: String): String? = if (isNull(key)) null else optString(key).takeIf { it.isNotEmpty() }

        fun fromDraft(o: JSONObject): SheetAnswer {
            val scores = o.optJSONObject("scores") ?: JSONObject()
            val remarks = o.optJSONObject("remarks") ?: JSONObject()
            val notes = o.optJSONArray("notes") ?: JSONArray()
            return SheetAnswer(
                choice = o.textOrNull("choice"),
                scores = scores.keys().asSequence().associateWith { scores.optInt(it) }.filterValues { it in 1..5 },
                remarks = remarks.keys().asSequence().associateWith { remarks.optString(it) },
                notes = (0 until notes.length()).mapNotNull { notes.optJSONObject(it) }.mapNotNull { n ->
                    val at = n.optJSONArray("at") ?: return@mapNotNull null
                    val place = PlanSheet.Place(n.optString("variant"), if (n.isNull("storey")) null else n.optInt("storey"), n.textOrNull("near"))
                    Note(place, Point2(at.optDouble(0), at.optDouble(1)), n.optString("text"))
                },
                sent = o.optBoolean("sent"),
            )
        }
    }
}

/** The answers that are being given, in the app's own folder: one for each run of Sikkatu, kept when the sheet is closed. */
class AnswerDrafts(private val dir: File) {

    private fun file(run: String) = File(dir, "$run.json")

    fun of(run: String): SheetAnswer =
        runCatching { SheetAnswer.fromDraft(JSONObject(file(run).readText())) }.getOrDefault(SheetAnswer())

    fun put(run: String, a: SheetAnswer) {
        if (a.isEmpty) {
            file(run).delete()
            return
        }
        dir.mkdirs()
        val part = File(dir, "$run.part")
        part.writeText(a.toDraft().toString())
        if (!part.renameTo(file(run))) error("cannot write ${file(run).path}")
        // a sheet of long ago is not answered any more
        dir.listFiles().orEmpty().sortedByDescending { it.lastModified() }.drop(KEPT).forEach { it.delete() }
    }

    private companion object {
        const val KEPT = 50
    }
}
