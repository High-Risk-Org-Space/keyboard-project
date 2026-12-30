package com.kbime.android.autocorrect

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class EnglishAutocorrectTest {

    @Test
    fun fixesCommonTypos() {
        assertEquals("the", EnglishAutocorrect.correct("teh"))
        assertEquals("receive", EnglishAutocorrect.correct("recieve"))
        assertEquals("separate", EnglishAutocorrect.correct("seperate"))
        assertEquals("definitely", EnglishAutocorrect.correct("definately"))
        assertEquals("tomorrow", EnglishAutocorrect.correct("tomorow"))
        assertEquals("because", EnglishAutocorrect.correct("becuase"))
        assertEquals("address", EnglishAutocorrect.correct("adress"))
        assertEquals("government", EnglishAutocorrect.correct("goverment"))
    }

    @Test
    fun fixesContractionsAndI() {
        assertEquals("don't", EnglishAutocorrect.correct("dont"))
        assertEquals("can't", EnglishAutocorrect.correct("cant"))
        assertEquals("I'm", EnglishAutocorrect.correct("im"))
        assertEquals("I", EnglishAutocorrect.correct("i"))
    }

    @Test
    fun preservesCapitalization() {
        assertEquals("The", EnglishAutocorrect.correct("Teh"))
        assertEquals("Don't", EnglishAutocorrect.correct("Dont"))
    }

    @Test
    fun leavesKnownWordsAlone() {
        assertNull(EnglishAutocorrect.correct("the"))
        assertNull(EnglishAutocorrect.correct("keyboard"))
        assertNull(EnglishAutocorrect.correct("settings"))
        assertNull(EnglishAutocorrect.correct("hello"))
    }

    @Test
    fun leavesAcronymsIdentifiersAndNumbersAlone() {
        assertNull(EnglishAutocorrect.correct("NASA"))
        assertNull(EnglishAutocorrect.correct("OK"))
        assertNull(EnglishAutocorrect.correct("kbCore"))
        assertNull(EnglishAutocorrect.correct("abc123"))
        assertNull(EnglishAutocorrect.correct("x"))
        assertNull(EnglishAutocorrect.correct(""))
    }

    @Test
    fun unknownGibberishStays() {
        assertNull(EnglishAutocorrect.correct("xqzwkj"))
        assertNull(EnglishAutocorrect.correct("asdfgh"))
    }

    @Test
    fun adjacencyBiasPrefersNeighbourKeyFix() {
        // Last tap 'd' is a neighbour of 'e': the fat-finger fix "were"
        // wins over the more frequent "word" for "werd".
        assertEquals("word", EnglishAutocorrect.correct("werd"))
        assertEquals("were", EnglishAutocorrect.correct("werd", EnglishAutocorrect.neighborsOf('d')))
        assertTrue(EnglishAutocorrect.neighborsOf('g').containsAll(setOf('f', 'h')))
        assertEquals("the", EnglishAutocorrect.correct("teh", EnglishAutocorrect.neighborsOf('h')))
    }

    @Test
    fun shouldCapitalizeAfterSentenceEnd() {
        assertTrue(EnglishAutocorrect.shouldCapitalize(null))
        assertTrue(EnglishAutocorrect.shouldCapitalize(""))
        assertTrue(EnglishAutocorrect.shouldCapitalize("Hello. "))
        assertTrue(EnglishAutocorrect.shouldCapitalize("Really? "))
        assertTrue(EnglishAutocorrect.shouldCapitalize("line one\n"))
        assertFalse(EnglishAutocorrect.shouldCapitalize("hello "))
        assertFalse(EnglishAutocorrect.shouldCapitalize("hello"))
        assertFalse(EnglishAutocorrect.shouldCapitalize("e.g."))
    }

    @Test
    fun doubleSpacePeriodOnlyAfterWordPlusOneSpace() {
        assertTrue(EnglishAutocorrect.shouldDoubleSpacePeriod("hello "))
        assertFalse(EnglishAutocorrect.shouldDoubleSpacePeriod("hello"))
        assertFalse(EnglishAutocorrect.shouldDoubleSpacePeriod("hello  "))
        assertFalse(EnglishAutocorrect.shouldDoubleSpacePeriod("hello. "))
        assertFalse(EnglishAutocorrect.shouldDoubleSpacePeriod(""))
        assertFalse(EnglishAutocorrect.shouldDoubleSpacePeriod(null))
        // Unexpected-tap edges: lone space, double space at start,
        // Chinese char + space, emoji + space — none may trigger
        // (or crash) the period replacement.
        assertFalse(EnglishAutocorrect.shouldDoubleSpacePeriod(" "))
        assertFalse(EnglishAutocorrect.shouldDoubleSpacePeriod("  "))
        assertTrue(EnglishAutocorrect.shouldDoubleSpacePeriod("a "))
        assertFalse(EnglishAutocorrect.shouldDoubleSpacePeriod("hello\t "))
        assertFalse(EnglishAutocorrect.shouldDoubleSpacePeriod("hello\n "))
    }

    @Test
    fun fillSuggestionsPadsSingletonCompleteWords() {
        // Complete word, no longer completions: neighbours pad it out.
        val hello = EnglishAutocorrect.fillSuggestions("hello", listOf("hello"))
        assertEquals("hello", hello.first())
        assertTrue(hello.size >= 4)
        assertTrue(hello.contains("hell"))

        val the = EnglishAutocorrect.fillSuggestions("the", listOf("the"))
        assertTrue(the.size >= 4)

        // No neighbours: word forms + prefix kin, no junk forms.
        val today = EnglishAutocorrect.fillSuggestions("today", listOf("today"))
        assertTrue(today.size >= 3)
        assertTrue(today.contains("todays"))
        assertFalse(today.contains("todayed"))

        val keyboard = EnglishAutocorrect.fillSuggestions(
            "keyboard", listOf("keyboard")
        )
        assertTrue(keyboard.size >= 4)
        assertTrue(keyboard.contains("keyboards"))
    }

    @Test
    fun fillSuggestionsUsesDropLastCompletionsAndCaps() {
        val filled = EnglishAutocorrect.fillSuggestions(
            "hello",
            listOf("hello"),
            extraCompletions = listOf("hell", "helicopter", "zebra")
        )
        // "zebra" does not share the prefix and is dropped.
        assertFalse(filled.contains("zebra"))
        assertTrue(filled.contains("hell"))
        assertTrue(filled.size <= 10)
        // Already-plenty lists pass through (deduped, capped).
        val plenty = EnglishAutocorrect.fillSuggestions(
            "hel", listOf("hel", "hello", "help", "held", "hello")
        )
        assertEquals(listOf("hel", "hello", "help", "held"), plenty)
    }

    @Test
    fun neighboursAndWordForms() {
        assertTrue(EnglishAutocorrect.neighbours("hello").contains("hell"))
        assertEquals(listOf("todays", "today's"), EnglishAutocorrect.wordForms("today"))
        assertEquals(
            listOf("studies", "studied", "studying"),
            EnglishAutocorrect.wordForms("study")
        )
    }
}
