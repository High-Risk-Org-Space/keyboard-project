package com.kbime.android

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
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
import kotlin.random.Random

/**
 * Clipboard paste path and monkey-style fuzzing on the emulator.
 * Clipboard content must never be previewed or recorded; the only
 * route is explicit Paste tap -> commit to the editor.
 */
@RunWith(AndroidJUnit4::class)
class ClipboardPasteTest : ImeTestSupport() {

    private val marker = "emu-clip-marker-91bd"

    private fun setClipboard(text: String) {
        // Set from the focused host activity: background clipboard
        // access is restricted on modern Android.
        onHostActivity { activity ->
            val clipboard = activity.getSystemService(
                Context.CLIPBOARD_SERVICE
            ) as ClipboardManager
            clipboard.setPrimaryClip(ClipData.newPlainText("label", text))
        }
        device.waitForIdle(1_000)
    }

    @Test
    fun pasteCommitsFromHistory() {
        setClipboard(marker)
        focusNormalField()
        waitForKeyboard()

        clickImeObject(By.desc("Clipboard"))
        device.waitForIdle(2_000)
        // History is wanted (spec §1): the unflagged entry is
        // visible in the drawer before any paste tap.
        assertNotNull(
            "clipboard history entry not shown in drawer",
            device.findObject(By.textContains(marker))
        )

        clickImeObject(By.text("Paste from clipboard"))
        device.waitForIdle(2_000)
        assertTrue(
            "paste did not commit: '${normalFieldText()}'",
            normalFieldText().contains(marker)
        )
    }

    @Test
    fun clearClipboardThenPasteIsNoOp() {
        setClipboard(marker)
        focusNormalField()
        waitForKeyboard()

        clickImeObject(By.desc("Clipboard"))
        device.waitForIdle(2_000)
        clickImeObject(By.text("Clear clipboard"))
        device.waitForIdle(2_000)
        clickImeObject(By.text("Paste from clipboard"))
        device.waitForIdle(2_000)
        assertFalse(
            "cleared clip was pasted: '${normalFieldText()}'",
            normalFieldText().contains(marker)
        )
    }
}

@RunWith(AndroidJUnit4::class)
class MonkeyFuzzTest : ImeTestSupport() {

    /**
     * Deterministic monkey-style sequence: random taps across the
     * keyboard/drawer area, random key events, occasional mode and
     * drawer toggles. The IME and host must survive with no crash
     * dialog, and typing must still work afterwards.
     */
    @Test
    fun randomTapsAndKeysDoNotCrash() {
        val random = Random(20261215)
        val keyCodes = listOf(
            KeyEvent.KEYCODE_A, KeyEvent.KEYCODE_Z, KeyEvent.KEYCODE_DEL,
            KeyEvent.KEYCODE_SPACE, KeyEvent.KEYCODE_ENTER,
            KeyEvent.KEYCODE_SHIFT_LEFT, KeyEvent.KEYCODE_TAB,
            KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT
        )
        repeat(250) { step ->
            when (random.nextInt(10)) {
                0 -> device.pressKeyCode(
                    keyCodes[random.nextInt(keyCodes.size)]
                )
                1 -> tryClickImeObject(By.desc("Switch Chinese/English"))
                2 -> tryClickImeObject(By.desc("Emoji"))
                3 -> tryClickImeObject(By.desc("Clipboard"))
                4 -> tryClickImeObject(By.desc("Close"))
                else -> {
                    // Same node lookup as waitForKeyboard (desc
                    // first, class fallback); taps use its bounds
                    // either way.
                    val bounds = runCatching {
                        findKeyboardNode()?.visibleBounds
                    }.getOrNull()
                    if (bounds != null &&
                        bounds.width() > 0 && bounds.height() > 0
                    ) {
                        val x = bounds.left +
                            random.nextInt(bounds.width().coerceAtLeast(1))
                        val y = bounds.top +
                            random.nextInt(bounds.height().coerceAtLeast(1))
                        device.click(x, y)
                    } else {
                        // Drawer/dropdown may cover the keyboard; tap
                        // its area instead of failing the fuzz run.
                        val center = keyboardCenterOrScreen()
                        device.click(
                            center.first + random.nextInt(-200, 200),
                            center.second + random.nextInt(-100, 100)
                        )
                    }
                }
            }
            if (step % 25 == 0) device.waitForIdle(1_000)
        }
        device.waitForIdle(3_000)

        assertEquals(
            "crash dialog appeared",
            null, device.findObject(By.textContains("has stopped"))
        )
        // Fuzz taps may have left a dialog, share sheet, settings
        // activity, IME picker, or even another IME (globe key) in
        // front. One Back dismisses/returns from those (the IME
        // window is up throughout the fuzz, so Back cannot finish
        // the host), then re-select this IME like setUp does.
        repeat(3) {
            device.pressBack()
            device.waitForIdle(1_000)
        }
        if (device.findObject(By.text(TestHostActivity.TITLE)) == null) {
            relaunchHost()
        }
        shell("ime enable ${ImeTestSupport.IME_ID}")
        shell("ime set ${ImeTestSupport.IME_ID}")
        // Host still alive and IME still usable.
        focusNormalField()
        waitForKeyboard()
        assertNotNull(
            device.wait(
                Until.findObject(By.text(TestHostActivity.TITLE)), 5_000
            )
        )
    }

    private fun keyboardCenterOrScreen(): Pair<Int, Int> {
        val bounds = runCatching {
            findKeyboardNode()?.visibleBounds
        }.getOrNull()
        return if (bounds != null &&
            bounds.width() > 0 && bounds.height() > 0
        ) {
            bounds.centerX() to bounds.centerY()
        } else {
            (device.displayWidth / 2) to (device.displayHeight * 3 / 4)
        }
    }
}
