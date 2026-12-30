package com.kbime.android.report

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TapRingTest {

    @Test
    fun ringKeepsLastTwentyTypesOnly() {
        val ring = TapRing()
        repeat(25) { ring.record(TapType.LETTER) }
        ring.record(TapType.SPACE)
        ring.record(TapType.MODE_SWITCH_EN)
        assertEquals(20, ring.size())
        val snapshot = ring.snapshot()
        assertTrue(snapshot.endsWith("space,mode-switch-en"))
        // Types only: no single-letter tokens that could be content.
        assertTrue(snapshot.split(",").all { it.length > 1 })
    }

    @Test
    fun classifyNeverRetainsExactKey() {
        assertEquals(TapType.LETTER, tapTypeOf("q"))
        assertEquals(TapType.LETTER, tapTypeOf("中"))
        assertEquals(TapType.DIGIT, tapTypeOf("7"))
        assertEquals(TapType.SYMBOL, tapTypeOf("。"))
        assertEquals(TapType.SYMBOL, tapTypeOf(""))
    }

    @Test
    fun clearEmptiesRing() {
        val ring = TapRing()
        ring.record(TapType.LETTER)
        ring.clear()
        assertEquals("", ring.snapshot())
    }

    @Test
    fun gateDedupesAndCaps() {
        val gate = AutoReportGate(windowMs = 1000, maxPerProcess = 2)
        assertTrue(gate.shouldSend("NullPointerException", 0))
        assertFalse(gate.shouldSend("NullPointerException", 500))
        assertTrue(gate.shouldSend("IllegalStateException", 500))
        // Process cap reached.
        assertFalse(gate.shouldSend("Other", 5000))
    }

    @Test
    fun gateAllowsAgainAfterWindow() {
        val gate = AutoReportGate(windowMs = 1000, maxPerProcess = 5)
        assertTrue(gate.shouldSend("Boom", 0))
        assertTrue(gate.shouldSend("Boom", 1001))
    }
}
