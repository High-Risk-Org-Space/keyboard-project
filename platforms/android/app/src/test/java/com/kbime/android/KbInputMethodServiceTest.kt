package com.kbime.android

import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import com.kbime.android.fakes.ServiceHarness
import com.kbime.android.fakes.allTexts
import com.kbime.android.fakes.editorInfo
import com.kbime.android.fakes.findText
import com.kbime.android.fakes.walk
import com.kbime.android.model.InputMode
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import kotlin.random.Random

/**
 * Simulated-event tests for [KbInputMethodService] on the JVM
 * (Robolectric): lifecycle, composition, candidate selection, mode
 * toggle, drawer switching, and crash resistance under random input.
 * The native engine is replaced by a deterministic fake; the real
 * engine is covered by the Rust tests and the emulator suite.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class KbInputMethodServiceTest {

    private lateinit var harness: ServiceHarness

    @Before
    fun setUp() {
        harness = ServiceHarness()
    }

    @After
    fun tearDown() {
        harness.close()
    }

    @Test
    fun lifecycleCreateStartFinishDestroy() {
        val root = harness.startInput()
        assertEquals(View.VISIBLE, harness.keyboard.visibility)
        assertEquals(View.VISIBLE, harness.candidateBar.visibility)
        assertEquals(View.GONE, harness.drawer.visibility)
        assertFalse(harness.engine.sensitive)

        harness.service.onFinishInputView(false)
        assertEquals(1, harness.engine.saveUserDataCalls)

        harness.destroyService()
        assertTrue(harness.engine.destroyed)
        assertTrue(root.allTexts().isNotEmpty())
    }

    @Test
    fun startInputBeforeInputViewDoesNotCrash() {
        // The system may start input before the view exists (and with
        // no EditorInfo at all); both must be safe.
        harness.service.onStartInputView(editorInfo(), false)
        harness.service.onStartInputView(null, true)
        val root = harness.startInput()
        assertNotNull(root)
        harness.tapKeys("ni")
        assertEquals("ni", harness.ic.visibleText)
    }

    @Test
    fun inputViewCanBeRecreated() {
        harness.startInput()
        harness.tapKeys("ni")
        // Rotation / theme change: a fresh input view replaces the old.
        harness.startInput()
        harness.tapKeys("wo")
        assertEquals("niwo", harness.ic.visibleText)
    }

    @Test
    fun zhCompositionShowsCandidatesAndClickCommits() {
        harness.startInput()
        harness.tapKeys("ni")
        // Composing text is in the editor, candidates are in the bar.
        assertEquals("ni", harness.ic.visibleText)
        assertEquals("", harness.ic.committedText)
        val candidate = harness.candidateBar.findText("你")
        assertNotNull("candidate 你 should be shown", candidate)

        candidate!!.performClick()
        assertEquals("你", harness.ic.committedText)
        assertEquals("你", harness.ic.visibleText)
        assertTrue(harness.engine.calls.contains("selectCandidateGlobal"))
    }

    @Test
    fun spaceSelectsHighlightedCandidate() {
        harness.startInput()
        harness.tapKeys("ni")
        harness.tapSpace()
        assertEquals("你", harness.ic.committedText)
    }

    @Test
    fun backspaceEditsCompositionThenCommittedText() {
        harness.startInput()
        harness.tapKeys("ni")
        harness.tapBackspace()
        assertEquals("n", harness.ic.visibleText)
        harness.tapBackspace()
        assertEquals("", harness.ic.visibleText)
        // Nothing composing: backspace deletes committed text.
        harness.tapKeys("ni")
        harness.tapSpace()
        assertEquals("你", harness.ic.committedText)
        harness.tapBackspace()
        assertEquals("", harness.ic.committedText)
    }

    @Test
    fun enterCommitsRawComposition() {
        harness.startInput()
        harness.tapKeys("ni")
        harness.tapEnter()
        assertEquals("ni", harness.ic.committedText)
    }

    @Test
    fun enterPerformsEditorActionWhenDeclared() {
        harness.startInput(
            editorInfo(imeOptions = EditorInfo.IME_ACTION_SEARCH)
        )
        harness.tapEnter()
        assertEquals(
            listOf(EditorInfo.IME_ACTION_SEARCH),
            harness.ic.editorActions
        )
    }

    @Test
    fun modeToggleSwitchesBetweenZhAndEn() {
        harness.startInput()
        assertEquals(InputMode.ZH, harness.engine.currentMode)
        assertTrue(harness.clickDescription("Switch Chinese/English"))
        assertEquals(InputMode.EN, harness.engine.currentMode)

        harness.tapKeys("hi")
        // EN letters commit directly (first letter auto-capitalised).
        assertEquals("Hi", harness.ic.committedText)

        assertTrue(harness.clickDescription("Switch Chinese/English"))
        assertEquals(InputMode.ZH, harness.engine.currentMode)
        harness.tapKeys("ni")
        assertEquals("Hini", harness.ic.visibleText)
    }

    @Test
    fun staleCandidateIndexIsIgnored() {
        harness.startInput()
        harness.tapKeys("ni")
        val candidate = harness.candidateBar.findText("尼")
        assertNotNull(candidate)
        // Clear the composition, then fire the now-stale click: it
        // must not select whatever sits at that index now.
        harness.tapBackspace()
        harness.tapBackspace()
        candidate!!.performClick()
        assertEquals("", harness.ic.committedText)
    }

    private fun openEmojiViaMore() {
        assertTrue(harness.clickDescription("More actions", harness.candidateBar))
        val dialog = org.robolectric.shadows.ShadowAlertDialog
            .getLatestAlertDialog()
        assertNotNull("More overflow dialog", dialog)
        val list = dialog.listView
        // ToolbarAction order: CLIP SNIP OCR AUTO ONE_HAND EMOJI ...
        val emojiIndex = com.kbime.android.ui.ToolbarAction.values()
            .indexOf(com.kbime.android.ui.ToolbarAction.EMOJI)
        list.performItemClick(
            list.adapter.getView(emojiIndex, null, list), emojiIndex, emojiIndex.toLong()
        )
        harness.layoutRoot()
    }

    @Test
    fun drawerOpensSwitchesTabsAndCloses() {
        harness.startInput()
        // Emoji is not a default Quick Action Bar slot; open it via
        // the fixed More overflow.
        openEmojiViaMore()
        assertEquals(View.VISIBLE, harness.drawer.visibility)
        assertEquals(View.GONE, harness.keyboard.visibility)

        // Switch through every tab via the drawer header.
        for (tab in listOf("Kaomoji", "Clipboard", "Stats", "Emoji")) {
            assertTrue(
                "tab $tab clickable",
                harness.clickDescription(tab, harness.drawer)
            )
            assertEquals(View.VISIBLE, harness.drawer.visibility)
        }

        assertTrue(harness.clickDescription("Close", harness.drawer))
        assertEquals(View.GONE, harness.drawer.visibility)
        assertEquals(View.VISIBLE, harness.keyboard.visibility)
    }

    @Test
    fun emojiInsertCommitsGlyph() {
        harness.startInput()
        openEmojiViaMore()
        // The category row also shows this glyph; pick the grid cell
        // (no content description).
        val emoji = harness.drawer.walk()
            .filterIsInstance<android.widget.TextView>()
            .firstOrNull {
                it.text?.toString() == "😀" && it.contentDescription == null
            }
        assertNotNull("fake emoji should be listed", emoji)
        emoji!!.performClick()
        assertEquals("😀", harness.ic.committedText)
    }

    @Test
    fun settingsGearStartsSettingsActivity() {
        harness.startInput()
        assertTrue(
            harness.clickDescription("Keyboard settings", harness.candidateBar)
        )
        val started = shadowOf(harness.service).nextStartedActivity
        assertNotNull("settings activity should be started", started)
        assertEquals(
            "com.kbime.android.settings.SettingsActivity",
            started.component?.className
        )
    }

    @Test
    fun hardwareKeyEventsAreConsumedSafely() {
        harness.startInput()
        val down = KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_A)
        // Robolectric KeyEvents carry no unicode char by default; the
        // service must simply not crash and not commit garbage.
        harness.service.onKeyDown(KeyEvent.KEYCODE_A, down)
        harness.service.onKeyDown(
            KeyEvent.KEYCODE_SHIFT_LEFT,
            KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_SHIFT_LEFT)
        )
        harness.service.onKeyDown(
            KeyEvent.KEYCODE_UNKNOWN,
            KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_UNKNOWN)
        )
    }

    @Test
    fun engineFailureDoesNotCrashService() {
        harness.startInput()
        harness.engine.throwOnProcessKey = true
        // The crash guard swallows the failure; the IME stays usable.
        harness.tapKeys("ni")
        harness.engine.throwOnProcessKey = false
        harness.tapKeys("wo")
        assertTrue(harness.ic.visibleText.isNotEmpty())
    }

    @Test
    fun randomInputSequencesDoNotCrash() {
        harness.startInput()
        val random = Random(20261215)
        val letters = "abcdefghijklmnopqrstuvwxyz"
        repeat(600) {
            when (random.nextInt(12)) {
                0 -> harness.tapSpace()
                1 -> harness.tapBackspace()
                2 -> harness.tapEnter()
                3 -> harness.clickDescription(
                    "Switch Chinese/English", harness.candidateBar
                )
                4 -> harness.clickDescription("Emoji", harness.candidateBar)
                5 -> harness.clickDescription("Clipboard", harness.candidateBar)
                6 -> harness.clickDescription("Close", harness.drawer)
                7 -> harness.service.onStartInputView(
                    editorInfo(), random.nextBoolean()
                )
                8 -> harness.service.onFinishInputView(random.nextBoolean())
                9 -> harness.service.onKeyDown(
                    random.nextInt(0, 300),
                    KeyEvent(KeyEvent.ACTION_DOWN, random.nextInt(0, 300))
                )
                else -> harness.tapKey(letters[random.nextInt(letters.length)])
            }
        }
        // Still alive and responsive after the fuzz sequence.
        harness.engine.setMode(InputMode.ZH)
        harness.service.onStartInputView(editorInfo(), false)
        harness.tapKeys("ni")
        assertTrue(harness.ic.visibleText.contains("ni"))
        // Tap ring holds types only, bounded at capacity.
        val types = harness.service.tapSequenceForTest()
            .split(",").filter { it.isNotEmpty() }
        assertTrue(types.size <= 20)
        val allowed = setOf(
            "letter", "digit", "symbol", "space", "backspace", "enter",
            "mode-switch-zh", "mode-switch-en", "candidate-select",
            "toolbar", "settings-open", "drawer", "gesture", "shift",
            "globe"
        )
        assertTrue("unexpected tap types: $types", types.all { it in allowed })
    }
}
