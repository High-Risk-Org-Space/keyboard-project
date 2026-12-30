package com.kbime.android.ocr

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** OCR candidate shaping (Tesseract swap, decision 2026-12-30). */
class OcrCandidatesTest {

    @Test
    fun fullTextFirstThenLinesDeduped() {
        val candidates = OcrActivity.shapeCandidates(
            "你好 world\nsecond line\n\nsecond line\n"
        )
        assertEquals("你好 world\nsecond line\n\nsecond line", candidates[0])
        assertEquals(
            listOf("你好 world", "second line"),
            candidates.drop(1)
        )
    }

    @Test
    fun blankTextYieldsNoCandidates() {
        assertTrue(OcrActivity.shapeCandidates("  \n ").isEmpty())
        assertTrue(OcrActivity.shapeCandidates("").isEmpty())
    }
}
