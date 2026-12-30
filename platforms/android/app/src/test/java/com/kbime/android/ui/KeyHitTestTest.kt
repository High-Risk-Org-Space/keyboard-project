package com.kbime.android.ui

import com.kbime.android.model.InputMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyHitTestTest {

    // Two keys with a 10px gap between them, like the drawn key padding.
    private val a = KeyRect(KeySpec("a"), 0f, 0f, 40f, 50f)
    private val b = KeyRect(KeySpec("b"), 50f, 0f, 90f, 50f)
    private val c = KeyRect(KeySpec("c"), 0f, 60f, 40f, 110f)
    private val rects = listOf(a, b, c)

    @Test
    fun insideKeyResolvesToThatKey() {
        assertEquals("a", KeyHitTest.nearest(rects, 20f, 25f)?.spec?.label)
        assertEquals("b", KeyHitTest.nearest(rects, 89f, 49f)?.spec?.label)
    }

    @Test
    fun horizontalGapResolvesToNearerKey() {
        // Gap x in [40, 50): left half -> a, right half -> b. No dead zone.
        assertEquals("a", KeyHitTest.nearest(rects, 42f, 25f)?.spec?.label)
        assertEquals("b", KeyHitTest.nearest(rects, 48f, 25f)?.spec?.label)
        assertEquals("a", KeyHitTest.nearest(rects, 44.9f, 25f)?.spec?.label)
        assertEquals("b", KeyHitTest.nearest(rects, 45.1f, 25f)?.spec?.label)
    }

    @Test
    fun verticalGapAndCornerResolve() {
        assertEquals("a", KeyHitTest.nearest(rects, 20f, 54f)?.spec?.label)
        assertEquals("c", KeyHitTest.nearest(rects, 20f, 56f)?.spec?.label)
        // Corner gap between all three.
        val hit = KeyHitTest.nearest(rects, 45f, 55f)
        assertTrue(hit != null)
    }

    @Test
    fun outsideKeyboardStillResolvesToEdgeKey() {
        assertEquals("a", KeyHitTest.nearest(rects, -30f, 25f)?.spec?.label)
        assertEquals("b", KeyHitTest.nearest(rects, 500f, 25f)?.spec?.label)
        assertEquals("c", KeyHitTest.nearest(rects, 20f, 500f)?.spec?.label)
        assertEquals("a", KeyHitTest.nearest(rects, 20f, -100f)?.spec?.label)
    }

    @Test
    fun emptyRectsResolveToNull() {
        assertNull(KeyHitTest.nearest(emptyList(), 0f, 0f))
    }

    @Test
    fun bottomRowHasKeypadAndSymbolKeys() {
        // IME switching moved to the bottom nav bar (hold EN/ZH);
        // the key row carries 123 and 符 instead of a globe.
        for (layer in KeyboardLayer.values()) {
            for (mode in InputMode.values()) {
                val rows = KeyboardLayout.rows(layer, mode, shifted = false)
                assertTrue(
                    "123 key missing in $layer/$mode",
                    rows.last().any { it.action == KeyAction.KEYPAD_TOGGLE }
                )
                assertTrue(
                    "symbol key missing in $layer/$mode",
                    rows.last().any { it.action == KeyAction.SYMBOLS_TOGGLE }
                )
            }
        }
    }

    // Predicted-key enlargement: a is predicted, b is not.
    private val predictedRects = listOf(
        KeyRect(KeySpec("a"), 0f, 0f, 40f, 50f),
        KeyRect(KeySpec("b"), 50f, 0f, 90f, 50f)
    )

    @Test
    fun gapTapNearerNonPredictedStillResolvesToPredicted() {
        // x=48 is in the gap, nearer b (2px) than a (8px), but a is
        // predicted so its enlarged target wins.
        assertEquals(
            "b",
            KeyHitTest.nearest(predictedRects, 48f, 25f)?.spec?.label
        )
        assertEquals(
            "a",
            KeyHitTest.nearest(predictedRects, 48f, 25f, setOf('a'))?.spec?.label
        )
    }

    @Test
    fun predictedStealsOnlyNeighbourEdgeNotCentre() {
        // Just inside b's left edge: predicted a wins.
        assertEquals(
            "a",
            KeyHitTest.nearest(predictedRects, 51f, 25f, setOf('a'))?.spec?.label
        )
        // Near b's centre: unaffected.
        assertEquals(
            "b",
            KeyHitTest.nearest(predictedRects, 70f, 25f, setOf('a'))?.spec?.label
        )
        assertEquals(
            "b",
            KeyHitTest.nearest(predictedRects, 85f, 25f, setOf('a'))?.spec?.label
        )
        // Inside predicted a itself still a.
        assertEquals(
            "a",
            KeyHitTest.nearest(predictedRects, 20f, 25f, setOf('a'))?.spec?.label
        )
    }

    @Test
    fun longPressPolicyTimingAndSlop() {
        assertFalse(LongPressPolicy.shouldCommit(0L, 349L, 0f, 12f, false))
        assertTrue(LongPressPolicy.shouldCommit(0L, 350L, 0f, 12f, false))
        assertTrue(LongPressPolicy.shouldCommit(100L, 500L, 12f, 12f, false))
        assertFalse(LongPressPolicy.shouldCommit(0L, 500L, 13f, 12f, false))
        assertFalse(LongPressPolicy.shouldCommit(0L, 500L, 0f, 12f, true))
    }

    @Test
    fun symbolPaletteContentsAndCells() {
        // Limited palette (2026-12-29 spec): only punctuation not
        // already assigned to a letter flick/long-press symbol.
        assertEquals(18, SymbolPalette.EN_SYMBOLS.size)
        assertEquals(12, SymbolPalette.ZH_SYMBOLS.size)
        assertEquals(
            listOf(
                ".", ",", "\"", "[", "]", "{",
                "}", "=", "\\", "|", "~", "^",
                "_", "<", ">", "`", "…", "—"
            ),
            SymbolPalette.EN_SYMBOLS
        )
        assertEquals(
            listOf("。", "，", "、", "…", "—", "·", "《", "》", "「", "」", "『", "』"),
            SymbolPalette.ZH_SYMBOLS
        )
        // No letter-assigned duplicates in either palette.
        val letterSymbols = listOf(
            "@", "#", "$", "%", "&", "*", "-", "+", "(", ")",
            "!", "?", ":", ";", "/", "'",
            "？", "！", "；", "："
        )
        assertTrue(SymbolPalette.EN_SYMBOLS.none { it in letterSymbols })
        assertTrue(SymbolPalette.ZH_SYMBOLS.none { it in letterSymbols })
        assertEquals(3, SymbolPalette.rows(InputMode.EN))
        assertEquals(2, SymbolPalette.rows(InputMode.ZH))
        // 6 cols x 3 rows over (0,0)-(600,300): cell 100x100.
        assertEquals(0, SymbolPalette.cellIndexAt(50f, 50f, 0f, 0f, 600f, 300f, 18))
        assertEquals(7, SymbolPalette.cellIndexAt(150f, 150f, 0f, 0f, 600f, 300f, 18))
        assertEquals(17, SymbolPalette.cellIndexAt(550f, 250f, 0f, 0f, 600f, 300f, 18))
        assertEquals(-1, SymbolPalette.cellIndexAt(-5f, 50f, 0f, 0f, 600f, 300f, 18))
        assertEquals(-1, SymbolPalette.cellIndexAt(50f, 350f, 0f, 0f, 600f, 300f, 18))
    }

    @Test
    fun spaceCursorStepsAreProportional() {
        val step = 12f
        assertEquals(0, SpaceCursorPolicy.stepsFor(11f, step))
        assertEquals(1, SpaceCursorPolicy.stepsFor(12f, step))
        assertEquals(3, SpaceCursorPolicy.stepsFor(40f, step))
        assertEquals(-2, SpaceCursorPolicy.stepsFor(-25f, step))
        assertEquals(2, SpaceCursorPolicy.deltaSteps(1, 40f, step))
        assertEquals(-1, SpaceCursorPolicy.deltaSteps(3, 25f, step))
        assertEquals(0, SpaceCursorPolicy.deltaSteps(0, 100f, 0f))
    }

    @Test
    fun chipLayoutIsLengthBasedOverflowHidden() {
        // Empty list shows nothing.
        assertEquals(0, ChipLayout.visibleCount(emptyList(), 300, 4))
        // Short chips: as many as fit, no fixed count.
        assertEquals(3, ChipLayout.visibleCount(listOf(50, 50, 50), 300, 4))
        // First chip that does not fully fit hides itself and the rest,
        // even if a later short chip would have fit.
        assertEquals(3, ChipLayout.visibleCount(listOf(100, 100, 90, 10), 300, 4))
        // One long candidate + two short (long-sentence model).
        assertEquals(3, ChipLayout.visibleCount(listOf(200, 40, 40), 300, 4))
        // First candidate always shown, even wider than the bar.
        assertEquals(1, ChipLayout.visibleCount(listOf(500, 40), 300, 4))
        // Exact fit counts as fitting.
        assertEquals(2, ChipLayout.visibleCount(listOf(148, 148), 300, 4))
    }
}
