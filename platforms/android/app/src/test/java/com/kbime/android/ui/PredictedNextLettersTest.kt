package com.kbime.android.ui

import com.kbime.android.model.CandidateItem
import com.kbime.android.model.InputMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PredictedNextLettersTest {

    private fun candidate(text: String, reading: String) =
        CandidateItem(text, reading, null, 0.0, 0)

    @Test
    fun chineseNextLettersFromCandidateReadings() {
        // Typed "jin": candidates jin tian / jin nian / jin ri predict
        // t, n, r as the next key, in candidate rank order.
        val predicted = PredictedNextLetters.fromCandidateReadings(
            "jin",
            listOf("jin tian", "jin nian", "jin ri", "jin tian")
        )
        assertEquals(listOf('t', 'n', 'r'), predicted.toList())
    }

    @Test
    fun chinesePartialSyllableAndAbbreviatedInput() {
        assertEquals(
            setOf('i'),
            PredictedNextLetters.fromCandidateReadings("jint", listOf("jin tian"))
        )
        // Abbreviated initials "jt" for jin tian: next spells tian.
        assertEquals(
            setOf('i'),
            PredictedNextLetters.fromCandidateReadings("jt", listOf("jin tian"))
        )
        // Tone marks / digits in readings are normalized away.
        assertEquals(
            setOf('t'),
            PredictedNextLetters.fromCandidateReadings("jin", listOf("jīn tiān"))
        )
    }

    @Test
    fun englishNextLettersFromCompletions() {
        val predicted = PredictedNextLetters.fromEnglishSuggestions(
            "hel",
            listOf("hel", "hello", "help", "held", "helicopter")
        )
        assertEquals(listOf('l', 'p', 'd', 'i'), predicted.toList())
    }

    @Test
    fun forStateRoutesByModeAndClearsWhenIdle() {
        assertTrue(
            PredictedNextLetters.forState(
                InputMode.ZH, null, emptyList(), emptyList()
            ).isEmpty()
        )
        assertEquals(
            setOf('t'),
            PredictedNextLetters.forState(
                InputMode.ZH, "jin",
                listOf(candidate("今天", "jin tian")), emptyList()
            )
        )
        assertEquals(
            setOf('l'),
            PredictedNextLetters.forState(
                InputMode.EN, null, emptyList(), listOf("hel", "hello")
            )
        )
    }

    @Test
    fun pinyinFallbackGivesValidContinuations() {
        // "zh" continues with a/e/i/o/u (zha zhe zhi zhou zhu).
        val afterZh = PredictedNextLetters.pinyinFallback("zh")
        assertTrue(afterZh.containsAll(setOf('a', 'e', 'i', 'o', 'u')))
        // "j" only continues i/u (ji, ju, jia, ...).
        val afterJ = PredictedNextLetters.pinyinFallback("j")
        assertTrue(afterJ.isNotEmpty())
        assertTrue(afterJ.all { it == 'i' || it == 'u' })
        assertTrue(PredictedNextLetters.pinyinFallback("").isEmpty())
    }
}
