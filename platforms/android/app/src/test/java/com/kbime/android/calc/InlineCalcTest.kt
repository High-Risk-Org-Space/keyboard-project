package com.kbime.android.calc

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class InlineCalcTest {

    @Test
    fun evaluatesWithPrecedenceAndParens() {
        assertEquals(14.0, InlineCalc.evaluate("2+3*4")!!, 1e-9)
        assertEquals(20.0, InlineCalc.evaluate("(2+3)*4")!!, 1e-9)
        assertEquals(2.5, InlineCalc.evaluate("10/4")!!, 1e-9)
        assertEquals(1.0, InlineCalc.evaluate("10%3")!!, 1e-9)
        assertEquals(-5.0, InlineCalc.evaluate("-(2+3)")!!, 1e-9)
        assertEquals(1200.0, InlineCalc.evaluate("1,200")!!, 1e-9)
    }

    @Test
    fun rejectsGarbageAndDivZero() {
        assertNull(InlineCalc.evaluate("1/0"))
        assertNull(InlineCalc.evaluate("2+"))
        assertNull(InlineCalc.evaluate("(2+3"))
        assertNull(InlineCalc.evaluate("2++"))
        assertNull(InlineCalc.evaluate("abc"))
        assertNull(InlineCalc.evaluate(""))
    }

    @Test
    fun candidateFromTextBeforeCursor() {
        assertEquals("12+3" to "= 15", InlineCalc.candidateFor("total 12+3"))
        assertEquals("12+3" to "= 15", InlineCalc.candidateFor("12+3="))
        assertEquals("1,200/3" to "= 400", InlineCalc.candidateFor("pay 1,200/3"))
        // No operator / plain number / date fragment: no candidate.
        assertNull(InlineCalc.candidateFor("hello"))
        assertNull(InlineCalc.candidateFor("room 101"))
        assertNull(InlineCalc.candidateFor("-5"))
    }

    @Test
    fun formatsResults() {
        assertEquals("15", InlineCalc.format(15.0))
        assertEquals("2.5", InlineCalc.format(2.5))
        assertEquals("0.3333333333", InlineCalc.format(1.0 / 3.0))
    }
}
