package com.kbime.android

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import android.os.PersistableBundle
import android.text.InputType
import android.view.View
import com.kbime.android.fakes.ServiceHarness
import com.kbime.android.fakes.allTexts
import com.kbime.android.fakes.editorInfo
import com.kbime.android.fakes.walk
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

/**
 * Clipboard containment, proven end to end at the service boundary
 * (2026-12-29 spec §1): history IS recorded, with no automatic
 * sensitive-content determination, but it stays inside the
 * keyboard — encrypted at rest (no plaintext in any app file), not
 * passed to the engine (learning / snippets / stats / predictions
 * / reports), not in preferences, not in the tap-type ring.
 * Sensitive fields pause recording. Other apps only get the text
 * when the user pastes it.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class ClipboardPrivacyTest {

    private lateinit var harness: ServiceHarness
    private lateinit var clipboard: ClipboardManager

    private val marker = "clip-marker-7f3a9-do-not-record"

    @Before
    fun setUp() {
        harness = ServiceHarness()
        clipboard = RuntimeEnvironment.getApplication()
            .getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        clipboard.clearPrimaryClip()
    }

    @After
    fun tearDown() {
        clipboard.clearPrimaryClip()
        harness.close()
    }

    private fun openPasteDrawer() {
        assertTrue(
            harness.clickDescription("Clipboard", harness.candidateBar)
        )
        assertEquals(View.VISIBLE, harness.drawer.visibility)
    }

    private fun tapPasteButton() {
        val button = harness.drawer.allTexts()
            .indexOf("Paste from clipboard")
        assertTrue("paste button present", button >= 0)
        val view = harness.drawer.walk().filterIsInstance<android.widget.TextView>()
            .first { it.text?.toString() == "Paste from clipboard" }
        view.performClick()
        harness.layoutRoot()
    }

    private fun assertMarkerContained() {
        // Not passed to the engine in any string argument.
        assertFalse(
            "clipboard content reached the engine: " +
                harness.engine.stringArgs,
            harness.engine.stringArgs.any { it.contains(marker) }
        )
        assertEquals(0, harness.engine.snippetAddCalls)
        // Not in the tap-type ring (types only, by construction).
        assertFalse(harness.service.tapSequenceForTest().contains(marker))
        // Not plaintext in any app-private file (history is encrypted).
        val filesDir = harness.service.filesDir
        filesDir.walkTopDown().filter { it.isFile }.forEach { file ->
            val content = runCatching { file.readText() }.getOrDefault("")
            assertFalse(
                "clipboard content written to ${file.name}",
                content.contains(marker)
            )
        }
        // Not in shared preferences.
        val prefs = harness.service.getSharedPreferences(
            KbInputMethodService.PREFS_NAME, Context.MODE_PRIVATE
        )
        assertFalse(
            prefs.all.values.any { it.toString().contains(marker) }
        )
    }

    @Test
    fun pasteCommitsClipAndHistoryStaysContained() {
        clipboard.setPrimaryClip(ClipData.newPlainText("label", marker))
        harness.startInput()

        openPasteDrawer()
        // History entry is visible in the drawer (that is the point
        // of history), but contained everywhere else.
        assertTrue(
            harness.service.clipboardHistoryForTest()
                .any { it.text == marker }
        )
        assertMarkerContained()

        tapPasteButton()
        assertEquals(marker, harness.ic.committedText)
        assertEquals(View.GONE, harness.drawer.visibility)
        assertMarkerContained()
    }

    @Test
    fun sensitiveFlaggedClipIsNotClassifiedOrFiltered() {
        // Spec: no automatic sensitive-content determination. A
        // sensitive-flagged clip is treated like any other; the
        // user deletes/pins/clears. Containment still holds.
        val clip = ClipData.newPlainText("label", marker)
        clip.description.extras = PersistableBundle().apply {
            putBoolean(ClipDescription.EXTRA_IS_SENSITIVE, true)
        }
        clipboard.setPrimaryClip(clip)
        harness.startInput()

        openPasteDrawer()
        tapPasteButton()
        assertEquals(marker, harness.ic.committedText)
        assertMarkerContained()
    }

    @Test
    fun pasteInSensitiveFieldCommitsButRecordsNothing() {
        harness.startInput(
            editorInfo(
                inputType = InputType.TYPE_CLASS_TEXT or
                    InputType.TYPE_TEXT_VARIATION_PASSWORD
            )
        )
        clipboard.setPrimaryClip(ClipData.newPlainText("label", marker))
        openPasteDrawer()
        // Recording paused in sensitive fields; history hidden.
        assertFalse(
            harness.service.clipboardHistoryForTest()
                .any { it.text == marker }
        )
        assertFalse(
            harness.root.allTexts().any { it.contains(marker) }
        )
        tapPasteButton()
        assertEquals(marker, harness.ic.committedText)
        assertEquals("", harness.service.tapSequenceForTest())
        assertMarkerContained()
    }

    @Test
    fun emptyClipboardPasteIsNoOp() {
        harness.startInput()
        openPasteDrawer()
        tapPasteButton()
        assertEquals("", harness.ic.committedText)

        clipboard.setPrimaryClip(ClipData.newPlainText("", ""))
        tapPasteButton()
        assertEquals("", harness.ic.committedText)
    }

    @Test
    fun clearClipboardEmptiesClip() {
        clipboard.setPrimaryClip(ClipData.newPlainText("label", marker))
        harness.startInput()
        openPasteDrawer()

        val clear = harness.drawer.walk().filterIsInstance<android.widget.TextView>()
            .first { it.text?.toString() == "Clear clipboard" }
        clear.performClick()
        harness.layoutRoot()

        val remaining = clipboard.primaryClip
        val remainingText = if (remaining == null || remaining.itemCount == 0) {
            ""
        } else {
            remaining.getItemAt(0).coerceToText(harness.service)
                ?.toString().orEmpty()
        }
        assertEquals("", remainingText)

        tapPasteButton()
        assertEquals("", harness.ic.committedText)
        assertMarkerContained()
    }

    @Test
    fun nonTextClipDoesNotCrash() {
        val uri = Uri.parse("content://com.example.provider/items/1")
        clipboard.setPrimaryClip(
            ClipData.newUri(
                RuntimeEnvironment.getApplication().contentResolver,
                "label",
                uri
            )
        )
        harness.startInput()
        openPasteDrawer()
        // Whatever coerceToText yields, paste must not crash and must
        // not record anything into the engine.
        tapPasteButton()
        assertEquals(0, harness.engine.snippetAddCalls)
        assertFalse(
            harness.engine.stringArgs.any { it.contains("content://") }
        )
    }

    @Test
    fun repeatedPasteDoesNotDuplicateHistory() {
        clipboard.setPrimaryClip(ClipData.newPlainText("label", marker))
        harness.startInput()
        repeat(3) {
            openPasteDrawer()
            tapPasteButton()
        }
        assertEquals(marker + marker + marker, harness.ic.committedText)
        assertEquals(
            1,
            harness.service.clipboardHistoryForTest()
                .count { it.text == marker }
        )
        assertMarkerContained()
        // The engine was never even asked for snippets to store it in.
        assertFalse(harness.engine.calls.contains("snippetAdd"))
    }

    @Test
    fun typingNeverTouchesClipboard() {
        clipboard.setPrimaryClip(ClipData.newPlainText("label", marker))
        harness.startInput()
        harness.tapKeys("ni")
        harness.tapSpace()
        harness.tapKeys("wo")
        // Typing did not read the clip into the editor.
        assertFalse(harness.ic.visibleText.contains(marker))
        assertMarkerContained()
        val clipText = clipboard.primaryClip?.getItemAt(0)
            ?.coerceToText(harness.service)?.toString()
        assertEquals(marker, clipText)
    }

}
