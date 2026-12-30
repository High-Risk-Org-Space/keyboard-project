package com.kbime.android.engine

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RerankPreferenceTest {
    @Test
    fun defaultsOffWhenUnset() {
        assertFalse(RerankPreference.DEFAULT)
        assertFalse(RerankPreference.read { _, def -> def })
    }

    @Test
    fun readsStoredValueUnderExpectedKey() {
        var seenKey = ""
        val on = RerankPreference.read { k, _ -> seenKey = k; true }
        assertTrue(on)
        assertEquals("enable_rerank", seenKey)
        assertFalse(RerankPreference.read { _, _ -> false })
    }
}
