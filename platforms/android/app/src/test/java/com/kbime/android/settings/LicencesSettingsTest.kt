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
        // Background load posts back to the UI thread; drain it. In CI
        // the packaging step installs the real notices asset before
        // tests, so the page renders actual notices; without packaging
        // it renders the fallback. Either proves the page wiring.
        var body: TextView? = null
        for (attempt in 0 until 100) {
            shadowOf(android.os.Looper.getMainLooper()).idle()
            body = listOf("Apache", "GPL", "licence", "License", "not bundled")
                .firstNotNullOfOrNull { findText(activity.window.decorView, it) }
                ?.takeIf { it.text.length > 100 }
            if (body != null) break
            Thread.sleep(20)
        }
        assertNotNull(
            "licences body rendered; visible texts: " +
                allTexts(activity.window.decorView).joinToString(" | ") {
                    it.take(60).replace("\n", " ")
                },
            body
        )
        assertTrue(body!!.text.length > 100)
    }

    private fun allTexts(root: View): List<String> {
        val out = mutableListOf<String>()
        if (root is TextView) root.text?.toString()?.let { out.add(it) }
        if (root is ViewGroup) {
            for (i in 0 until root.childCount) out.addAll(allTexts(root.getChildAt(i)))
        }
        return out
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
