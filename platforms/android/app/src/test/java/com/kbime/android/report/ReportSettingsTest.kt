package com.kbime.android.report

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReportSettingsTest {

    @Test
    fun urlJoinsEndpointAndRoute() {
        val s = ReportSettings("https://example.invalid/", "/a/b/", "key")
        assertTrue(s.isConfigured)
        assertEquals("https://example.invalid/a/b", s.reportUrl())
    }

    @Test
    fun rejectsNonHttpsAndBlankParts() {
        assertNull(ReportSettings("http://example.invalid", "a/b", "key").reportUrl())
        assertNull(ReportSettings("", "a/b", "key").reportUrl())
        assertNull(ReportSettings("https://example.invalid", "", "key").reportUrl())
        assertNull(ReportSettings("https://example.invalid", "a b", "key").reportUrl())
        assertFalse(ReportSettings("https://example.invalid", "a/b", "").isConfigured)
        assertFalse(ReportSettings().isConfigured)
    }
}
