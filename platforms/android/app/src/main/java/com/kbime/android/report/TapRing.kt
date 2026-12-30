package com.kbime.android.report

/**
 * Tap *types* only — never the exact letter/digit/symbol, never
 * candidate text, never app names. This is the complete vocabulary
 * an automatic crash report may contain about what the user did.
 */
enum class TapType(val label: String) {
    LETTER("letter"),
    DIGIT("digit"),
    SYMBOL("symbol"),
    SPACE("space"),
    BACKSPACE("backspace"),
    ENTER("enter"),
    MODE_SWITCH_ZH("mode-switch-zh"),
    MODE_SWITCH_EN("mode-switch-en"),
    CANDIDATE_SELECT("candidate-select"),
    TOOLBAR("toolbar"),
    SETTINGS_OPEN("settings-open"),
    DRAWER("drawer"),
    GESTURE("gesture"),
    SHIFT("shift"),
    GLOBE("globe")
}

/** Classify a committed char into a tap type without retaining it. */
fun tapTypeOf(text: String): TapType {
    val c = text.firstOrNull() ?: return TapType.SYMBOL
    return when {
        c.isLetter() -> TapType.LETTER
        c.isDigit() -> TapType.DIGIT
        else -> TapType.SYMBOL
    }
}

/**
 * Fixed-size ring of the last [CAPACITY] tap types, for automatic
 * crash/unexpected-state reports. In-memory only, never persisted.
 * The service records nothing while a sensitive field is active
 * (not even tap types) and clears the ring when one becomes active.
 */
class TapRing(private val capacity: Int = CAPACITY) {
    private val items = ArrayDeque<TapType>()

    @Synchronized
    fun record(type: TapType) {
        items.addLast(type)
        while (items.size > capacity) items.removeFirst()
    }

    @Synchronized
    fun clear() = items.clear()

    /** Comma-joined type labels, oldest first. Types only. */
    @Synchronized
    fun snapshot(): String = items.joinToString(",") { it.label }

    @Synchronized
    fun size(): Int = items.size

    companion object {
        const val CAPACITY = 20
    }
}

/**
 * Local dedupe/rate-limit for automatic reports: at most one report
 * per distinct state type per [WINDOW_MS], and a hard cap per
 * process, so a crash loop cannot spam the inbox. Pure logic with
 * an injected clock for tests.
 */
class AutoReportGate(
    private val windowMs: Long = WINDOW_MS,
    private val maxPerProcess: Int = MAX_PER_PROCESS
) {
    private val lastSentByState = HashMap<String, Long>()
    private var sentCount = 0

    @Synchronized
    fun shouldSend(stateType: String, nowMs: Long): Boolean {
        if (sentCount >= maxPerProcess) return false
        val last = lastSentByState[stateType]
        if (last != null && nowMs - last < windowMs) return false
        lastSentByState[stateType] = nowMs
        sentCount++
        return true
    }

    companion object {
        const val WINDOW_MS = 10 * 60 * 1000L
        const val MAX_PER_PROCESS = 5
    }
}
