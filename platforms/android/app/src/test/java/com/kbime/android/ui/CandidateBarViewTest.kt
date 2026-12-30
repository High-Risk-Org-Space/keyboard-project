package com.kbime.android.ui

import android.view.View
import androidx.test.core.app.ApplicationProvider
import com.kbime.android.fakes.allTexts
import com.kbime.android.fakes.findByDescription
import com.kbime.android.fakes.findText
import com.kbime.android.fakes.walk
import com.kbime.android.model.CandidateItem
import com.kbime.android.model.InputMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Simulated interactions with [CandidateBarView] (Robolectric). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CandidateBarViewTest {

    private lateinit var bar: CandidateBarView
    private val events = mutableListOf<String>()

    @Before
    fun setUp() {
        bar = CandidateBarView(ApplicationProvider.getApplicationContext())
        bar.listener = object : CandidateBarView.Listener {
            override fun onCandidateClick(index: Int) {
                events += "candidate:$index"
            }
            override fun onExpandCandidates() { events += "expand" }
            override fun onToggleDrawer() { events += "drawer" }
            override fun onToggleMode() { events += "mode" }
            override fun onOpenClipboard() { events += "clipboard" }
            override fun onOpenSettings() { events += "settings" }
            override fun onSwipeOpenClipboard() { events += "swipeClipboard" }
            override fun onSwipeOpenSnippets() { events += "swipeSnippets" }
            override fun onToolbarAction(action: ToolbarAction) {
                events += "toolbar:$action"
            }
            override fun onToolbarMore() { events += "toolbarMore" }
        }
        bar.measure(
            View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.AT_MOST)
        )
        bar.layout(0, 0, bar.measuredWidth, bar.measuredHeight)
    }

    private fun candidates(vararg texts: String): List<CandidateItem> =
        texts.map { CandidateItem(it, "", null, 1.0, 0) }

    @Test
    fun idleShowsToolbarBadgeAndGear() {
        bar.update(InputMode.ZH, null, emptyList(), -1)
        assertNotNull(bar.findByDescription("Clipboard"))
        // Default Quick Action Bar: Clip Snip OCR Auto 1-Hand + More.
        assertNotNull(bar.findByDescription("Snip"))
        assertNotNull(bar.findByDescription("OCR"))
        assertNotNull(bar.findByDescription("Auto"))
        assertNotNull(bar.findByDescription("1-Hand"))
        assertNotNull(bar.findByDescription("More actions"))
        assertNotNull(bar.findByDescription("Switch Chinese/English"))
        assertNotNull(bar.findByDescription("Keyboard settings"))
        // Toolbar buttons are actually visible when idle.
        assertEquals(
            View.VISIBLE,
            bar.findByDescription("Clipboard")!!.visibility
        )
    }

    @Test
    fun candidatesReplaceToolbarButBadgeAndGearStay() {
        bar.update(InputMode.ZH, "ni", candidates("你", "呢", "尼"), 0)
        assertNotNull(bar.findText("你"))
        assertNotNull(bar.findText("呢"))
        assertNotNull(bar.findText("尼"))
        // Preedit line shows the composition.
        assertNotNull(bar.findText("ni"))
        // Badge + gear never hide, even mid-composition.
        assertEquals(
            View.VISIBLE,
            bar.findByDescription("Switch Chinese/English")!!.visibility
        )
        assertEquals(
            View.VISIBLE,
            bar.findByDescription("Keyboard settings")!!.visibility
        )
        // Expand button appears with candidates.
        assertNotNull(bar.findByDescription("Show all candidates"))
    }

    @Test
    fun candidateClickReportsGlobalIndex() {
        bar.update(
            InputMode.ZH, "ni",
            candidates("你", "呢", "尼", "泥", "逆"), 0
        )
        bar.findText("尼")!!.performClick()
        bar.findText("你")!!.performClick()
        assertEquals(listOf("candidate:2", "candidate:0"), events)
    }

    @Test
    fun toolbarAndBadgeClicksReportEvents() {
        bar.update(InputMode.ZH, null, emptyList(), -1)
        bar.findByDescription("Clipboard")!!.performClick()
        bar.findByDescription("More actions")!!.performClick()
        bar.findByDescription("Switch Chinese/English")!!.performClick()
        bar.findByDescription("Keyboard settings")!!.performClick()
        assertEquals(
            listOf("toolbar:CLIP", "toolbarMore", "mode", "settings"), events
        )
    }

    @Test
    fun expandClickReportsEvent() {
        bar.update(InputMode.ZH, "ni", candidates("你"), 0)
        bar.findByDescription("Show all candidates")!!.performClick()
        assertEquals(listOf("expand"), events)
    }

    @Test
    fun updateReplacesPreviousCandidates() {
        bar.update(InputMode.ZH, "ni", candidates("你", "呢"), 0)
        bar.update(InputMode.EN, null, candidates("hello", "help"), 0)
        assertNull(bar.findText("你"))
        assertNotNull(bar.findText("hello"))
        // Back to idle: candidates cleared, toolbar returns.
        bar.update(InputMode.EN, null, emptyList(), -1)
        assertNull(bar.findText("hello"))
        assertEquals(
            View.VISIBLE,
            bar.findByDescription("Clipboard")!!.visibility
        )
    }

    @Test
    fun predictionRowIsDescribedAsPredictions() {
        bar.update(
            InputMode.EN, null, candidates("the", "a"), -1,
            isPrediction = true
        )
        assertNotNull(bar.findByDescription("Next-word predictions"))
        bar.update(InputMode.ZH, "ni", candidates("你"), 0)
        assertNotNull(bar.findByDescription("Candidates"))
    }

    @Test
    fun emptyAndHugeCandidateListsDoNotCrash() {
        bar.update(InputMode.ZH, "", emptyList(), -1)
        val many = (1..60).map {
            CandidateItem("候选$it", "", null, 1.0, 0)
        }
        bar.update(InputMode.ZH, "houxuan", many, 59)
        assertTrue(bar.allTexts().contains("候选60"))
        bar.update(InputMode.ZH, null, emptyList(), 100)
        bar.walk().forEach { it.performClick() }
    }

    @Test
    fun nullListenerDoesNotCrash() {
        bar.listener = null
        bar.update(InputMode.ZH, "ni", candidates("你"), 0)
        bar.walk().forEach { it.performClick() }
        assertTrue(events.isEmpty())
    }

    @Test
    fun longCandidatesOverflowHiddenNotClipped() {
        // Narrow bar: length-based chips, first always shown, the
        // first chip that does not fully fit and all after it hide.
        // Many long candidates: under Robolectric paint metrics
        // measureText returns character count, so a few chips
        // would genuinely fit; eight long ones cannot.
        val words = listOf(
            "internationalisation", "international", "internalisation",
            "intercontinental", "interpretation", "interrogation",
            "intervention", "introduction"
        )
        bar.measure(
            View.MeasureSpec.makeMeasureSpec(240, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.AT_MOST)
        )
        bar.layout(0, 0, bar.measuredWidth, bar.measuredHeight)
        bar.update(
            InputMode.EN, null,
            candidates(*words.toTypedArray()), 0
        )
        bar.measure(
            View.MeasureSpec.makeMeasureSpec(240, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.AT_MOST)
        )
        bar.layout(0, 0, 239, bar.measuredHeight)
        org.robolectric.Shadows.shadowOf(
            android.os.Looper.getMainLooper()
        ).idle()
        assertEquals(
            View.VISIBLE,
            bar.findText("internationalisation")!!.visibility
        )
        val vis = words.map {
            bar.findText(it)!!.visibility == View.VISIBLE
        }
        assertTrue(vis.first())
        assertTrue(vis.zipWithNext().none { (a, b) -> !a && b })
        assertTrue("vis=$vis", vis.count { it } < vis.size)
    }
}
