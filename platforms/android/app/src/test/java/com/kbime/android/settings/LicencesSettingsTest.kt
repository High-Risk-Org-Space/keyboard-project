package com.kbime.android.settings

import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.ByteArrayInputStream
import java.io.FileNotFoundException

/**
 * Settings -> Open-source licences: entry exists on the main page,
 * opens a page rendering the bundled notices, and a missing asset
 * shows fallback text instead of crashing. The notices asset is
 * installed at packaging time (scripts/package-android.sh), so it is
 * absent under Robolectric and the UI test exercises the fallback
 * path; content rendering is proven through the injected-stream
 * loader tests.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class LicencesSettingsTest {

    @Test
    fun loaderReturnsNoticesContent() {
        val sample = "THIRD-PARTY NOTICES\nApache License\nVersion 2.0"
        val text = LicencesText.load {
            ByteArrayInputStream(sample.toByteArray(Charsets.UTF_8))
        }
        assertEquals(sample, text)
    }

    @Test
    fun loaderFallsBackWhenAssetMissing() {
        val text = LicencesText.load { throw FileNotFoundException("no asset") }
        assertEquals(LicencesText.FALLBACK, text)
    }

    @Test
    fun loaderFallsBackWhenAssetBlank() {
        val text = LicencesText.load {
            ByteArrayInputStream("  \n".toByteArray(Charsets.UTF_8))
        }
        assertEquals(LicencesText.FALLBACK, text)
    }

    @Test
    fun settingsEntryOpensLicencesPage() {
        val activity = Robolectric.buildActivity(SettingsActivity::class.java)
            .create().start().resume().get()
        val entry = findText(activity.window.decorView, "Open-source licences")
        assertNotNull("licences entry on main settings page", entry)
        entry!!.performClick()
        // Background load posts back to the UI thread; drain it.
        repeat(50) {
            shadowOf(android.os.Looper.getMainLooper()).idle()
            if (findText(activity.window.decorView, "not bundled") != null) {
                return
            }
            Thread.sleep(20)
        }
        val fallback = findText(activity.window.decorView, "not bundled")
        assertNotNull("fallback text rendered when asset missing", fallback)
        assertTrue(fallback!!.text.contains("THIRD-PARTY-NOTICES.txt"))
    }

    private fun findText(root: View, needle: String): TextView? {
        if (root is TextView && root.text?.contains(needle) == true) return root
        if (root is ViewGroup) {
            for (i in 0 until root.childCount) {
                findText(root.getChildAt(i), needle)?.let { return it }
            }
        }
        return null
    }
}
