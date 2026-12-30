package com.kbime.android.settings

import android.content.Context
import java.io.InputStream

/**
 * Loads the bundled third-party notices (`assets/THIRD-PARTY-NOTICES.txt`,
 * installed by scripts/package-android.sh) for the Settings licences page.
 * A missing or unreadable asset yields [FALLBACK] instead of crashing:
 * builds packaged without the dictionary step may not carry the file, and
 * the release zip still ships the same texts alongside the APK.
 */
object LicencesText {

    const val ASSET_NAME = "THIRD-PARTY-NOTICES.txt"

    const val FALLBACK =
        "Third-party licence notices are not bundled in this build.\n\n" +
            "The full notices ship with the release package " +
            "(THIRD-PARTY-NOTICES.txt and GPL-3.0.txt in the release zip) " +
            "and in the project repository."

    fun load(context: Context): String =
        load { context.assets.open(ASSET_NAME) }

    /** Visible for tests: [open] supplies the asset stream. */
    fun load(open: () -> InputStream): String = try {
        open().bufferedReader(Charsets.UTF_8).use { it.readText() }
            .takeIf { it.isNotBlank() } ?: FALLBACK
    } catch (e: Exception) {
        FALLBACK
    }
}
