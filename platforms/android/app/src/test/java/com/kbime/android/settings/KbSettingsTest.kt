package com.kbime.android.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class KbSettingsTest {

    @Test
    fun defaultsMatchBaiduGboardDimensions() {
        val d = KbSettings()
        // 200dp base = four ~50dp rows; number row adds a shorter row,
        // ~236dp keyboard / ~282dp with the candidate-toolbar row.
        assertEquals(200f, KbSettings.BASE_HEIGHT_DP, 0.001f)
        assertEquals(100, d.heightPercent)
        assertTrue(d.showNumberRow)
        assertTrue(d.autocorrect)
        assertTrue(d.autoCapitalize)
        assertTrue(d.doubleSpacePeriod)
        assertEquals(1, d.pinyinScheme) // Microsoft shuangpin default
        assertEquals(6, d.pageSize)
    }

    @Test
    fun clampedKeepsValuesInRange() {
        val s = KbSettings(heightPercent = 500, pinyinScheme = 9, pageSize = 99).clamped()
        assertEquals(KbSettings.MAX_HEIGHT_PERCENT, s.heightPercent)
        assertEquals(3, s.pinyinScheme)
        assertEquals(9, s.pageSize)
        val low = KbSettings(heightPercent = 10, pinyinScheme = -1, pageSize = 1).clamped()
        assertEquals(KbSettings.MIN_HEIGHT_PERCENT, low.heightPercent)
        assertEquals(0, low.pinyinScheme)
        assertEquals(3, low.pageSize)
    }
}
