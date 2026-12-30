package com.kbime.android.ui

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Regression: the toolbar used to hide entirely under
 * candidates/predictions, so the settings gear and zh/en toggle
 * were effectively unreachable. Badge and gear are always visible;
 * only the middle section swaps.
 */
class ToolbarRowLogicTest {

    @Test
    fun badgeAndGearAlwaysVisible() {
        for (count in listOf(0, 1, 6, 60)) {
            assertTrue(ToolbarRowLogic.modeBadgeVisible(count))
            assertTrue(ToolbarRowLogic.settingsVisible(count))
        }
    }

    @Test
    fun middleSectionSwapsWithCandidates() {
        assertTrue(ToolbarRowLogic.toolbarButtonsVisible(0))
        assertFalse(ToolbarRowLogic.showingCandidates(0))
        assertFalse(ToolbarRowLogic.toolbarButtonsVisible(1))
        assertTrue(ToolbarRowLogic.showingCandidates(1))
        assertTrue(ToolbarRowLogic.showingCandidates(60))
    }
}
