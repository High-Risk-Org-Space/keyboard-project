package com.kbime.android.engine

/** Reads the opt-in on-device reranker preference. Default is OFF. */
object RerankPreference {
    /** Boolean preference: apply the on-device heuristic reranker. */
    const val KEY = "enable_rerank"

    /** Matches the Rust/C/JNI default: reranker off. */
    const val DEFAULT = false

    /** [getBoolean] is `SharedPreferences::getBoolean` (key, default) -> value. */
    fun read(getBoolean: (String, Boolean) -> Boolean): Boolean = getBoolean(KEY, DEFAULT)
}
