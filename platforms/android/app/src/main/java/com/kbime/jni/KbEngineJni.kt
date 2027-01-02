package com.kbime.jni

/**
 * JNI bridge to the Rust `libkb_jni.so` native library (`crates/kb-jni`).
 *
 * Package, class name, and external method signatures must match `crates/kb-jni`.
 */
object KbEngineJni {
    @Volatile
    var isNativeLoaded: Boolean = false
        private set

    init {
        isNativeLoaded = try {
            System.loadLibrary("kb_jni")
            true
        } catch (_: UnsatisfiedLinkError) {
            false
        }
    }

    external fun nativeCreate(
        dictPath: String?,
        userDbPath: String?,
        snippetPath: String?,
        statsPath: String?,
        maxCandidates: Int,
        enableRerank: Boolean,
        enableLearning: Boolean
    ): Long

    external fun nativeDestroy(handle: Long)

    external fun nativeGetMode(handle: Long): Int

    external fun nativeSetMode(handle: Long, mode: Int)

    external fun nativeToggleMode(handle: Long): Int

    external fun nativeSetSensitive(handle: Long, sensitive: Boolean)

    external fun nativeReset(handle: Long)

    external fun nativeSaveUserData(handle: Long): Boolean

    /** Local epoch day (days since 1970-01-01) for daily aggregate stats. */
    external fun nativeSetCurrentDay(handle: Long, day: Long)

    external fun nativeSetFuzzy(
        handle: Long,
        zhZ: Boolean,
        chC: Boolean,
        shS: Boolean,
        nL: Boolean,
        fH: Boolean,
        inIng: Boolean,
        enEng: Boolean,
        anAng: Boolean,
        rL: Boolean,
        ianIang: Boolean,
        uanUang: Boolean
    )

    /**
     * Typing scheme: 0 = full Pinyin (default), 1 = Microsoft, 2 = Xiaohe, 3 = Natural Code
     * Double Pinyin. Unknown ids are ignored; a change cancels any in-progress composition.
     */
    external fun nativeSetPinyinScheme(handle: Long, scheme: Int)

    /** Candidates per page (engine clamps to 3..9). */
    external fun nativeSetPageSize(handle: Long, pageSize: Int)

    /** Local daily aggregate counters on/off. */
    external fun nativeSetStatsEnabled(handle: Long, enable: Boolean)

    external fun nativeProcessKey(
        handle: Long,
        keyCode: Int,
        codepoint: Int,
        modifiers: Int,
        isPress: Boolean
    ): String

    external fun nativeSelectCandidate(handle: Long, index: Int): String

    /**
     * Select by index into the full candidate list (not page-relative).
     * The candidate bar scrolls and the dropdown grids the full list
     * (up to maxCandidates), so taps carry global indices.
     */
    external fun nativeSelectCandidateGlobal(handle: Long, index: Int): String

    external fun nativeCommitRaw(handle: Long): String

    external fun nativeGetEmoji(
        handle: Long,
        query: String?,
        category: String?
    ): String

    /** JSON array of English completions for [prefix], most frequent first. */
    external fun nativeEnSuggestions(handle: Long, prefix: String, limit: Int): String

    /**
     * JSON array of next-word predictions for the text in [context]
     * (the text before the cursor, most recent last). Returns an empty
     * array in sensitive fields; the host also guards before calling.
     */
    external fun nativePredictNext(handle: Long, context: String, limit: Int): String

    /** Save an explicit user snippet; returns its id, or 0 on failure. */
    external fun nativeSnippetAdd(
        handle: Long,
        trigger: String?,
        label: String,
        text: String
    ): Long

    /** JSON array of {id, trigger, label, text, pinned}. */
    external fun nativeSnippetList(handle: Long): String

    external fun nativeSnippetRemove(handle: Long, id: Long): Boolean

    /** JSON array of local daily aggregate counters (no text). */
    external fun nativeStatsSnapshot(handle: Long): String

    /** JSON object of aggregated today/7d/30d/retained counters (no text). */
    external fun nativeStatsSummary(handle: Long): String

    /**
     * Incident-inbox bundle JSON for a user-initiated report. Endpoint,
     * route and client key are user-entered after install and redacted
     * verbatim from the bundle; the host performs the POST.
     */
    external fun nativeUserReport(
        handle: Long,
        app: String,
        appVersion: String,
        hostLabel: String,
        timestamp: String,
        platform: String,
        note: String,
        includeStats: Boolean,
        clientKey: String,
        endpoint: String,
        route: String
    ): String

    /**
     * Automatic crash/unexpected-state bundle JSON. [stateType] and
     * [tapSequence] are type labels only (never typed text);
     * [stackJoined] is newline-separated class.method frames.
     */
    external fun nativeAutoReport(
        handle: Long,
        app: String,
        appVersion: String,
        hostLabel: String,
        timestamp: String,
        platform: String,
        stateType: String,
        tapSequence: String,
        stackJoined: String,
        clientKey: String,
        endpoint: String,
        route: String
    ): String
}
