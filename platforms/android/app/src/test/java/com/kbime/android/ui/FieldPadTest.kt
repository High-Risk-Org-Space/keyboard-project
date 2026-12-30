package com.kbime.android.ui

import android.text.InputType
import android.view.inputmethod.EditorInfo
import com.kbime.android.model.InputMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Field-type pad mapping + enter labels (spec §6). */
class FieldPadTest {

    @Test
    fun padFollowsDeclaredFieldType() {
        assertEquals(PadKind.DECIMAL, FieldPadPolicy.padFor(InputType.TYPE_CLASS_NUMBER))
        assertEquals(
            PadKind.PIN,
            FieldPadPolicy.padFor(
                InputType.TYPE_CLASS_NUMBER or
                    InputType.TYPE_NUMBER_VARIATION_PASSWORD
            )
        )
        assertEquals(PadKind.PHONE, FieldPadPolicy.padFor(InputType.TYPE_CLASS_PHONE))
        // Datetime gets the digit pad, never a stepper pad.
        assertEquals(
            PadKind.DATETIME_DIGIT,
            FieldPadPolicy.padFor(InputType.TYPE_CLASS_DATETIME)
        )
        assertEquals(
            PadKind.EMAIL,
            FieldPadPolicy.padFor(
                InputType.TYPE_CLASS_TEXT or
                    InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
            )
        )
        assertEquals(
            PadKind.URI,
            FieldPadPolicy.padFor(
                InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            )
        )
        // Password text and plain text keep QWERTY (sensitive surface
        // is handled by PasswordFieldPolicy, not a pad).
        assertEquals(
            PadKind.NONE,
            FieldPadPolicy.padFor(
                InputType.TYPE_CLASS_TEXT or
                    InputType.TYPE_TEXT_VARIATION_PASSWORD
            )
        )
        assertEquals(PadKind.NONE, FieldPadPolicy.padFor(InputType.TYPE_CLASS_TEXT))
        assertEquals(PadKind.NONE, FieldPadPolicy.padFor(0))
    }

    @Test
    fun decimalAndSignedFlagsGateKeys() {
        val plain = InputType.TYPE_CLASS_NUMBER
        assertFalse(FieldPadPolicy.decimalAllowed(plain))
        assertFalse(FieldPadPolicy.signedAllowed(plain))
        val full = plain or InputType.TYPE_NUMBER_FLAG_DECIMAL or
            InputType.TYPE_NUMBER_FLAG_SIGNED
        assertTrue(FieldPadPolicy.decimalAllowed(full))
        assertTrue(FieldPadPolicy.signedAllowed(full))
        val rows = PadLayout.rows(
            PadKind.DECIMAL, InputMode.EN, "Done",
            decimalSeparator = ".", decimalAllowed = false, signedAllowed = false
        )
        val labels = rows.flatten().map { it.label }
        assertFalse(labels.contains("."))
        assertFalse(labels.contains("-"))
        val rows2 = PadLayout.rows(
            PadKind.DECIMAL, InputMode.EN, "Done",
            decimalSeparator = ",", decimalAllowed = true, signedAllowed = true
        )
        val labels2 = rows2.flatten().map { it.label }
        assertTrue(labels2.contains(","))
        assertTrue(labels2.contains("."))
        assertTrue(labels2.contains("-"))
        assertEquals("Done", rows2.last().last().label)
    }

    @Test
    fun pinPadShape() {
        val rows = PadLayout.rows(PadKind.PIN, InputMode.EN, "Done")
        assertEquals(4, rows.size)
        // Backspace left of 0, action bottom-right.
        assertEquals(
            listOf(KeyAction.BACKSPACE, KeyAction.CHAR, KeyAction.ENTER),
            rows.last().map { it.action }
        )
        assertEquals("0", rows.last()[1].label)
    }

    @Test
    fun datetimeDigitPadHasSeparators() {
        val rows = PadLayout.rows(PadKind.DATETIME_DIGIT, InputMode.EN, "Next")
        val labels = rows.flatten().map { it.label }
        assertTrue(labels.containsAll(listOf("/", ":", "-", "0", "9")))
        assertEquals("Next", rows.last().last().label)
    }

    @Test
    fun emailAndUriBottomRows() {
        val email = PadLayout.rows(PadKind.EMAIL, InputMode.EN, "Go")
        assertTrue(email.last().map { it.label }.contains("@"))
        val uri = PadLayout.rows(PadKind.URI, InputMode.EN, "Go")
        assertTrue(uri.last().map { it.label }.contains("/"))
        // QWERTY preserved above the bottom row.
        assertEquals("1", email.first().first().label)
    }

    @Test
    fun enterLabelFromImeOptions() {
        fun label(action: Int, mode: InputMode = InputMode.EN) =
            EnterActionPolicy.label(action, null, mode)
        assertEquals("⌕", label(EditorInfo.IME_ACTION_SEARCH))
        assertEquals("Send", label(EditorInfo.IME_ACTION_SEND))
        assertEquals("Next", label(EditorInfo.IME_ACTION_NEXT))
        assertEquals("Go", label(EditorInfo.IME_ACTION_GO))
        assertEquals("Done", label(EditorInfo.IME_ACTION_DONE))
        assertEquals("Return", label(EditorInfo.IME_ACTION_NONE))
        assertEquals("换行", label(EditorInfo.IME_ACTION_NONE, InputMode.ZH))
        // Explicit editor label wins.
        assertEquals(
            "Pay",
            EnterActionPolicy.label(EditorInfo.IME_ACTION_DONE, "Pay", InputMode.EN)
        )
    }
}
