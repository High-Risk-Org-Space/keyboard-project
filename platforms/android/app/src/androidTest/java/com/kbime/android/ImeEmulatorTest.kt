package com.kbime.android

import android.view.KeyEvent
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.uiautomator.By
import androidx.test.uiautomator.Until
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/**
 * End-to-end IME tests on the API 34 x86_64 emulator: the real
 * service, real native engine (x86_64 test build) and starter
 * dictionary, driven through UIAutomator like a user.
 */
@RunWith(AndroidJUnit4::class)
class ImeLifecycleTest : ImeTestSupport() {

    @Test
    fun imeIsEnabledSelectedAndShown() {
        // setUp already enabled + selected via `ime enable/set` and
        // waited for the keyboard; assert the system agrees.
        val current = shell("settings get secure default_input_method")
        assertTrue(
            "default_input_method=$current",
            current.contains(ImeTestSupport.IME_PACKAGE)
        )
        assertTrue(keyboardVisible())
        // The canvas keyboard is one labelled accessibility node;
        // this is the same description waitForKeyboard selects by.
        assertNotNull(imeObject(By.desc(ImeTestSupport.KEYBOARD_DESC)))
        // Mode badge and settings gear are always visible.
        assertNotNull(imeObject(By.desc("Switch Chinese/English")))
        assertNotNull(imeObject(By.desc("Keyboard settings")))
    }

    @Test
    fun keyboardHidesAndReturns() {
        device.pressBack()
        device.waitForIdle(2_000)
        // Refocus the field: keyboard must come back.
        focusNormalField()
        waitForKeyboard()
        assertTrue(keyboardVisible())
    }
}

@RunWith(AndroidJUnit4::class)
class TypingCandidateTest : ImeTestSupport() {

    @Test
    fun zhTypingShowsCandidateAndClickCommits() {
        tapKeys("ni")
        // Starter dictionary: ni -> 你 is the top candidate.
        clickImeObject(By.text("你"))
        device.waitForIdle(2_000)
        val text = normalFieldText()
        assertTrue("expected committed 你, got '$text'", text.contains("你"))
        assertFalse("raw pinyin left behind: '$text'", text.contains("ni"))
    }

    @Test
    fun spaceCommitsHighlightedCandidate() {
        tapKeys("wo")
        waitImeObject(By.text("我"))
        tapSpace()
        device.waitForIdle(2_000)
        val text = normalFieldText()
        assertTrue("expected committed 我, got '$text'", text.contains("我"))
    }

    @Test
    fun backspaceEditsComposition() {
        tapKeys("ni")
        waitImeObject(By.text("你"))
        tapBackspace()
        tapBackspace()
        device.waitForIdle(2_000)
        assertEquals("", normalFieldText())
    }

    @Test
    fun modeToggleToEnglishTypesLatin() {
        clickImeObject(By.desc("Switch Chinese/English"))
        device.waitForIdle(2_000)
        tapKeys("hi")
        device.waitForIdle(2_000)
        val text = normalFieldText().lowercase()
        assertTrue("expected 'hi' in EN mode, got '$text'", text.contains("hi"))
        // Toggle back to ZH and compose again.
        clickImeObject(By.desc("Switch Chinese/English"))
        device.waitForIdle(2_000)
        tapKeys("ni")
        assertNotNull(waitImeObject(By.text("你")))
    }
}

@RunWith(AndroidJUnit4::class)
class DrawerSwitchingTest : ImeTestSupport() {

    @Test
    fun drawerTabsSwitchAndClose() {
        // Emoji is not a default Quick Action Bar slot; open via
        // the fixed More overflow.
        clickImeObject(By.desc("More actions"))
        device.waitForIdle(2_000)
        clickImeObject(By.textContains("Emoji"))
        device.waitForIdle(2_000)
        // Drawer replaces the keyboard; tab headers are visible.
        assertNotNull(waitImeObject(By.text("Kaomoji")))
        clickImeObject(By.text("Kaomoji"))
        device.waitForIdle(2_000)
        clickImeObject(By.text("Clipboard"))
        device.waitForIdle(2_000)
        // Paste tab: explicit actions, no clip preview.
        assertNotNull(waitImeObject(By.text("Paste from clipboard")))
        assertNotNull(waitImeObject(By.text("Clear clipboard")))
        clickImeObject(By.text("Stats"))
        device.waitForIdle(2_000)
        assertNotNull(waitImeObject(By.text("Export stats JSON")))

        clickImeObject(By.desc("Close"))
        device.waitForIdle(2_000)
        waitForKeyboard()
        assertTrue(keyboardVisible())
    }
}

@RunWith(AndroidJUnit4::class)
class RotationTest : ImeTestSupport() {

    @Test
    fun rotationKeepsTextAndKeyboardWorks() {
        tapKeys("ni")
        clickImeObject(By.text("你"))
        device.waitForIdle(2_000)
        // Pre-rotation commit must land first; a bare assertTrue
        // here hid that this (not the rotation) was the failing
        // step in run 49458891957.
        assertTrue(
            "candidate click did not commit before rotation: " +
                "'${normalFieldText()}'",
            normalFieldText().contains("你")
        )

        device.setOrientationLeft()
        device.waitForIdle(3_000)
        assertTrue(
            "display did not rotate to landscape: " +
                "${device.displayWidth}x${device.displayHeight}",
            device.displayWidth > device.displayHeight
        )
        focusNormalField()
        waitForKeyboard()
        assertTrue(
            "text lost on rotation: '${normalFieldText()}'",
            normalFieldText().contains("你")
        )
        tapKeys("wo")
        assertNotNull(waitImeObject(By.text("我")))

        device.setOrientationNatural()
        device.waitForIdle(3_000)
        focusNormalField()
        waitForKeyboard()
    }
}

@RunWith(AndroidJUnit4::class)
class PasswordFieldEmulatorTest : ImeTestSupport() {

    @Test
    fun passwordFieldTypesWithoutCandidates() {
        focusPasswordField()
        tapKeys("secret")
        device.waitForIdle(2_000)
        assertEquals(6, passwordFieldLength())
        // No Chinese candidates / suggestions in a sensitive field.
        assertEquals(null, imeObject(By.text("你")))
        // Snippets are hidden in sensitive fields.
        clickImeObject(By.desc("Clipboard"))
        device.waitForIdle(2_000)
        assertNotNull(
            waitImeObject(By.text("Snippets hidden in sensitive fields"))
        )
        clickImeObject(By.desc("Close"))
        device.waitForIdle(2_000)
    }

    @Test
    fun hardwareKeysDoNotCrash() {
        focusNormalField()
        for (keyCode in listOf(
            KeyEvent.KEYCODE_A, KeyEvent.KEYCODE_B, KeyEvent.KEYCODE_DEL,
            KeyEvent.KEYCODE_SPACE, KeyEvent.KEYCODE_ENTER,
            KeyEvent.KEYCODE_SHIFT_LEFT, KeyEvent.KEYCODE_TAB
        )) {
            device.pressKeyCode(keyCode)
            device.waitForIdle(500)
        }
        // Host activity is still in front; no crash dialog.
        assertNotNull(
            device.wait(
                Until.findObject(By.text(TestHostActivity.TITLE)), 5_000
            )
        )
        assertEquals(null, device.findObject(By.textContains("has stopped")))
    }
}
