package com.kbime.android.ui

import com.kbime.android.model.CandidateItem
import com.kbime.android.model.InputMode

enum class KeyAction {
    CHAR,
    SHIFT,
    BACKSPACE,
    ENTER,
    SPACE,
    MODE_TOGGLE,
    SYMBOLS_TOGGLE,
    KEYPAD_TOGGLE,
    COMMA,
    PERIOD,
    GLOBE
}

data class KeySpec(
    val label: String,
    val flickUpLabel: String? = null,
    val action: KeyAction = KeyAction.CHAR,
    val weight: Float = 1f,
    val isSpecial: Boolean = false,
    /** Text committed on tap when it differs from [label] (e.g. "?。" -> "。"). */
    val commitText: String? = null
) {
    /** Text a tap commits for CHAR/COMMA/PERIOD keys. */
    val tapText: String get() = commitText ?: label
}

enum class KeyboardLayer {
    ALPHA,

    /** Manual 123 numbers & symbols keypad (screen C06). */
    KEYPAD,

    /** Symbols page 1 (screen C07), via the 符 key. */
    SYMBOLS,

    /** Symbols page 2, extensive (screen C08). */
    SYMBOLS_EXT
}

/**
 * Pure-Kotlin layout & flick-gesture helper for [QwertyKeyboardView].
 */
object KeyboardLayout {
    /** Number-row height relative to a letter row (~36dp vs ~50dp). */
    const val NUMBER_ROW_WEIGHT = 0.72f

    fun rows(
        layer: KeyboardLayer,
        mode: InputMode,
        shifted: Boolean,
        showNumberRow: Boolean = true,
        enterLabel: String = "Return"
    ): List<List<KeySpec>> {
        return when (layer) {
            KeyboardLayer.ALPHA ->
                alphaRows(mode, shifted, showNumberRow, enterLabel)
            // Keypad/symbol layers already lead with a digit row, so
            // the number bar only applies to the alpha layer.
            KeyboardLayer.KEYPAD -> keypadRows(mode, enterLabel)
            KeyboardLayer.SYMBOLS -> symbolRows(mode, enterLabel, extensive = false)
            KeyboardLayer.SYMBOLS_EXT -> symbolRows(mode, enterLabel, extensive = true)
        }
    }

    /** Relative height of each row returned by [rows]. */
    fun rowWeights(layer: KeyboardLayer, showNumberRow: Boolean): List<Float> =
        when {
            layer == KeyboardLayer.ALPHA && showNumberRow ->
                listOf(NUMBER_ROW_WEIGHT, 1f, 1f, 1f, 1f)
            // Keypad: four calculator rows + bottom row.
            layer == KeyboardLayer.KEYPAD -> listOf(1f, 1f, 1f, 1f, 0.85f)
            else -> listOf(1f, 1f, 1f, 1f)
        }

    /**
     * Total row weight the keyboard height is sized for, regardless of
     * layer, so switching to symbols (whose rows stretch to fill)
     * doesn't change the keyboard height.
     */
    fun totalRowWeight(showNumberRow: Boolean): Float =
        if (showNumberRow) 4f + NUMBER_ROW_WEIGHT else 4f

    private fun alphaRows(mode: InputMode, shifted: Boolean, showNumberRow: Boolean, enterLabel: String): List<List<KeySpec>> {
        val row1Chars = listOf(
            "q" to "1", "w" to "2", "e" to "3", "r" to "4", "t" to "5",
            "y" to "6", "u" to "7", "i" to "8", "o" to "9", "p" to "0"
        )
        val row2Chars = listOf(
            "a" to "@", "s" to "#", "d" to "$", "f" to "%", "g" to "&",
            "h" to "*", "j" to "-", "k" to "+", "l" to "("
        )
        val row3Chars = listOf(
            "z" to ")", "x" to "!", "c" to "?", "v" to ":", "b" to ";",
            "n" to "/", "m" to "'"
        )

        fun formatChar(ch: String): String =
            if (mode == InputMode.EN && shifted) ch.uppercase() else ch

        val r1 = row1Chars.map { (c, f) -> KeySpec(formatChar(c), f) }
        val r2 = row2Chars.map { (c, f) -> KeySpec(formatChar(c), f) }

        val r3 = buildList {
            add(KeySpec("⇧", null, KeyAction.SHIFT, weight = 1.5f, isSpecial = true))
            row3Chars.forEach { (c, f) -> add(KeySpec(formatChar(c), f)) }
            add(KeySpec("⌫", null, KeyAction.BACKSPACE, weight = 1.5f, isSpecial = true))
        }

        val rows = listOf(r1, r2, r3, bottomRow(mode, KeyboardLayer.ALPHA, enterLabel))
        if (!showNumberRow) return rows
        // Dedicated number bar above QWERTY. Digits go through the
        // normal char path, so in Chinese composition a digit still
        // selects the corresponding candidate via the engine.
        val numberRow = listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "0")
            .map { KeySpec(it) }
        return listOf(numberRow) + rows
    }

    /** Manual 123 keypad (C06): calculator digits + common symbols. */
    private fun keypadRows(mode: InputMode, enterLabel: String): List<List<KeySpec>> {
        fun k(label: String, weight: Float = 1f, special: Boolean = false) =
            KeySpec(label, null, KeyAction.CHAR, weight, special)
        return listOf(
            listOf(k("1"), k("2"), k("3"), k("-", special = true)),
            listOf(k("4"), k("5"), k("6"), k("+", special = true)),
            listOf(k("7"), k("8"), k("9"),
                KeySpec("⌫", null, KeyAction.BACKSPACE, 1f, isSpecial = true)),
            listOf(k(","), k("0"), k("."),
                KeySpec(enterLabel, null, KeyAction.ENTER, 1f, isSpecial = true)),
            bottomRow(mode, KeyboardLayer.KEYPAD, enterLabel)
        )
    }

    private fun symbolRows(
        mode: InputMode,
        enterLabel: String,
        extensive: Boolean
    ): List<List<KeySpec>> {
        val layer = if (extensive) KeyboardLayer.SYMBOLS_EXT else KeyboardLayer.SYMBOLS
        if (!extensive) {
            val r1 = listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "0")
                .map { KeySpec(it) }
            val r2 = listOf("@", "#", "$", "_", "&", "-", "+", "(", ")", "/")
                .map { KeySpec(it) }
            val r3 = buildList {
                add(KeySpec("~", null, KeyAction.CHAR, weight = 1.2f, isSpecial = true))
                listOf("*", "\"", "'", ":", ";", "!", "?").forEach { add(KeySpec(it)) }
                add(KeySpec("⌫", null, KeyAction.BACKSPACE, weight = 1.5f, isSpecial = true))
            }
            return listOf(r1, r2, r3, bottomRow(mode, layer, enterLabel))
        }
        // Extensive page: brackets, math, currency, CJK punctuation.
        val r1 = listOf("[", "]", "{", "}", "<", ">", "\\", "|", "^", "`")
            .map { KeySpec(it) }
        val r2 = listOf("=", "%", "‰", "°", "×", "÷", "±", "≈", "≠", "∞")
            .map { KeySpec(it) }
        val r3 = buildList {
            add(KeySpec("¥", null, KeyAction.CHAR, weight = 1.2f, isSpecial = true))
            listOf("€", "£", "《", "》", "「", "」", "…").forEach { add(KeySpec(it)) }
            add(KeySpec("⌫", null, KeyAction.BACKSPACE, weight = 1.5f, isSpecial = true))
        }
        return listOf(r1, r2, r3, bottomRow(mode, layer, enterLabel))
    }

    /**
     * Bottom row as drawn (2026-12-29 spec): 123 | 符 | comma | wide
     * space labelled with the language | period | action label.
     * 123 opens the manual keypad, 符 the symbol pages (tap again for
     * the extensive page); on those layers the same keys read ABC /
     * 123 / 符 to get back. Comma and period flick up for 、/； and
     * ？/?, long-press opens the limited symbol palette. IME
     * switching lives in the bottom nav bar (hold EN/ZH).
     */
    private fun bottomRow(
        mode: InputMode,
        layer: KeyboardLayer,
        enterLabel: String
    ): List<KeySpec> {
        val zh = mode == InputMode.ZH
        val keypadLabel = if (layer == KeyboardLayer.KEYPAD) "ABC" else "123"
        val symbolLabel = when (layer) {
            KeyboardLayer.SYMBOLS -> "更多"
            KeyboardLayer.SYMBOLS_EXT -> "ABC"
            else -> "符"
        }
        return listOf(
            KeySpec(
                keypadLabel, null,
                KeyAction.KEYPAD_TOGGLE, weight = 1.3f, isSpecial = true
            ),
            KeySpec(
                symbolLabel, null,
                KeyAction.SYMBOLS_TOGGLE, weight = 1.0f, isSpecial = true
            ),
            KeySpec(
                if (zh) "，" else ",", if (zh) "、" else ";",
                KeyAction.COMMA, weight = 1.0f
            ),
            KeySpec(
                if (zh) "中文" else "English", null,
                KeyAction.SPACE, weight = 3.4f
            ),
            KeySpec(
                if (zh) "。" else ".", if (zh) "？" else "?",
                KeyAction.PERIOD, weight = 1.0f
            ),
            KeySpec(enterLabel, null, KeyAction.ENTER, weight = 1.5f, isSpecial = true)
        )
    }
}

/** A key's drawn rectangle, in view coordinates. */
data class KeyRect(
    val spec: KeySpec,
    val left: Float,
    val top: Float,
    val right: Float,
    val bottom: Float
) {
    fun contains(x: Float, y: Float): Boolean =
        x >= left && x < right && y >= top && y < bottom

    /** Squared distance from (x, y) to this rect (0 when inside). */
    fun distanceSq(x: Float, y: Float): Float {
        val dx = when {
            x < left -> left - x
            x >= right -> x - right
            else -> 0f
        }
        val dy = when {
            y < top -> top - y
            y >= bottom -> y - bottom
            else -> 0f
        }
        return dx * dx + dy * dy
    }

    fun centerDistanceSq(x: Float, y: Float): Float {
        val dx = x - (left + right) / 2f
        val dy = y - (top + bottom) / 2f
        return dx * dx + dy * dy
    }
}

/**
 * Touch resolution with no dead zones: a tap in the gap between keys (or
 * outside the outermost keys) resolves to the nearest surrounding key
 * instead of being dropped. Inside a key, that key wins; in a gap, the
 * closest rect wins, ties broken by center distance.
 *
 * When [predicted] next letters are given (Sogou-style dynamic key
 * enlargement), those keys get a larger effective touch target: their
 * signed distance to the tap is discounted and reduced by a bonus
 * margin, so gap taps and taps just inside a neighbour's edge resolve
 * to the predicted key, while taps near a neighbour's centre are
 * unaffected. Key geometry itself never changes.
 */
object KeyHitTest {
    /** Distance multiplier for predicted keys (lower = larger target). */
    const val PREDICTED_DISTANCE_DISCOUNT = 0.55f

    /** Extra target margin for predicted keys, as a fraction of key width. */
    const val PREDICTED_BONUS_FRACTION = 0.18f

    fun nearest(
        rects: List<KeyRect>,
        x: Float,
        y: Float,
        predicted: Set<Char> = emptySet()
    ): KeyRect? {
        if (rects.isEmpty()) return null
        if (predicted.isEmpty()) {
            rects.firstOrNull { it.contains(x, y) }?.let { return it }
            return rects.minWithOrNull(
                compareBy<KeyRect> { it.distanceSq(x, y) }
                    .thenBy { it.centerDistanceSq(x, y) }
            )
        }
        return rects.minWithOrNull(
            compareBy<KeyRect> { effectiveDistance(it, x, y, predicted) }
                .thenBy { it.centerDistanceSq(x, y) }
        )
    }

    /**
     * Signed distance to [rect] (negative inside, by depth to the
     * nearest edge), discounted for predicted keys.
     */
    fun effectiveDistance(
        rect: KeyRect,
        x: Float,
        y: Float,
        predicted: Set<Char>
    ): Float {
        val signed = signedDistance(rect, x, y)
        val label = rect.spec.label
        val isPredicted = label.length == 1 &&
            label[0].lowercaseChar() in predicted
        if (!isPredicted) return signed
        val bonus = (rect.right - rect.left) * PREDICTED_BONUS_FRACTION
        return if (signed > 0f) {
            signed * PREDICTED_DISTANCE_DISCOUNT - bonus
        } else {
            signed - bonus
        }
    }

    /** Outside: Euclidean distance to the rect. Inside: -depth to edge. */
    fun signedDistance(rect: KeyRect, x: Float, y: Float): Float {
        val dx = when {
            x < rect.left -> rect.left - x
            x >= rect.right -> x - rect.right
            else -> 0f
        }
        val dy = when {
            y < rect.top -> rect.top - y
            y >= rect.bottom -> y - rect.bottom
            else -> 0f
        }
        if (dx > 0f || dy > 0f) return kotlin.math.hypot(dx, dy)
        val depth = minOf(x - rect.left, rect.right - x, y - rect.top, rect.bottom - y)
        return -depth
    }
}

/**
 * Long-press policy for letter/symbol keys: holding a key with a
 * flick-up symbol for [LONG_PRESS_MS] commits that symbol (the
 * obvious, discoverable counterpart to flick-up). Movement beyond
 * the slop threshold cancels it, so flicks and swipes never trigger
 * it, and a normal tap is unaffected.
 */
object LongPressPolicy {
    const val LONG_PRESS_MS = 350L

    fun shouldCommit(
        downTimeMs: Long,
        nowMs: Long,
        maxMovePx: Float,
        slopPx: Float,
        alreadyTriggered: Boolean
    ): Boolean =
        !alreadyTriggered &&
            nowMs - downTimeMs >= LONG_PRESS_MS &&
            maxMovePx <= slopPx
}

/**
 * Likely next letters while typing, used to enlarge those keys'
 * touch targets (see [KeyHitTest]) and tint them. Pure logic.
 *
 * Chinese: derived from candidate readings versus the raw pinyin
 * typed so far — the next letter of each candidate's reading after
 * the typed prefix, in candidate rank order. Falls back to a
 * pinyin-valid-next-letter table when readings are unavailable.
 * English: next letters of completions of the current word.
 */
object PredictedNextLetters {
    const val MAX_PREDICTED = 6

    fun forState(
        mode: InputMode,
        preedit: String?,
        candidates: List<CandidateItem>,
        enSuggestions: List<String>
    ): Set<Char> = when (mode) {
        InputMode.ZH -> {
            if (preedit.isNullOrEmpty()) {
                emptySet()
            } else {
                fromCandidateReadings(preedit, candidates.map { it.reading })
                    .ifEmpty { pinyinFallback(preedit) }
            }
        }
        InputMode.EN -> {
            val word = enSuggestions.firstOrNull().orEmpty()
            if (word.isEmpty()) emptySet()
            else fromEnglishSuggestions(word, enSuggestions)
        }
    }

    fun fromCandidateReadings(
        rawInput: String,
        readings: List<String>,
        limit: Int = MAX_PREDICTED
    ): Set<Char> {
        val raw = lettersOnly(rawInput)
        if (raw.isEmpty()) return emptySet()
        val out = LinkedHashSet<Char>()
        for (reading in readings) {
            if (out.size >= limit) break
            val syllables = syllablesOf(reading)
            if (syllables.isEmpty()) continue
            val joined = syllables.joinToString("")
            when {
                joined.length > raw.length && joined.startsWith(raw) ->
                    out.add(joined[raw.length])
                // Abbreviated input (syllable initials only, e.g. "jt"
                // for jin tian): next likely key spells out the last
                // syllable.
                syllables.size == raw.length &&
                    syllables.map { it.first() }.joinToString("") == raw &&
                    syllables.last().length > 1 ->
                    out.add(syllables.last()[1])
            }
        }
        return out
    }

    fun fromEnglishSuggestions(
        currentWord: String,
        suggestions: List<String>,
        limit: Int = MAX_PREDICTED
    ): Set<Char> {
        val word = currentWord.lowercase()
        if (word.isEmpty()) return emptySet()
        val out = LinkedHashSet<Char>()
        for (suggestion in suggestions) {
            if (out.size >= limit) break
            val lower = suggestion.lowercase()
            if (lower.length > word.length && lower.startsWith(word)) {
                val next = lower[word.length]
                if (next.isLetter()) out.add(next)
            }
        }
        return out
    }

    /**
     * Pinyin-valid next letters for the trailing syllable fragment of
     * [rawInput], from a generated initial×final syllable set. Coarse
     * (it over-generates syllables), so only a fallback when candidate
     * readings give nothing.
     */
    fun pinyinFallback(rawInput: String, limit: Int = 8): Set<Char> {
        val raw = lettersOnly(rawInput)
        if (raw.isEmpty()) return emptySet()
        // Longest trailing fragment that could start a syllable.
        for (len in minOf(raw.length, 6) downTo 1) {
            val fragment = raw.takeLast(len)
            val next = LinkedHashSet<Char>()
            var isCompleteSyllable = false
            for (syllable in SYLLABLES) {
                if (syllable == fragment) isCompleteSyllable = true
                if (syllable.length > fragment.length &&
                    syllable.startsWith(fragment)
                ) {
                    next.add(syllable[fragment.length])
                }
            }
            if (next.isNotEmpty() || isCompleteSyllable) {
                // A complete syllable can be followed by any initial,
                // which is too broad to enlarge; only the within-
                // syllable continuations are useful.
                return next.take(limit).toSet()
            }
        }
        return emptySet()
    }

    private fun lettersOnly(text: String): String =
        normalize(text).filter { it in 'a'..'z' }

    private fun syllablesOf(reading: String): List<String> =
        normalize(reading).split(Regex("[^a-z]+")).filter { it.isNotEmpty() }

    /** Lowercase and strip tone marks (ā->a, ü->u). */
    private fun normalize(text: String): String {
        val decomposed = java.text.Normalizer.normalize(
            text.lowercase(), java.text.Normalizer.Form.NFD
        )
        return decomposed.filter { Character.getType(it) != Character.NON_SPACING_MARK.toInt() }
    }

    private val INITIALS = listOf(
        "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h",
        "j", "q", "x", "zh", "ch", "sh", "r", "z", "c", "s", "y", "w"
    )
    private val FINALS = listOf(
        "a", "o", "e", "i", "u", "v", "ai", "ei", "ao", "ou",
        "an", "en", "ang", "eng", "ong", "ia", "ie", "iao", "iu",
        "ian", "in", "iang", "ing", "iong", "ua", "uo", "uai", "ui",
        "uan", "un", "uang", "ve", "van", "vn"
    )
    private val SYLLABLES: Set<String> = buildSet {
        addAll(FINALS)
        for (initial in INITIALS) {
            for (final in FINALS) {
                if (isPlausible(initial, final)) add(initial + final)
            }
        }
        // Syllabic / special finals typed as whole syllables.
        addAll(listOf("zhi", "chi", "shi", "ri", "zi", "ci", "si", "er"))
    }

    /** Coarse initial/final compatibility, enough for next letters. */
    private fun isPlausible(initial: String, final: String): Boolean = when (initial) {
        "j", "q", "x" -> final[0] == 'i' || final[0] == 'u'
        "g", "k", "h", "zh", "ch", "sh", "r", "z", "c", "s" ->
            final[0] != 'i' && final[0] != 'v'
        "b", "p", "m", "f" ->
            final[0] != 'v' && final !in setOf("iong", "ua", "uai", "uang", "uo")
        else -> final[0] != 'v'
    }
}

/**
 * Long-press comma/period symbol palette: a limited grid over the
 * keyboard, slide to highlight, release or tap to commit. Pure
 * symbol lists and cell geometry.
 *
 * Limited by design (2026-12-29 spec): letter keys already carry
 * flick-up/long-press symbols (Q-P digits; A @, S #, D $, F %, G &,
 * H *, J -, K +, L (; Z ), X !, C ?, V :, B ;, N /, M '; comma
 * flick ;/、, period flick ?/？), so the palette holds only
 * punctuation not assigned to a letter — no duplicates.
 */
object SymbolPalette {
    const val COLUMNS = 6

    /** 18 symbols, 6x3. */
    val EN_SYMBOLS: List<String> = listOf(
        ".", ",", "\"", "[", "]", "{",
        "}", "=", "\\", "|", "~", "^",
        "_", "<", ">", "`", "…", "—"
    )

    /** 12 symbols, 6x2: Chinese punctuation only, no ASCII duplicates. */
    val ZH_SYMBOLS: List<String> = listOf(
        "。", "，", "、", "…", "—", "·",
        "《", "》", "「", "」", "『", "』"
    )

    fun symbols(mode: InputMode): List<String> =
        if (mode == InputMode.ZH) ZH_SYMBOLS else EN_SYMBOLS

    fun rows(mode: InputMode): Int =
        (symbols(mode).size + COLUMNS - 1) / COLUMNS

    /**
     * Index of the palette cell containing ([x], [y]) within the
     * palette rect, or -1 when outside / past the last symbol.
     */
    fun cellIndexAt(
        x: Float,
        y: Float,
        left: Float,
        top: Float,
        right: Float,
        bottom: Float,
        symbolCount: Int
    ): Int {
        if (x < left || x >= right || y < top || y >= bottom) return -1
        val rowCount = (symbolCount + COLUMNS - 1) / COLUMNS
        if (rowCount == 0) return -1
        val col = ((x - left) / (right - left) * COLUMNS).toInt()
            .coerceIn(0, COLUMNS - 1)
        val row = ((y - top) / (bottom - top) * rowCount).toInt()
            .coerceIn(0, rowCount - 1)
        val index = row * COLUMNS + col
        return if (index < symbolCount) index else -1
    }
}

/**
 * Hold-and-slide spacebar cursor movement: one cursor step per
 * [STEP_DP] of slide from the touch-down point, in each axis.
 * Engagement is [SpaceGesturePolicy]'s call. Pure step arithmetic;
 * the view emits the delta steps.
 */
object SpaceCursorPolicy {
    const val STEP_DP = 12f


    /** Total steps for a slide of [distancePx] (truncates toward 0). */
    fun stepsFor(distancePx: Float, stepPx: Float): Int =
        if (stepPx <= 0f) 0 else (distancePx / stepPx).toInt()

    /** Steps still to emit given [emitted] so far. */
    fun deltaSteps(emitted: Int, distancePx: Float, stepPx: Float): Int =
        stepsFor(distancePx, stepPx) - emitted
}

/**
 * Length-based candidate/suggestion chips (2026-12-29 spec): chips
 * are laid out left to right by measured width; the first chip that
 * does not fully fit, and everything after it, is hidden (overflow
 * hidden, no partial chip, no fixed count). The first candidate is
 * always shown, even if it alone exceeds the bar (the view
 * ellipsises it). The expand chevron reaches the full list.
 */
object ChipLayout {
    /**
     * How many of [chipWidthsPx] fit in [availablePx] with
     * [spacingPx] between chips. Always at least 1 when the list is
     * non-empty; 0 for an empty list.
     */
    fun visibleCount(
        chipWidthsPx: List<Int>,
        availablePx: Int,
        spacingPx: Int
    ): Int {
        if (chipWidthsPx.isEmpty()) return 0
        var used = chipWidthsPx[0]
        var count = 1
        while (count < chipWidthsPx.size) {
            val next = used + spacingPx + chipWidthsPx[count]
            if (next > availablePx) break
            used = next
            count++
        }
        return count
    }
}

/**
 * Spacebar gesture disambiguation (2026-12-29 spec §2): a
 * stationary hold of [VOICE_HOLD_MS] starts voice typing; a
 * horizontal slide beyond [SLIDE_ENGAGE_DP] before that threshold
 * starts cursor-slide mode instead. Once voice has started,
 * movement is ignored until release (slow drift must not flip into
 * cursor mode). Once either mode triggers, the pending
 * space/candidate-commit is suppressed.
 */
object SpaceGesturePolicy {
    const val VOICE_HOLD_MS = 450L
    const val SLIDE_ENGAGE_DP = 10f

    enum class Mode { NONE, VOICE, CURSOR }

    /**
     * Decide the mode for a spacebar press held [heldMs] with
     * horizontal displacement [dxDp] and total movement [moveDp],
     * given the mode already engaged ([current]).
     */
    fun decide(heldMs: Long, dxDp: Float, moveDp: Float, current: Mode): Mode {
        if (current != Mode.NONE) return current
        if (kotlin.math.abs(dxDp) > SLIDE_ENGAGE_DP) return Mode.CURSOR
        if (heldMs >= VOICE_HOLD_MS && moveDp <= SLIDE_ENGAGE_DP) {
            return Mode.VOICE
        }
        return Mode.NONE
    }
}
