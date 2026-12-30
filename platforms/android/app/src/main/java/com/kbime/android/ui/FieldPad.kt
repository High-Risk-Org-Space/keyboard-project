package com.kbime.android.ui

import android.text.InputType
import android.view.inputmethod.EditorInfo
import com.kbime.android.model.InputMode

/**
 * Field-type pads (2026-12-29 spec §6): the pad follows the field's
 * declared type, distinct from the manual 123 key. Datetime fields
 * get the digit pad with separators — no stepper pad.
 */
enum class PadKind {
    NONE, DECIMAL, PIN, PHONE, DATETIME_DIGIT, EMAIL, URI;

    /** Digit pads commit directly, bypassing composition/autocorrect. */
    val isDigitPad: Boolean
        get() = this == DECIMAL || this == PIN ||
            this == PHONE || this == DATETIME_DIGIT
}

object FieldPadPolicy {
    fun padFor(inputType: Int): PadKind {
        val typeClass = inputType and InputType.TYPE_MASK_CLASS
        val variation = inputType and InputType.TYPE_MASK_VARIATION
        return when (typeClass) {
            InputType.TYPE_CLASS_NUMBER ->
                if (variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD) {
                    PadKind.PIN
                } else {
                    PadKind.DECIMAL
                }
            InputType.TYPE_CLASS_PHONE -> PadKind.PHONE
            InputType.TYPE_CLASS_DATETIME -> PadKind.DATETIME_DIGIT
            InputType.TYPE_CLASS_TEXT -> when (variation) {
                InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS,
                InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS -> PadKind.EMAIL
                InputType.TYPE_TEXT_VARIATION_URI -> PadKind.URI
                else -> PadKind.NONE
            }
            else -> PadKind.NONE
        }
    }

    fun decimalAllowed(inputType: Int): Boolean =
        (inputType and InputType.TYPE_NUMBER_FLAG_DECIMAL) != 0

    fun signedAllowed(inputType: Int): Boolean =
        (inputType and InputType.TYPE_NUMBER_FLAG_SIGNED) != 0
}

/**
 * Enter/action key label from imeOptions (spec §6, screen C20):
 * Search is an icon, the rest are text; plain Return is 换行 in ZH.
 * An explicit editor actionLabel wins.
 */
object EnterActionPolicy {
    fun label(imeOptions: Int, actionLabel: CharSequence?, mode: InputMode): String {
        if (!actionLabel.isNullOrBlank()) return actionLabel.toString()
        return when (imeOptions and EditorInfo.IME_MASK_ACTION) {
            EditorInfo.IME_ACTION_SEARCH -> "⌕"
            EditorInfo.IME_ACTION_SEND -> "Send"
            EditorInfo.IME_ACTION_NEXT -> "Next"
            EditorInfo.IME_ACTION_GO -> "Go"
            EditorInfo.IME_ACTION_DONE -> "Done"
            EditorInfo.IME_ACTION_PREVIOUS -> "Prev"
            else -> if (mode == InputMode.ZH) "换行" else "Return"
        }
    }
}

/** Key rows for the digit pads and the email/URI bottom-row variants. */
object PadLayout {
    private fun key(label: String, weight: Float = 1f, special: Boolean = false) =
        KeySpec(label, null, KeyAction.CHAR, weight, special)

    private fun backspace(weight: Float = 1f) =
        KeySpec("⌫", null, KeyAction.BACKSPACE, weight, isSpecial = true)

    private fun action(label: String, weight: Float = 1f) =
        KeySpec(label, null, KeyAction.ENTER, weight, isSpecial = true)

    private fun digitRow(a: String, b: String, c: String, side: KeySpec) =
        listOf(key(a), key(b), key(c), side)

    fun rows(
        kind: PadKind,
        mode: InputMode,
        enterLabel: String,
        decimalSeparator: String = ".",
        decimalAllowed: Boolean = true,
        signedAllowed: Boolean = false
    ): List<List<KeySpec>> = when (kind) {
        // 4x4 calculator pad, side column - / space / backspace /
        // action (screen C15). Separator keys only when the field
        // declares them; the other separator stays for locale entry.
        PadKind.DECIMAL -> listOf(
            digitRow("1", "2", "3", key(if (signedAllowed) "-" else "", special = true)),
            digitRow("4", "5", "6", KeySpec("␣", null, KeyAction.SPACE, 1f, isSpecial = true)),
            digitRow("7", "8", "9", backspace()),
            listOf(
                key(if (decimalAllowed) otherSeparator(decimalSeparator) else ""),
                key("0"),
                key(if (decimalAllowed) decimalSeparator else ""),
                action(enterLabel)
            )
        )
        // Backspace left of 0, action bottom-right (screen C16).
        PadKind.PIN -> listOf(
            listOf(key("1"), key("2"), key("3")),
            listOf(key("4"), key("5"), key("6")),
            listOf(key("7"), key("8"), key("9")),
            listOf(backspace(), key("0"), action(enterLabel))
        )
        PadKind.PHONE -> listOf(
            listOf(key("1"), key("2"), key("3")),
            listOf(key("4"), key("5"), key("6")),
            listOf(key("7"), key("8"), key("9")),
            listOf(key("*"), key("0"), key("#")),
            listOf(key("+"), backspace(), action(enterLabel))
        )
        // Digit pad with / and : separators (no stepper pad).
        PadKind.DATETIME_DIGIT -> listOf(
            listOf(key("1"), key("2"), key("3")),
            listOf(key("4"), key("5"), key("6")),
            listOf(key("7"), key("8"), key("9")),
            listOf(key("/"), key("0"), key(":")),
            listOf(key("-"), backspace(), action(enterLabel))
        )
        PadKind.EMAIL, PadKind.URI -> emailUriRows(kind, mode, enterLabel)
        PadKind.NONE -> emptyList()
    }

    private fun otherSeparator(separator: String): String =
        if (separator == ".") "," else "."

    /**
     * Email/URI keep QWERTY; only the bottom row changes (@ or /
     * next to the spacebar, period before the action key).
     */
    private fun emailUriRows(
        kind: PadKind,
        mode: InputMode,
        enterLabel: String
    ): List<List<KeySpec>> {
        val alpha = KeyboardLayout.rows(
            KeyboardLayer.ALPHA, mode, shifted = false, showNumberRow = true
        )
        val symbol = if (kind == PadKind.EMAIL) "@" else "/"
        val bottom = listOf(
            KeySpec("123", null, KeyAction.SYMBOLS_TOGGLE, 1.3f, isSpecial = true),
            KeySpec(symbol, null, KeyAction.CHAR, 1f),
            KeySpec(
                if (mode == InputMode.ZH) "中文" else "English",
                null, KeyAction.SPACE, 3.4f
            ),
            KeySpec(".", null, KeyAction.PERIOD, 1f),
            action(enterLabel, 1.5f)
        )
        return alpha.dropLast(1) + listOf(bottom)
    }
}
