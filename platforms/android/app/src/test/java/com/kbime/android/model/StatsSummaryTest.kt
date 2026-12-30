package com.kbime.android.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class StatsSummaryTest {

    private val json = """
        {"generatedDay":20005,"windows":[
          {"label":"today","windowDays":1,"daysWithData":1,"day":20005,
           "commitsZh":100,"commitsEn":20,"commitsByScheme":[90,10,0,0],
           "commitsBySource":[80,10,0,5,0,5],"rankBuckets":[70,15,10,3,1,1],
           "compositionsStarted":110,"compositionsCancelled":11,"rawCommits":5,
           "backspacesInComposition":12,"externalBackspaces":12,"pagingEvents":8,
           "compositionLenBuckets":[0,0,0,0,0],"commitLenBuckets":[0,0,0,0,0],
           "fuzzyCommits":25},
          {"label":"last7","windowDays":7,"daysWithData":3,"day":20005,
           "commitsZh":0,"commitsEn":0,"commitsByScheme":[0,0,0,0],
           "commitsBySource":[0,0,0,0,0,0],"rankBuckets":[0,0,0,0,0,0],
           "compositionsStarted":0,"compositionsCancelled":0,"rawCommits":0,
           "backspacesInComposition":0,"externalBackspaces":0,"pagingEvents":0,
           "compositionLenBuckets":[0,0,0,0,0],"commitLenBuckets":[0,0,0,0,0],
           "fuzzyCommits":0}
        ]}
    """.trimIndent()

    @Test
    fun parsesWindowsAndDerivesRates() {
        val windows = StatsSummaryParser.parse(json)
        assertEquals(2, windows.size)
        val today = windows[0]
        assertEquals("Today", today.title)
        assertEquals(0.70, today.top1Rate!!, 1e-9)
        assertEquals(20.0, today.correctionsPer100!!, 1e-9) // 24 / 120 commits
        assertEquals(0.10, today.cancelRate!!, 1e-9)
        assertEquals(0.05, today.rawRate!!, 1e-9)
        assertEquals(8.0, today.pagingPer100!!, 1e-9)
        assertEquals(0.25, today.fuzzyShare!!, 1e-9)
        val rows = today.rows().toMap()
        assertEquals("70.0%", rows["Top-1 selection rate"])
        assertEquals("70/15/10/3/1/1", rows["Candidate ranks 0/1/2/3/4/5+"])
    }

    @Test
    fun emptyWindowHasNoRates() {
        val week = StatsSummaryParser.parse(json)[1]
        assertNull(week.top1Rate)
        assertNull(week.correctionsPer100)
        assertTrue(week.rows().any { it.second == "—" })
    }

    @Test
    fun malformedJsonYieldsEmpty() {
        assertTrue(StatsSummaryParser.parse("").isEmpty())
        assertTrue(StatsSummaryParser.parse("not json").isEmpty())
        assertTrue(StatsSummaryParser.parse("{}").isEmpty())
    }
}
