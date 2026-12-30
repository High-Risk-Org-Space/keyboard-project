package com.kbime.android.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class ToolbarConfigTest {

    @Test
    fun defaultsAreDrawnSlots() {
        assertEquals(
            listOf(
                ToolbarAction.CLIP, ToolbarAction.SNIP, ToolbarAction.OCR,
                ToolbarAction.AUTO, ToolbarAction.ONE_HAND
            ),
            ToolbarConfig.parse(null)
        )
        assertEquals(ToolbarConfig.DEFAULT_SLOTS, ToolbarConfig.parse(""))
    }

    @Test
    fun parseSerializeRoundTripWithFallback() {
        val slots = listOf(
            ToolbarAction.EMOJI, ToolbarAction.CURSOR,
            ToolbarAction.INCOGNITO, ToolbarAction.FLOATING,
            ToolbarAction.RESIZE
        )
        assertEquals(slots, ToolbarConfig.parse(ToolbarConfig.serialize(slots)))
        // Unknown names fall back per-slot to the default.
        val parsed = ToolbarConfig.parse("EMOJI,BOGUS,OCR")
        assertEquals(ToolbarAction.EMOJI, parsed[0])
        assertEquals(ToolbarAction.SNIP, parsed[1])
        assertEquals(ToolbarAction.OCR, parsed[2])
        assertEquals(5, parsed.size)
    }

    @Test
    fun cycleAdvancesOneSlot() {
        val next = ToolbarConfig.cycle(ToolbarConfig.DEFAULT_SLOTS, 0)
        assertEquals(ToolbarAction.SNIP, next[0])
        assertEquals(ToolbarAction.SNIP, next[1])
    }
}
