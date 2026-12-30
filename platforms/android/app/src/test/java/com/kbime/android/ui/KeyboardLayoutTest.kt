package com.kbime.android.ui

import com.kbime.android.model.InputMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyboardLayoutTest {

    @Test
    fun alphaRowOneHasDigitFlickHints() {
        val rows = KeyboardLayout.rows(
            KeyboardLayer.ALPHA, InputMode.ZH, shifted = false, showNumberRow = false
        )
        assertEquals(4, rows.size)
        assertEquals(10, rows[0].size)
        assertEquals("q", rows[0][0].label)
        assertEquals("1", rows[0][0].flickUpLabel)
        assertEquals("p", rows[0][9].label)
        assertEquals("0", rows[0][9].flickUpLabel)
    }

    @Test
    fun numberRowAboveQwertyByDefault() {
        val rows = KeyboardLayout.rows(KeyboardLayer.ALPHA, InputMode.ZH, shifted = false)
        assertEquals(5, rows.size)
        assertEquals(
            listOf("1", "2", "3", "4", "5", "6", "7", "8", "9", "0"),
            rows[0].map { it.label }
        )
        assertTrue(rows[0].all { it.action == KeyAction.CHAR })
        assertEquals("q", rows[1][0].label)
        // Number row is shorter than letter rows.
        val weights = KeyboardLayout.rowWeights(KeyboardLayer.ALPHA, showNumberRow = true)
        assertEquals(5, weights.size)
        assertTrue(weights[0] < 1f)
        assertEquals(4f + KeyboardLayout.NUMBER_ROW_WEIGHT,
            KeyboardLayout.totalRowWeight(showNumberRow = true), 0.001f)
        assertEquals(4f, KeyboardLayout.totalRowWeight(showNumberRow = false), 0.001f)
    }

    @Test
    fun symbolsLayerHasNoExtraNumberRow() {
        val rows = KeyboardLayout.rows(KeyboardLayer.SYMBOLS, InputMode.ZH, shifted = false)
        assertEquals(4, rows.size)
        assertEquals("1", rows[0][0].label)
    }

    @Test
    fun enShiftUppercasesLetters() {
        val rows = KeyboardLayout.rows(KeyboardLayer.ALPHA, InputMode.EN, shifted = true)
        assertEquals("Q", rows[1][0].label)
        assertEquals("A", rows[2][0].label)
        assertEquals("English", rows.last().first { it.action == KeyAction.SPACE }.label)
    }

    @Test
    fun bottomRowMatchesDrawnSpec() {
        // 123 | 符 | comma | wide space | period | action label.
        for (layer in KeyboardLayer.values()) {
            for (mode in InputMode.values()) {
                val bottom = KeyboardLayout.rows(layer, mode, shifted = false).last()
                assertEquals(
                    listOf(
                        KeyAction.KEYPAD_TOGGLE, KeyAction.SYMBOLS_TOGGLE,
                        KeyAction.COMMA, KeyAction.SPACE,
                        KeyAction.PERIOD, KeyAction.ENTER
                    ),
                    bottom.map { it.action }
                )
                assertEquals("Return", bottom[5].label)
                // Space is the widest key.
                assertTrue(bottom[3].weight > bottom.maxOf { it.weight } - 0.001f)
            }
        }
        val alpha = KeyboardLayout.rows(KeyboardLayer.ALPHA, InputMode.ZH, false).last()
        assertEquals("123", alpha[0].label)
        assertEquals("符", alpha[1].label)
        val keypad = KeyboardLayout.rows(KeyboardLayer.KEYPAD, InputMode.ZH, false).last()
        assertEquals("ABC", keypad[0].label)
        val symbols = KeyboardLayout.rows(KeyboardLayer.SYMBOLS, InputMode.ZH, false).last()
        assertEquals("更多", symbols[1].label)
        val ext = KeyboardLayout.rows(KeyboardLayer.SYMBOLS_EXT, InputMode.ZH, false).last()
        assertEquals("ABC", ext[1].label)
    }

    @Test
    fun keypadAndSymbolPagesExist() {
        val keypad = KeyboardLayout.rows(KeyboardLayer.KEYPAD, InputMode.EN, false)
        assertEquals(5, keypad.size)
        assertEquals(listOf("1", "2", "3", "-"), keypad[0].map { it.label })
        val ext = KeyboardLayout.rows(KeyboardLayer.SYMBOLS_EXT, InputMode.EN, false)
        assertTrue(ext.flatten().map { it.label }.containsAll(
            listOf("[", "]", "{", "}", "\\", "|", "^", "`")
        ))
        // Enter label flows through.
        val zh = KeyboardLayout.rows(
            KeyboardLayer.ALPHA, InputMode.ZH, false, enterLabel = "换行"
        ).last()
        assertEquals("换行", zh.last().label)
    }

    @Test
    fun zhModeUsesChinesePunctuationWithFlicks() {
        val bottom = KeyboardLayout.rows(KeyboardLayer.ALPHA, InputMode.ZH, false).last()
        val comma = bottom.first { it.action == KeyAction.COMMA }
        assertEquals("，", comma.tapText)
        assertEquals("、", comma.flickUpLabel)
        val period = bottom.first { it.action == KeyAction.PERIOD }
        assertEquals("。", period.tapText)
        assertEquals("？", period.flickUpLabel)
        assertEquals("中文", bottom.first { it.action == KeyAction.SPACE }.label)
    }

    @Test
    fun enModeUsesAsciiPunctuationWithFlicks() {
        val bottom = KeyboardLayout.rows(KeyboardLayer.ALPHA, InputMode.EN, false).last()
        val comma = bottom.first { it.action == KeyAction.COMMA }
        assertEquals(",", comma.tapText)
        assertEquals(";", comma.flickUpLabel)
        val period = bottom.first { it.action == KeyAction.PERIOD }
        assertEquals(".", period.tapText)
        assertEquals("?", period.flickUpLabel)
    }

    @Test
    fun noModeToggleInBottomRow() {
        // Mode toggle lives in toolbar/bottom nav, not the key rows.
        for (layer in KeyboardLayer.values()) {
            val rows = KeyboardLayout.rows(layer, InputMode.ZH, false)
            assertFalse(rows.flatten().any { it.action == KeyAction.MODE_TOGGLE })
            assertFalse(rows.flatten().any { it.action == KeyAction.GLOBE })
        }
    }

    @Test
    fun themeEnforcesSignatureAccentAndMinFontSize() {
        assertEquals(0xFF99AEBB.toInt(), KeyboardTheme.ACCENT_COLOR)
        assertTrue(KeyboardTheme.MIN_FONT_SIZE_SP >= 12f)
        assertTrue(KeyboardTheme.FLICK_HINT_TEXT_SP >= 12f)
        assertTrue(KeyboardTheme.SPECIAL_KEY_TEXT_SP >= 12f)
        assertTrue(KeyboardTheme.PRIMARY_KEY_TEXT_SP >= 12f)
        assertTrue(KeyboardTheme.CANDIDATE_TEXT_SP >= 12f)
        assertEquals(46f, KeyboardTheme.CANDIDATE_BAR_HEIGHT_DP, 0.001f)
    }
}
