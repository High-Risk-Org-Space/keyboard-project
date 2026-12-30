package com.kbime.android.engine

import android.text.InputType
import android.view.inputmethod.EditorInfo
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PasswordFieldPolicyTest {

    @Test
    fun detectsTextPasswordVariations() {
        assertTrue(
            PasswordFieldPolicy.isSensitiveInputType(
                InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            )
        )
        assertTrue(
            PasswordFieldPolicy.isSensitiveInputType(
                InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
            )
        )
        assertTrue(
            PasswordFieldPolicy.isSensitiveInputType(
                InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD
            )
        )
    }

    @Test
    fun detectsNumberPasswordAndNoPersonalizedLearning() {
        assertTrue(
            PasswordFieldPolicy.isSensitiveInputType(
                InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_VARIATION_PASSWORD
            )
        )
        assertTrue(
            PasswordFieldPolicy.isSensitiveInputType(
                InputType.TYPE_CLASS_TEXT,
                EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
            )
        )
    }

    @Test
    fun allowsNormalTextFields() {
        assertFalse(
            PasswordFieldPolicy.isSensitiveInputType(
                InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_NORMAL
            )
        )
        assertFalse(
            PasswordFieldPolicy.isSensitiveInputType(
                InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
            )
        )
        // Unknown field info fails closed.
        assertTrue(PasswordFieldPolicy.isSensitiveField(null))
    }
}
