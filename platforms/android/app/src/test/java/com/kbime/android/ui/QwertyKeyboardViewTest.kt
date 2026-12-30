package com.kbime.android.ui

import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import androidx.test.core.app.ApplicationProvider
import com.kbime.android.fakes.KeyGeometry
import com.kbime.android.fakes.tapFraction
import com.kbime.android.model.InputMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import kotlin.random.Random

/** Simulated touch tests for [QwertyKeyboardView] (Robolectric). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class QwertyKeyboardViewTest {

    private lateinit var keyboard: QwertyKeyboardView
    private val events = mutableListOf<String>()

    @Before
    fun setUp() {
        keyboard = QwertyKeyboardView(
            ApplicationProvider.getApplicationContext()
        )
        keyboard.listener = object : QwertyKeyboardView.Listener {
            override fun onCharKey(charText: String) {
                events += "char:$charText"
            }
            override fun onBackspace(clearCompositionOrWord: Boolean) {
                events += "backspace:$clearCompositionOrWord"
            }
            override fun onEnter() { events += "enter" }
            override fun onSpace() { events += "space" }
            override fun onShiftToggle() { events += "shift" }
            override fun onModeToggle() { events += "mode" }
            override fun onSpaceSwipe(direction: Int) {
                events += "spaceSwipe:$direction"
            }
            override fun onSpaceVerticalSwipe(direction: Int) {
                events += "spaceVerticalSwipe:$direction"
            }
            override fun onSwitchKeyboard() { events += "globe" }
            override fun onVoiceStart() { events += "voiceStart" }
            override fun onVoiceStop(cancelled: Boolean) {
                events += "voiceStop:$cancelled"
            }
        }
        layout()
    }

    private fun layout() {
        keyboard.measure(
            View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(600, View.MeasureSpec.EXACTLY)
        )
        keyboard.layout(0, 0, keyboard.measuredWidth, keyboard.measuredHeight)
    }

    private fun tap(fraction: Pair<Float, Float>) =
        keyboard.tapFraction(fraction)

    private fun tapChar(ch: Char) = tap(KeyGeometry.charKey(ch))

    @Test
    fun keyboardIsExposedToAccessibility() {
        // Regression: a plain non-clickable canvas View is pruned
        // from the accessibility tree, so TalkBack/UIAutomator
        // could not see the showing keyboard at all.
        assertEquals(
            View.IMPORTANT_FOR_ACCESSIBILITY_YES,
            keyboard.importantForAccessibility
        )
        assertEquals("Keyboard", keyboard.contentDescription)
    }

    @Test
    fun letterTapsReportChars() {
        "nihao".forEach { tapChar(it) }
        assertEquals(
            listOf("char:n", "char:i", "char:h", "char:a", "char:o"),
            events
        )
    }

    @Test
    fun everyLetterAndDigitKeyIsReachable() {
        val letters = "qwertyuiopasdfghjklzxcvbnm"
        letters.forEach { tapChar(it) }
        assertEquals(
            letters.map { "char:$it" }, events
        )
        events.clear()
        "1234567890".forEach { tapChar(it) }
        assertEquals("1234567890".map { "char:$it" }, events)
    }

    @Test
    fun spaceEnterBackspaceReportEvents() {
        tap(KeyGeometry.SPACE)
        tap(KeyGeometry.ENTER)
        tap(KeyGeometry.BACKSPACE)
        assertEquals(
            listOf("space", "enter", "backspace:false"), events
        )
    }

    @Test
    fun shiftInZhReportsToggleOnly() {
        keyboard.setInputMode(InputMode.ZH)
        tap(KeyGeometry.SHIFT)
        tapChar('a')
        // ZH shift is the service's mode-switch shortcut; the view
        // itself does not uppercase.
        assertEquals(listOf("shift", "char:a"), events)
    }

    @Test
    fun shiftInEnUppercasesNextLetterOnly() {
        keyboard.setInputMode(InputMode.EN)
        tap(KeyGeometry.SHIFT)
        tapChar('a')
        tapChar('b')
        assertEquals(listOf("shift", "char:A", "char:b"), events)
    }

    @Test
    fun symbolsLayerToggleRoundTrips() {
        tap(KeyGeometry.SYMBOLS_TOGGLE)
        // Symbols layer: 4 equal rows; top-left area is the digit row.
        tap(0.05f to 0.125f)
        assertEquals(listOf("char:1"), events)
        // 符 again -> extensive page (更多), again -> ABC back to letters.
        tap(1.8f / 9.2f to 0.875f)
        tap(1.8f / 9.2f to 0.875f)
        tapChar('q')
        assertEquals(listOf("char:1", "char:q"), events)
    }

    @Test
    fun keypadToggleRoundTrips() {
        tap(KeyGeometry.KEYPAD_TOGGLE)
        // Keypad: 5 rows; top-left is 1.
        tap(0.125f to 0.1f)
        assertEquals(listOf("char:1"), events)
        // ABC (bottom-left) back to letters.
        tap(KeyGeometry.KEYPAD_TOGGLE)
        tapChar('q')
        assertEquals(listOf("char:1", "char:q"), events)
    }

    @Test
    fun flickUpCommitsSymbol() {
        // Flick up on 'q' commits its flick label '1'.
        val (fx, fy) = KeyGeometry.charKey('q')
        val x = fx * keyboard.width
        val y = fy * keyboard.height
        val now = SystemClock.uptimeMillis()
        val down = MotionEvent.obtain(now, now, MotionEvent.ACTION_DOWN, x, y, 0)
        val move = MotionEvent.obtain(
            now, now + 30, MotionEvent.ACTION_MOVE, x, y - 120f, 0
        )
        val up = MotionEvent.obtain(
            now, now + 60, MotionEvent.ACTION_UP, x, y - 120f, 0
        )
        try {
            keyboard.dispatchTouchEvent(down)
            keyboard.dispatchTouchEvent(move)
            keyboard.dispatchTouchEvent(up)
        } finally {
            down.recycle(); move.recycle(); up.recycle()
        }
        assertEquals(listOf("char:1"), events)
    }

    @Test
    fun cancelDoesNotCommit() {
        val (fx, fy) = KeyGeometry.charKey('a')
        val x = fx * keyboard.width
        val y = fy * keyboard.height
        val now = SystemClock.uptimeMillis()
        val down = MotionEvent.obtain(now, now, MotionEvent.ACTION_DOWN, x, y, 0)
        val cancel = MotionEvent.obtain(
            now, now + 10, MotionEvent.ACTION_CANCEL, x, y, 0
        )
        try {
            keyboard.dispatchTouchEvent(down)
            keyboard.dispatchTouchEvent(cancel)
        } finally {
            down.recycle(); cancel.recycle()
        }
        assertTrue(events.isEmpty())
    }

    @Test
    fun modeAndLayerChangesDoNotCrash() {
        repeat(20) {
            keyboard.setInputMode(InputMode.EN)
            keyboard.setInputMode(InputMode.ZH)
            keyboard.setShifted(true)
            keyboard.setShifted(false)
            keyboard.showNumberRow = false
            layout()
            keyboard.showNumberRow = true
            layout()
            keyboard.heightPercent = 140
            keyboard.heightPercent = 90
            keyboard.heightPercent = 100
            keyboard.predictedNextLetters = setOf('n', 'i')
            tapChar('n')
        }
        assertEquals(20, events.count { it == "char:n" })
    }

    @Test
    fun randomTouchSequencesDoNotCrash() {
        val random = Random(42)
        val actions = listOf(
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE,
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL
        )
        repeat(1000) {
            val now = SystemClock.uptimeMillis()
            val event = MotionEvent.obtain(
                now, now,
                actions[random.nextInt(actions.size)],
                random.nextFloat() * keyboard.width * 1.2f - 50f,
                random.nextFloat() * keyboard.height * 1.2f - 50f,
                0
            )
            try {
                keyboard.dispatchTouchEvent(event)
            } finally {
                event.recycle()
            }
            if (it % 200 == 0) {
                keyboard.setInputMode(
                    if (random.nextBoolean()) InputMode.ZH else InputMode.EN
                )
            }
        }
        // Still responsive afterwards. Reset layer/mode state the fuzz
        // may have left behind (symbols layer, shift) via a fresh view
        // state: toggle symbols back if needed is unknowable, so just
        // verify taps produce events without crashing.
        events.clear()
        tap(KeyGeometry.SPACE)
        tapChar('a')
        assertTrue(events.isNotEmpty())
    }

    @Test
    fun nullListenerDoesNotCrash() {
        keyboard.listener = null
        tapChar('a')
        tap(KeyGeometry.SPACE)
        tap(KeyGeometry.BACKSPACE)
        assertTrue(events.isEmpty())
    }

    @Test
    fun spaceGesturePolicyDisambiguates() {
        val none = SpaceGesturePolicy.Mode.NONE
        // Quick tap: neither mode.
        assertEquals(none, SpaceGesturePolicy.decide(100, 0f, 0f, none))
        // Stationary hold 450ms: voice.
        assertEquals(
            SpaceGesturePolicy.Mode.VOICE,
            SpaceGesturePolicy.decide(450, 0f, 3f, none)
        )
        // Slide >10dp before threshold: cursor, even at hold time.
        assertEquals(
            SpaceGesturePolicy.Mode.CURSOR,
            SpaceGesturePolicy.decide(200, 11f, 11f, none)
        )
        assertEquals(
            SpaceGesturePolicy.Mode.CURSOR,
            SpaceGesturePolicy.decide(500, -15f, 15f, none)
        )
        // Drift beyond slop but not horizontal: no voice.
        assertEquals(none, SpaceGesturePolicy.decide(500, 0f, 20f, none))
        // Once voice started, movement never flips to cursor.
        assertEquals(
            SpaceGesturePolicy.Mode.VOICE,
            SpaceGesturePolicy.decide(900, 60f, 60f, SpaceGesturePolicy.Mode.VOICE)
        )
        // Once cursor, stays cursor.
        assertEquals(
            SpaceGesturePolicy.Mode.CURSOR,
            SpaceGesturePolicy.decide(900, 0f, 0f, SpaceGesturePolicy.Mode.CURSOR)
        )
    }

    @Test
    fun stationarySpaceHoldStartsVoiceAndReleaseStops() {
        val (fx, fy) = KeyGeometry.SPACE
        val x = fx * keyboard.width
        val y = fy * keyboard.height
        val now = SystemClock.uptimeMillis()
        val down = MotionEvent.obtain(now, now, MotionEvent.ACTION_DOWN, x, y, 0)
        val up = MotionEvent.obtain(now, now + 600, MotionEvent.ACTION_UP, x, y, 0)
        try {
            keyboard.dispatchTouchEvent(down)
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper())
                .idleFor(500, java.util.concurrent.TimeUnit.MILLISECONDS)
            assertEquals(listOf("voiceStart"), events)
            keyboard.dispatchTouchEvent(up)
            // Release stops voice and inserts no space.
            assertEquals(listOf("voiceStart", "voiceStop:false"), events)
        } finally {
            down.recycle(); up.recycle()
        }
    }

    @Test
    fun spaceSlideEngagesCursorNotVoice() {
        val (fx, fy) = KeyGeometry.SPACE
        val x = fx * keyboard.width
        val y = fy * keyboard.height
        val now = SystemClock.uptimeMillis()
        val down = MotionEvent.obtain(now, now, MotionEvent.ACTION_DOWN, x, y, 0)
        // Slide well past 10dp (density-independent: use 15% width).
        val move = MotionEvent.obtain(
            now, now + 100, MotionEvent.ACTION_MOVE,
            x + keyboard.width * 0.15f, y, 0
        )
        val up = MotionEvent.obtain(
            now, now + 200, MotionEvent.ACTION_UP,
            x + keyboard.width * 0.15f, y, 0
        )
        try {
            keyboard.dispatchTouchEvent(down)
            keyboard.dispatchTouchEvent(move)
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper())
                .idleFor(600, java.util.concurrent.TimeUnit.MILLISECONDS)
            keyboard.dispatchTouchEvent(up)
            assertTrue(events.none { it.startsWith("voice") })
            assertTrue(events.none { it == "space" })
            assertTrue(events.any { it.startsWith("spaceSwipe") })
        } finally {
            down.recycle(); move.recycle(); up.recycle()
        }
    }
}
