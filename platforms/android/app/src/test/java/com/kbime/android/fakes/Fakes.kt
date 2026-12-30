package com.kbime.android.fakes

import android.view.KeyEvent
import android.view.inputmethod.BaseInputConnection
import com.kbime.android.engine.KeyboardEngine
import com.kbime.android.model.CandidateItem
import com.kbime.android.model.EmojiEntry
import com.kbime.android.model.EngineOutput
import com.kbime.android.model.InputMode
import com.kbime.android.model.KeyCodes
import com.kbime.android.model.SnippetEntry
import com.kbime.android.settings.FuzzySettings

/**
 * Deterministic in-memory [KeyboardEngine] for Robolectric tests.
 *
 * Simulates just enough composition behaviour to drive the service:
 * ZH letters build a preedit with fixed candidates, space / candidate
 * selection commits, backspace edits the preedit; EN letters commit
 * directly. Every call is recorded (method name plus any string
 * argument) so privacy tests can prove typed/clipboard content never
 * reaches the engine's learning/stats/snippet/report surfaces.
 */
class FakeKeyboardEngine : KeyboardEngine {

    override var isReady: Boolean = true
    var currentMode: InputMode = InputMode.ZH
    var sensitive: Boolean = false
    var preedit: String = ""
        private set

    /** Method names in call order. */
    val calls = mutableListOf<String>()

    /** Every string argument ever passed to the engine. */
    val stringArgs = mutableListOf<String>()

    var saveUserDataCalls = 0
    var processKeyCalls = 0
    var predictNextCalls = 0
    var enSuggestionsCalls = 0
    var snippetAddCalls = 0
    var statsCalls = 0
    var destroyed = false

    /** When true, processKey throws (crash-guard tests). */
    var throwOnProcessKey = false

    private val snippets = mutableListOf<SnippetEntry>()
    private var nextSnippetId = 1L

    override fun getMode(): InputMode = currentMode

    override fun setMode(mode: InputMode) {
        calls += "setMode"
        this.currentMode = mode
        preedit = ""
    }

    override fun toggleMode(): InputMode {
        calls += "toggleMode"
        currentMode = if (currentMode == InputMode.ZH) InputMode.EN else InputMode.ZH
        preedit = ""
        return currentMode
    }

    override fun setSensitiveField(sensitive: Boolean) {
        calls += "setSensitiveField($sensitive)"
        this.sensitive = sensitive
        if (sensitive) preedit = ""
    }

    override fun isSensitiveField(): Boolean = sensitive

    override fun reset() {
        calls += "reset"
        preedit = ""
    }

    private fun output(
        consumed: Boolean = true,
        commit: String? = null
    ): EngineOutput = EngineOutput(
        consumed = consumed,
        commitText = commit,
        preeditText = preedit.ifEmpty { null },
        preeditCursor = preedit.length,
        mode = currentMode,
        highlightedIndex = 0,
        candidates = if (currentMode == InputMode.ZH && preedit.isNotEmpty()) {
            CANDIDATES
        } else {
            emptyList()
        }
    )

    override fun processKey(
        keyCode: Int,
        codepoint: Int,
        modifiers: Int,
        isPress: Boolean
    ): EngineOutput {
        calls += "processKey"
        processKeyCalls++
        if (throwOnProcessKey) throw IllegalStateException("fake engine failure")
        if (!isPress) return output(consumed = false)
        return when {
            keyCode == KeyCodes.BACKSPACE -> {
                if (preedit.isNotEmpty()) {
                    preedit = preedit.dropLast(1)
                    output()
                } else {
                    output(consumed = false)
                }
            }
            keyCode == KeyCodes.SPACE -> {
                if (preedit.isNotEmpty()) {
                    preedit = ""
                    output(commit = CANDIDATES[0].text)
                } else {
                    output(consumed = false)
                }
            }
            keyCode == KeyCodes.ENTER -> {
                val raw = preedit
                preedit = ""
                output(commit = raw.ifEmpty { null })
            }
            codepoint > 0 -> {
                val ch = String(Character.toChars(codepoint))
                if (currentMode == InputMode.ZH && ch.all { it.isLetter() }) {
                    preedit += ch
                    output()
                } else {
                    output(commit = ch)
                }
            }
            else -> output(consumed = false)
        }
    }

    override fun selectCandidate(index: Int): EngineOutput =
        selectCandidateGlobal(index)

    override fun selectCandidateGlobal(index: Int): EngineOutput {
        calls += "selectCandidateGlobal"
        val item = CANDIDATES.getOrNull(index) ?: return output(consumed = false)
        preedit = ""
        return output(commit = item.text)
    }

    override fun nextPage(): EngineOutput = output(consumed = false)
    override fun prevPage(): EngineOutput = output(consumed = false)

    override fun commitRaw(): EngineOutput {
        calls += "commitRaw"
        val raw = preedit
        preedit = ""
        return output(commit = raw.ifEmpty { null })
    }

    override fun getEmoji(query: String?, category: String?): List<EmojiEntry> {
        calls += "getEmoji"
        query?.let { stringArgs += it }
        return listOf(EmojiEntry("😀", "grinning", "emoji"))
    }

    override fun enSuggestions(prefix: String, limit: Int): List<String> {
        calls += "enSuggestions"
        enSuggestionsCalls++
        stringArgs += prefix
        if (sensitive) return emptyList()
        return listOf(prefix + "s", prefix + "ing").take(limit)
    }

    override fun predictNext(context: String, limit: Int): List<String> {
        calls += "predictNext"
        predictNextCalls++
        stringArgs += context
        if (sensitive) return emptyList()
        return listOf("the", "a").take(limit)
    }

    override fun snippetAdd(trigger: String?, label: String, text: String): Long {
        calls += "snippetAdd"
        snippetAddCalls++
        stringArgs += listOfNotNull(trigger, label, text)
        val id = nextSnippetId++
        snippets += SnippetEntry(id, trigger, label, text, pinned = false)
        return id
    }

    override fun snippetList(): List<SnippetEntry> {
        calls += "snippetList"
        return snippets.toList()
    }

    override fun snippetRemove(id: Long): Boolean {
        calls += "snippetRemove"
        return snippets.removeAll { it.id == id }
    }

    override fun saveUserData(): Boolean {
        calls += "saveUserData"
        saveUserDataCalls++
        return !sensitive
    }

    override fun setCurrentDay(epochDay: Long) {
        calls += "setCurrentDay"
    }

    override fun setFuzzy(fuzzy: FuzzySettings) {
        calls += "setFuzzy"
    }

    override fun setPinyinScheme(scheme: Int) {
        calls += "setPinyinScheme"
    }

    override fun setPageSize(pageSize: Int) {
        calls += "setPageSize"
    }

    override fun setStatsEnabled(enable: Boolean) {
        calls += "setStatsEnabled($enable)"
    }

    override fun statsSnapshotJson(): String {
        calls += "statsSnapshotJson"
        statsCalls++
        return "[]"
    }

    override fun statsSummaryJson(): String {
        calls += "statsSummaryJson"
        statsCalls++
        return "{\"generatedDay\":0,\"windows\":[]}"
    }

    override fun userReportJson(
        appVersion: String,
        timestamp: String,
        note: String,
        includeStats: Boolean,
        clientKey: String,
        endpoint: String,
        route: String
    ): String {
        calls += "userReportJson"
        stringArgs += note
        return "{}"
    }

    override fun autoReportJson(
        appVersion: String,
        timestamp: String,
        stateType: String,
        tapSequence: String,
        stackJoined: String,
        clientKey: String,
        endpoint: String,
        route: String
    ): String {
        calls += "autoReportJson"
        stringArgs += listOf(stateType, tapSequence, stackJoined)
        return "{}"
    }

    override fun destroy() {
        calls += "destroy"
        destroyed = true
    }

    companion object {
        /** Fixed candidate list shown while composing in ZH mode. */
        val CANDIDATES = listOf(
            CandidateItem("你", "ni", null, 9.2, 0),
            CandidateItem("呢", "ne", null, 5.0, 0),
            CandidateItem("尼", "ni", null, 4.0, 0)
        )
    }
}

/**
 * Minimal editor model behind an [android.view.inputmethod.InputConnection]:
 * committed text plus a composing region at the end, cursor always at
 * the end. Records editor actions and key events for assertions.
 */
class FakeInputConnection : BaseInputConnection(
    android.view.View(androidx.test.core.app.ApplicationProvider.getApplicationContext()),
    true
) {

    private val committed = StringBuilder()
    private var composing: String = ""

    val editorActions = mutableListOf<Int>()
    val keyEvents = mutableListOf<Int>()

    /** Text the user would see (committed + composing). */
    val visibleText: String get() = committed.toString() + composing

    val committedText: String get() = committed.toString()

    override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
        composing = ""
        if (!text.isNullOrEmpty()) committed.append(text)
        return true
    }

    override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
        composing = text?.toString().orEmpty()
        return true
    }

    override fun finishComposingText(): Boolean {
        committed.append(composing)
        composing = ""
        return true
    }

    override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
        var remaining = beforeLength
        if (composing.isNotEmpty()) {
            val drop = minOf(remaining, composing.length)
            composing = composing.dropLast(drop)
            remaining -= drop
        }
        if (remaining > 0 && committed.isNotEmpty()) {
            val drop = minOf(remaining, committed.length)
            committed.delete(committed.length - drop, committed.length)
        }
        return true
    }

    override fun getTextBeforeCursor(n: Int, flags: Int): CharSequence {
        val visible = visibleText
        return visible.takeLast(n)
    }

    override fun getTextAfterCursor(n: Int, flags: Int): CharSequence = ""

    override fun getSelectedText(flags: Int): CharSequence? = null

    override fun performEditorAction(editorAction: Int): Boolean {
        editorActions += editorAction
        return true
    }

    override fun sendKeyEvent(event: KeyEvent?): Boolean {
        if (event != null) {
            keyEvents += event.keyCode
            if (event.action == KeyEvent.ACTION_DOWN &&
                event.keyCode == KeyEvent.KEYCODE_DEL
            ) {
                deleteSurroundingText(1, 0)
            }
        }
        return true
    }

    override fun beginBatchEdit(): Boolean = true
    override fun endBatchEdit(): Boolean = true
}
