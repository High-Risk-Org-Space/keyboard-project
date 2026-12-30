package com.kbime.android.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CandidateDropdownLayoutTest {

    @Test
    fun singleCharChinesePacksFivePerRow() {
        val rows = CandidateDropdownLayout.rows(List(12) { "今" })
        assertEquals(listOf(5, 5, 2), rows.map { it.size })
        assertEquals((0 until 12).toList(), rows.flatten())
    }

    @Test
    fun twoCharChinesePacksFourPerRow() {
        val rows = CandidateDropdownLayout.rows(List(12) { "今天" })
        assertEquals(listOf(4, 4, 4), rows.map { it.size })
    }

    @Test
    fun longEnglishWordsTakeMoreRoom() {
        val rows = CandidateDropdownLayout.rows(
            listOf("the", "of", "and", "tomorrow", "hello", "keyboard")
        )
        assertEquals(listOf(listOf(0, 1, 2, 3), listOf(4, 5)), rows)
    }

    @Test
    fun veryLongItemGetsOwnRow() {
        val rows = CandidateDropdownLayout.rows(
            listOf("a-very-long-phrase-here", "今", "天")
        )
        assertEquals(listOf(0), rows[0])
        assertEquals(listOf(1, 2), rows[1])
    }

    @Test
    fun emptyAndDisplayWidth() {
        assertTrue(CandidateDropdownLayout.rows(emptyList()).isEmpty())
        assertEquals(4, CandidateDropdownLayout.displayWidth("今天"))
        assertEquals(3, CandidateDropdownLayout.displayWidth("the"))
        assertEquals(6, CandidateDropdownLayout.itemCost("今"))
        assertEquals(8, CandidateDropdownLayout.itemCost("今天"))
    }
}
