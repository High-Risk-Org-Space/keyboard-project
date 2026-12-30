package com.kbime.android.model

import org.json.JSONArray
import org.json.JSONObject

enum class InputMode(val code: Int) {
    ZH(0),
    EN(1);

    companion object {
        fun fromCode(code: Int): InputMode = if (code == EN.code) EN else ZH
    }
}

object KeyCodes {
    const val BACKSPACE = 0x08
    const val ENTER = 0x0D
    const val SHIFT = 0x10
    const val SPACE = 0x20
    const val PAGE_UP = 0x21
    const val PAGE_DOWN = 0x22

    const val MOD_SHIFT = 0x01
    const val MOD_CTRL = 0x02
    const val MOD_ALT = 0x04
}

data class CandidateItem(
    val text: String,
    val reading: String,
    val comment: String?,
    val score: Double,
    val kind: Int
)

data class EngineOutput(
    val consumed: Boolean,
    val commitText: String?,
    val preeditText: String?,
    val preeditCursor: Int,
    val mode: InputMode,
    val highlightedIndex: Int,
    val candidates: List<CandidateItem>
) {
    companion object {
        fun empty(mode: InputMode = InputMode.ZH): EngineOutput = EngineOutput(
            consumed = false,
            commitText = null,
            preeditText = null,
            preeditCursor = 0,
            mode = mode,
            highlightedIndex = 0,
            candidates = emptyList()
        )
    }
}

data class EmojiEntry(
    val glyph: String,
    val name: String,
    val category: String
)

/** A snippet the user explicitly saved; never populated from the clipboard. */
data class SnippetEntry(
    val id: Long,
    val trigger: String?,
    val label: String,
    val text: String,
    val pinned: Boolean
)

object EngineJsonParser {
    fun parseOutput(json: String, fallbackMode: InputMode = InputMode.ZH): EngineOutput {
        if (json.isBlank()) return EngineOutput.empty(fallbackMode)
        return try {
            val obj = JSONObject(json)
            val candidatesArr = obj.optJSONArray("candidates") ?: JSONArray()
            val candidates = ArrayList<CandidateItem>(candidatesArr.length())
            for (i in 0 until candidatesArr.length()) {
                val c = candidatesArr.optJSONObject(i) ?: continue
                candidates.add(
                    CandidateItem(
                        text = c.optString("text", ""),
                        reading = c.optString("reading", ""),
                        comment = if (c.isNull("comment")) null else c.optString("comment"),
                        score = c.optDouble("score", 0.0),
                        kind = c.optInt("kind", 0)
                    )
                )
            }
            EngineOutput(
                consumed = obj.optBoolean("consumed", false),
                commitText = if (obj.isNull("commitText")) null else obj.optString("commitText"),
                preeditText = if (obj.isNull("preeditText")) null else obj.optString("preeditText"),
                preeditCursor = obj.optInt("preeditCursor", 0),
                mode = InputMode.fromCode(obj.optInt("mode", fallbackMode.code)),
                highlightedIndex = obj.optInt("highlightedIndex", 0),
                candidates = candidates
            )
        } catch (_: Exception) {
            EngineOutput.empty(fallbackMode)
        }
    }

    fun parseEmojiList(json: String): List<EmojiEntry> {
        if (json.isBlank()) return emptyList()
        return try {
            val arr = JSONArray(json)
            val list = ArrayList<EmojiEntry>(arr.length())
            for (i in 0 until arr.length()) {
                val obj = arr.optJSONObject(i) ?: continue
                list.add(
                    EmojiEntry(
                        glyph = obj.optString("glyph", ""),
                        name = obj.optString("name", ""),
                        category = obj.optString("category", "")
                    )
                )
            }
            list
        } catch (_: Exception) {
            emptyList()
        }
    }

    fun parseSnippetList(json: String): List<SnippetEntry> {
        if (json.isBlank()) return emptyList()
        return try {
            val arr = JSONArray(json)
            val list = ArrayList<SnippetEntry>(arr.length())
            for (i in 0 until arr.length()) {
                val obj = arr.optJSONObject(i) ?: continue
                list.add(
                    SnippetEntry(
                        id = obj.optLong("id", 0L),
                        trigger = if (obj.isNull("trigger")) null else obj.optString("trigger"),
                        label = obj.optString("label", ""),
                        text = obj.optString("text", ""),
                        pinned = obj.optBoolean("pinned", false)
                    )
                )
            }
            list
        } catch (_: Exception) {
            emptyList()
        }
    }
}
