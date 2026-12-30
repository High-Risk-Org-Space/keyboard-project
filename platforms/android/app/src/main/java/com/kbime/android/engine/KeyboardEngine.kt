package com.kbime.android.engine

import android.text.InputType
import android.view.inputmethod.EditorInfo
import com.kbime.android.model.EmojiEntry
import com.kbime.android.model.EngineJsonParser
import com.kbime.android.model.EngineOutput
import com.kbime.android.model.InputMode
import com.kbime.android.model.KeyCodes
import com.kbime.android.model.SnippetEntry
import com.kbime.android.settings.FuzzySettings
import com.kbime.jni.KbEngineJni

/**
 * Determines whether an Android [EditorInfo] represents a sensitive/password input field
 * where user-habit learning must be disabled. Unknown (null) fields fail closed.
 */
object PasswordFieldPolicy {
    fun isSensitiveField(info: EditorInfo?): Boolean {
        if (info == null) return true
        return isSensitiveInputType(info.inputType, info.imeOptions)
    }

    fun isSensitiveInputType(inputType: Int, imeOptions: Int = 0): Boolean {
        val typeClass = inputType and InputType.TYPE_MASK_CLASS
        val variation = inputType and InputType.TYPE_MASK_VARIATION

        val isPasswordVariation = when (typeClass) {
            InputType.TYPE_CLASS_TEXT -> {
                variation == InputType.TYPE_TEXT_VARIATION_PASSWORD ||
                    variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD ||
                    variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD
            }
            InputType.TYPE_CLASS_NUMBER -> {
                variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD
            }
            else -> false
        }

        val hasNoPersonalizedLearning =
            (imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING) != 0

        return isPasswordVariation || hasNoPersonalizedLearning
    }
}

interface KeyboardEngine {
    val isReady: Boolean
    fun getMode(): InputMode
    fun setMode(mode: InputMode)
    fun toggleMode(): InputMode
    fun setSensitiveField(sensitive: Boolean)
    fun isSensitiveField(): Boolean
    fun reset()
    fun processKey(keyCode: Int, codepoint: Int, modifiers: Int, isPress: Boolean): EngineOutput
    fun selectCandidate(index: Int): EngineOutput
    /** Select by global index into the full candidate list (bar/dropdown taps). */
    fun selectCandidateGlobal(index: Int): EngineOutput
    fun nextPage(): EngineOutput
    fun prevPage(): EngineOutput
    fun commitRaw(): EngineOutput
    fun getEmoji(query: String? = null, category: String? = null): List<EmojiEntry>
    /** English completions for [prefix] from the dictionary lexicon. */
    fun enSuggestions(prefix: String, limit: Int = 8): List<String>
    /**
     * Next-word predictions for [context] (text before the cursor).
     * Empty in sensitive fields; callers must also guard.
     */
    fun predictNext(context: String, limit: Int = 8): List<String>
    fun snippetAdd(trigger: String?, label: String, text: String): Long
    fun snippetList(): List<SnippetEntry>
    fun snippetRemove(id: Long): Boolean
    fun saveUserData(): Boolean
    fun setCurrentDay(epochDay: Long)
    fun setFuzzy(fuzzy: FuzzySettings)
    fun setPinyinScheme(scheme: Int)
    fun setPageSize(pageSize: Int)
    fun setStatsEnabled(enable: Boolean)
    /** Per-day aggregate counters as JSON (export format; no text). */
    fun statsSnapshotJson(): String
    /** Aggregated today/7d/30d/retained counters as JSON (no text). */
    fun statsSummaryJson(): String
    /** Scrubbed incident bundle JSON for a user-initiated report. */
    fun userReportJson(
        appVersion: String,
        timestamp: String,
        note: String,
        includeStats: Boolean,
        clientKey: String,
        endpoint: String,
        route: String
    ): String
    /**
     * Scrubbed automatic crash/unexpected-state bundle JSON.
     * [stateType]/[tapSequence] are type labels only, never content.
     */
    fun autoReportJson(
        appVersion: String,
        timestamp: String,
        stateType: String,
        tapSequence: String,
        stackJoined: String,
        clientKey: String,
        endpoint: String,
        route: String
    ): String
    fun destroy()
}

/**
 * Production [KeyboardEngine] backed by `libkb_jni.so` via [KbEngineJni].
 */
class JniKeyboardEngine(
    dictPath: String?,
    userDbPath: String?,
    snippetPath: String? = null,
    statsPath: String? = null,
    maxCandidates: Int = 60,
    enableRerank: Boolean = false,
    enableLearning: Boolean = true
) : KeyboardEngine {

    private var handle: Long = 0L
    private var sensitive: Boolean = false

    init {
        if (KbEngineJni.isNativeLoaded) {
            handle = try {
                KbEngineJni.nativeCreate(
                dictPath = dictPath,
                userDbPath = userDbPath,
                snippetPath = snippetPath,
                statsPath = statsPath,
                maxCandidates = maxCandidates,
                enableRerank = enableRerank,
                enableLearning = enableLearning
                )
            } catch (_: Throwable) {
                // Missing/mismatched native symbol: run engine-less
                // (error banner) instead of crashing the IME.
                0L
            }
        }
    }

    /**
     * Every native call goes through here, so no tap can crash the
     * process. A throwable from inside the native engine may leave
     * its state corrupt, so it marks the engine dead ([handle] = 0,
     * error banner, raw-letter fallback). An [UnsatisfiedLinkError]
     * is different: the call never entered native code (a missing
     * JNI export), so engine state is untouched — return [default]
     * for that one call and keep the engine alive instead of
     * bricking the whole IME over one broken entry point.
     */
    private inline fun <T> native(default: T, block: () -> T): T {
        if (handle == 0L) return default
        return try {
            block()
        } catch (_: UnsatisfiedLinkError) {
            default
        } catch (_: Throwable) {
            handle = 0L
            default
        }
    }

    override val isReady: Boolean
        get() = handle != 0L

    override fun getMode(): InputMode =
        native(InputMode.ZH) { InputMode.fromCode(KbEngineJni.nativeGetMode(handle)) }

    override fun setMode(mode: InputMode) {
        native(Unit) { KbEngineJni.nativeSetMode(handle, mode.code) }
    }

    override fun toggleMode(): InputMode =
        native(InputMode.ZH) { InputMode.fromCode(KbEngineJni.nativeToggleMode(handle)) }

    override fun setSensitiveField(sensitive: Boolean) {
        // Local flag first: suppression must hold even if the native
        // call fails (the guard then marks the engine dead).
        this.sensitive = sensitive
        native(Unit) { KbEngineJni.nativeSetSensitive(handle, sensitive) }
    }

    override fun isSensitiveField(): Boolean = sensitive

    override fun reset() {
        native(Unit) { KbEngineJni.nativeReset(handle) }
    }

    override fun processKey(
        keyCode: Int,
        codepoint: Int,
        modifiers: Int,
        isPress: Boolean
    ): EngineOutput {
        val json = native("") {
            KbEngineJni.nativeProcessKey(handle, keyCode, codepoint, modifiers, isPress)
        }
        return EngineJsonParser.parseOutput(json, getMode())
    }

    override fun selectCandidate(index: Int): EngineOutput {
        val json = native("") { KbEngineJni.nativeSelectCandidate(handle, index) }
        return EngineJsonParser.parseOutput(json, getMode())
    }

    override fun selectCandidateGlobal(index: Int): EngineOutput {
        val json = native("") { KbEngineJni.nativeSelectCandidateGlobal(handle, index) }
        return EngineJsonParser.parseOutput(json, getMode())
    }

    // No dedicated JNI paging functions; the engine pages on PageUp/PageDown
    // key codes (0x21/0x22) through the existing processKey path.
    override fun nextPage(): EngineOutput =
        processKey(KeyCodes.PAGE_DOWN, 0, 0, true)

    override fun prevPage(): EngineOutput =
        processKey(KeyCodes.PAGE_UP, 0, 0, true)

    override fun commitRaw(): EngineOutput {
        val json = native("") { KbEngineJni.nativeCommitRaw(handle) }
        return EngineJsonParser.parseOutput(json, getMode())
    }

    override fun getEmoji(query: String?, category: String?): List<EmojiEntry> {
        val json = native("") { KbEngineJni.nativeGetEmoji(handle, query, category) }
        return EngineJsonParser.parseEmojiList(json)
    }

    override fun enSuggestions(prefix: String, limit: Int): List<String> {
        if (prefix.isEmpty()) return emptyList()
        val json = native("") { KbEngineJni.nativeEnSuggestions(handle, prefix, limit) }
        return try {
            val arr = org.json.JSONArray(json)
            List(arr.length()) { arr.optString(it) }.filter { it.isNotEmpty() }
        } catch (_: Exception) {
            emptyList()
        }
    }

    override fun predictNext(context: String, limit: Int): List<String> {
        if (sensitive || context.isBlank() || limit <= 0) return emptyList()
        val json = native("") { KbEngineJni.nativePredictNext(handle, context, limit) }
        return try {
            val arr = org.json.JSONArray(json)
            List(arr.length()) { arr.optString(it) }
                .map { it.trim() }
                .filter { it.isNotEmpty() }
                .distinct()
                .take(limit)
        } catch (_: Exception) {
            emptyList()
        }
    }

    override fun snippetAdd(trigger: String?, label: String, text: String): Long {
        if (label.isBlank() || text.isEmpty()) return 0L
        return native(0L) {
            KbEngineJni.nativeSnippetAdd(handle, trigger?.takeIf { it.isNotBlank() }, label, text)
        }
    }

    override fun snippetList(): List<SnippetEntry> {
        val json = native("") { KbEngineJni.nativeSnippetList(handle) }
        return EngineJsonParser.parseSnippetList(json)
    }

    override fun snippetRemove(id: Long): Boolean =
        native(false) { KbEngineJni.nativeSnippetRemove(handle, id) }

    override fun saveUserData(): Boolean {
        if (sensitive) return false
        return native(false) { KbEngineJni.nativeSaveUserData(handle) }
    }

    override fun setCurrentDay(epochDay: Long) {
        native(Unit) { KbEngineJni.nativeSetCurrentDay(handle, epochDay) }
    }

    override fun setFuzzy(fuzzy: FuzzySettings) {
        native(Unit) {
            KbEngineJni.nativeSetFuzzy(
                handle, fuzzy.zhZ, fuzzy.chC, fuzzy.shS, fuzzy.nL, fuzzy.fH,
                fuzzy.inIng, fuzzy.enEng, fuzzy.anAng, fuzzy.rL,
                fuzzy.ianIang, fuzzy.uanUang
            )
        }
    }

    override fun setPinyinScheme(scheme: Int) {
        native(Unit) { KbEngineJni.nativeSetPinyinScheme(handle, scheme) }
    }

    override fun setPageSize(pageSize: Int) {
        native(Unit) { KbEngineJni.nativeSetPageSize(handle, pageSize) }
    }

    override fun setStatsEnabled(enable: Boolean) {
        native(Unit) { KbEngineJni.nativeSetStatsEnabled(handle, enable) }
    }

    override fun statsSnapshotJson(): String =
        native("[]") { KbEngineJni.nativeStatsSnapshot(handle) }

    override fun statsSummaryJson(): String =
        native("{\"generatedDay\":0,\"windows\":[]}") {
            KbEngineJni.nativeStatsSummary(handle)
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
        return native("{}") {
            KbEngineJni.nativeUserReport(
                handle, "kb-ime-android", appVersion, "android", timestamp,
                "android-arm64", note, includeStats, clientKey, endpoint, route
            )
        }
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
    ): String = native("{}") {
        KbEngineJni.nativeAutoReport(
            handle, "kb-ime-android", appVersion, "android", timestamp,
            "android-arm64", stateType, tapSequence, stackJoined,
            clientKey, endpoint, route
        )
    }

    override fun destroy() {
        native(Unit) { KbEngineJni.nativeDestroy(handle) }
        handle = 0L
    }
}
