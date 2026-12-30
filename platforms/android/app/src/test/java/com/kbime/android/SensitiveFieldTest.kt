package com.kbime.android

import android.text.InputType
import android.view.View
import android.view.inputmethod.EditorInfo
import com.kbime.android.fakes.ServiceHarness
import com.kbime.android.fakes.allTexts
import com.kbime.android.fakes.editorInfo
import com.kbime.android.model.InputMode
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Sensitive-field suppression, proven at the service boundary:
 * password / no-personalized-learning / unknown fields record
 * nothing — no tap types, no engine composition, no suggestions or
 * predictions, no snippet exposure, no user-data save. Typed text is
 * committed directly to the editor and nowhere else.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class SensitiveFieldTest {

    private lateinit var harness: ServiceHarness

    @Before
    fun setUp() {
        harness = ServiceHarness()
    }

    @After
    fun tearDown() {
        harness.close()
    }

    private fun passwordInfo(): EditorInfo = editorInfo(
        inputType = InputType.TYPE_CLASS_TEXT or
            InputType.TYPE_TEXT_VARIATION_PASSWORD
    )

    @Test
    fun passwordFieldSuppressesEverything() {
        harness.startInput(passwordInfo())
        assertTrue(harness.engine.sensitive)
        assertTrue(
            harness.engine.calls.contains("setSensitiveField(true)")
        )
        // Chinese composition is forced off in sensitive fields.
        assertEquals(InputMode.EN, harness.engine.currentMode)

        val processKeyBefore = harness.engine.processKeyCalls
        harness.tapKeys("secret")
        harness.tapSpace()
        harness.tapBackspace()
        harness.tapEnter()

        // Text went straight to the editor...
        assertTrue(harness.ic.visibleText.startsWith("secret"))
        // ...and nowhere else: no composition, no suggestions, no
        // predictions, no stats, no tap types.
        assertEquals(processKeyBefore, harness.engine.processKeyCalls)
        assertEquals(0, harness.engine.enSuggestionsCalls)
        assertEquals(0, harness.engine.predictNextCalls)
        assertEquals(0, harness.engine.statsCalls)
        assertEquals("", harness.service.tapSequenceForTest())
        // No candidate/suggestion items were ever shown.
        assertFalse(harness.candidateBar.allTexts().contains("你"))
    }

    @Test
    fun allPasswordVariationsAreSensitive() {
        val variations = listOf(
            InputType.TYPE_CLASS_TEXT or
                InputType.TYPE_TEXT_VARIATION_PASSWORD,
            InputType.TYPE_CLASS_TEXT or
                InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD,
            InputType.TYPE_CLASS_TEXT or
                InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD,
            InputType.TYPE_CLASS_NUMBER or
                InputType.TYPE_NUMBER_VARIATION_PASSWORD
        )
        harness.startInput()
        for (inputType in variations) {
            harness.service.onStartInputView(
                editorInfo(inputType = inputType), false
            )
            assertTrue(
                "inputType $inputType must be sensitive",
                harness.engine.sensitive
            )
        }
    }

    @Test
    fun noPersonalizedLearningFlagIsSensitive() {
        harness.startInput(
            editorInfo(
                imeOptions = EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
            )
        )
        assertTrue(harness.engine.sensitive)
        harness.tapKeys("abc")
        assertEquals("", harness.service.tapSequenceForTest())
        assertEquals(0, harness.engine.processKeyCalls)
    }

    @Test
    fun unknownFieldFailsClosed() {
        harness.startInput(null)
        assertTrue(harness.engine.sensitive)
        harness.tapKeys("abc")
        assertEquals("abc", harness.ic.committedText)
        assertEquals("", harness.service.tapSequenceForTest())
    }

    @Test
    fun enteringSensitiveFieldClearsTapRing() {
        harness.startInput()
        harness.tapKeys("ni")
        assertTrue(harness.service.tapSequenceForTest().isNotEmpty())

        harness.service.onStartInputView(passwordInfo(), false)
        assertEquals("", harness.service.tapSequenceForTest())

        harness.tapKeys("pw")
        assertEquals("", harness.service.tapSequenceForTest())
    }

    @Test
    fun sensitiveFieldNeverSavesUserData() {
        harness.startInput(passwordInfo())
        harness.tapKeys("pw")
        harness.service.onFinishInputView(false)
        assertEquals(0, harness.engine.saveUserDataCalls)
        harness.destroyService()
        assertEquals(0, harness.engine.saveUserDataCalls)
    }

    @Test
    fun snippetsHiddenInSensitiveField() {
        // Seed an explicit snippet in a normal field first.
        harness.startInput()
        harness.engine.snippetAdd(null, "greeting", "hello-snippet-text")

        harness.service.onStartInputView(passwordInfo(), false)
        assertTrue(
            harness.clickDescription("Clipboard", harness.candidateBar)
        )
        assertEquals(View.VISIBLE, harness.drawer.visibility)
        val drawerTexts = harness.drawer.allTexts()
        assertTrue(
            drawerTexts.contains("Snippets hidden in sensitive fields")
        )
        assertFalse(
            "snippet text must not be exposed in a sensitive field",
            drawerTexts.any { it.contains("hello-snippet-text") }
        )
        assertFalse(drawerTexts.contains("greeting"))
    }

    @Test
    fun leavingSensitiveFieldRestoresNormalBehaviour() {
        harness.startInput(passwordInfo())
        harness.tapKeys("pw")
        assertEquals("", harness.service.tapSequenceForTest())

        harness.service.onStartInputView(editorInfo(), false)
        assertFalse(harness.engine.sensitive)
        // Mode stays EN (user can toggle back); typing records tap
        // types again and reaches the engine.
        harness.tapKeys("hi")
        assertTrue(harness.service.tapSequenceForTest().isNotEmpty())
        harness.service.onFinishInputView(false)
        assertEquals(1, harness.engine.saveUserDataCalls)
    }

    @Test
    fun normalFieldIsNotSensitive() {
        harness.startInput(
            editorInfo(
                inputType = InputType.TYPE_CLASS_TEXT or
                    InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
            )
        )
        assertFalse(harness.engine.sensitive)
    }
}
