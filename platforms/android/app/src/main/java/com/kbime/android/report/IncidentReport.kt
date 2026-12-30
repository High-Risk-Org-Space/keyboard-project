package com.kbime.android.report

import android.content.Context
import java.net.HttpURLConnection
import java.net.URL

/**
 * User-configured incident-report destination.
 *
 * The repository and its build artifacts are public, so the endpoint,
 * route and client key are never baked into the app: the user enters them
 * after install (Stats tab → Report settings) and they live only in
 * app-private preferences (`allowBackup=false`). Reports are
 * user-initiated, plus automatic crash/unexpected-state reports
 * carrying tap types only (see TapRing.kt; user decision
 * 2026-12-14). Unconfigured means nothing is sent.
 */
data class ReportSettings(
    val endpoint: String = "",
    val route: String = "",
    val clientKey: String = ""
) {
    val isConfigured: Boolean
        get() = endpoint.isNotBlank() && route.isNotBlank() && clientKey.isNotBlank()

    /** Full POST URL, or null unless the endpoint is a valid https URL. */
    fun reportUrl(): String? {
        val base = endpoint.trim().trimEnd('/')
        if (!base.startsWith("https://")) return null
        val path = route.trim().trim('/')
        if (path.isEmpty() || path.any { it.isWhitespace() }) return null
        return "$base/$path"
    }

    companion object {
        /** Private SharedPreferences file for the report destination. */
        internal const val PREFS_NAME = "kb_report"
        private const val KEY_ENDPOINT = "endpoint"
        private const val KEY_ROUTE = "route"
        private const val KEY_CLIENT_KEY = "client_key"

        fun load(context: Context): ReportSettings {
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            return ReportSettings(
                endpoint = prefs.getString(KEY_ENDPOINT, "") ?: "",
                route = prefs.getString(KEY_ROUTE, "") ?: "",
                clientKey = prefs.getString(KEY_CLIENT_KEY, "") ?: ""
            )
        }

        fun save(context: Context, settings: ReportSettings) {
            context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
                .putString(KEY_ENDPOINT, settings.endpoint.trim())
                .putString(KEY_ROUTE, settings.route.trim())
                .putString(KEY_CLIENT_KEY, settings.clientKey.trim())
                .apply()
        }
    }
}

object IncidentReportSender {
    /**
     * POST one already-scrubbed bundle. Blocking; call off the main
     * thread. Returns true only on the inbox's 204 acceptance. Every
     * failure is indistinguishable to the caller by design (the inbox
     * deliberately reveals nothing), and nothing about the destination
     * is logged.
     */
    fun send(settings: ReportSettings, bundleJson: String): Boolean {
        val url = settings.reportUrl() ?: return false
        if (settings.clientKey.isBlank()) return false
        var conn: HttpURLConnection? = null
        return try {
            conn = (URL(url).openConnection() as HttpURLConnection).apply {
                requestMethod = "POST"
                connectTimeout = 5_000
                readTimeout = 5_000
                doOutput = true
                setRequestProperty("Content-Type", "application/json")
                setRequestProperty("x-client-key", settings.clientKey.trim())
            }
            conn.outputStream.use { it.write(bundleJson.toByteArray(Charsets.UTF_8)) }
            conn.responseCode == 204
        } catch (_: Exception) {
            false
        } finally {
            conn?.disconnect()
        }
    }
}
