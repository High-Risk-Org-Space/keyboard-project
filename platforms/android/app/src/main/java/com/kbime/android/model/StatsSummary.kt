package com.kbime.android.model

import org.json.JSONObject
import java.util.Locale

/**
 * One aggregated window (today / last 7 / last 30 / retained) of the local
 * daily counters, as produced by kb-core `stats_summary_json`.
 *
 * Counters only: no words, readings, app names, or sub-day timestamps ever
 * reach this type. Derived rates are computed here so the stats screen and
 * its unit tests share exactly one definition of each metric.
 */
data class StatsWindow(
    val label: String,
    val windowDays: Int,
    val daysWithData: Int,
    val commitsZh: Long,
    val commitsEn: Long,
    /** quanpin, microsoft, xiaohe, natural */
    val commitsByScheme: List<Long>,
    /** dictionary, user history, english inline, raw ascii, emoji, snippet */
    val commitsBySource: List<Long>,
    /** selected candidate rank buckets: 0, 1, 2, 3, 4, 5+ */
    val rankBuckets: List<Long>,
    val compositionsStarted: Long,
    val compositionsCancelled: Long,
    val rawCommits: Long,
    val backspacesInComposition: Long,
    val externalBackspaces: Long,
    val pagingEvents: Long,
    val fuzzyCommits: Long
) {
    val rankedSelections: Long get() = rankBuckets.sum()

    /** Share of ranked selections that took the first candidate; null if none. */
    val top1Rate: Double?
        get() = if (rankedSelections == 0L) null
        else rankBuckets.getOrElse(0) { 0L }.toDouble() / rankedSelections

    /** Backspaces (in-composition + host-reported) per 100 commits. */
    val correctionsPer100: Double?
        get() {
            val commits = commitsZh + commitsEn
            if (commits == 0L) return null
            return (backspacesInComposition + externalBackspaces).toDouble() * 100.0 / commits
        }

    /** Share of started compositions cancelled without committing. */
    val cancelRate: Double?
        get() = if (compositionsStarted == 0L) null
        else compositionsCancelled.toDouble() / compositionsStarted

    /** Share of ZH commits that were raw ASCII (dictionary-miss signal). */
    val rawRate: Double?
        get() = if (commitsZh == 0L) null else rawCommits.toDouble() / commitsZh

    /** Candidate paging events per 100 ZH commits. */
    val pagingPer100: Double?
        get() = if (commitsZh == 0L) null else pagingEvents.toDouble() * 100.0 / commitsZh

    /** Share of ZH commits made with a fuzzy-Pinyin rule enabled. */
    val fuzzyShare: Double?
        get() = if (commitsZh == 0L) null else fuzzyCommits.toDouble() / commitsZh

    val title: String
        get() = when (label) {
            "today" -> "Today"
            "last7" -> "Last 7 days"
            "last30" -> "Last 30 days"
            "retained" -> "Retained (90 days)"
            else -> label
        }

    /** Label/value rows for the stats screen, in display order. */
    fun rows(): List<Pair<String, String>> = listOf(
        "Commits (ZH / EN)" to "$commitsZh / $commitsEn",
        "Top-1 selection rate" to pct(top1Rate),
        "Candidate ranks 0/1/2/3/4/5+" to rankBuckets.joinToString("/"),
        "Corrections per 100 commits" to per100(correctionsPer100),
        "Cancelled compositions" to pct(cancelRate),
        "Raw ASCII commits" to pct(rawRate),
        "Paging per 100 ZH commits" to per100(pagingPer100),
        "Fuzzy-Pinyin share" to pct(fuzzyShare),
        "Scheme 全拼/微软/小鹤/自然" to commitsByScheme.joinToString("/"),
        "Source dict/history/snippet" to listOf(
            commitsBySource.getOrElse(0) { 0L },
            commitsBySource.getOrElse(1) { 0L },
            commitsBySource.getOrElse(5) { 0L }
        ).joinToString("/")
    )

    private fun pct(v: Double?): String =
        if (v == null) "—" else String.format(Locale.US, "%.1f%%", v * 100.0)

    private fun per100(v: Double?): String =
        if (v == null) "—" else String.format(Locale.US, "%.1f", v)
}

object StatsSummaryParser {
    /** Parse kb-core summary JSON; malformed input yields an empty list. */
    fun parse(json: String): List<StatsWindow> {
        if (json.isBlank()) return emptyList()
        return try {
            val windows = JSONObject(json).optJSONArray("windows") ?: return emptyList()
            (0 until windows.length()).map { i ->
                val w = windows.getJSONObject(i)
                StatsWindow(
                    label = w.optString("label"),
                    windowDays = w.optInt("windowDays"),
                    daysWithData = w.optInt("daysWithData"),
                    commitsZh = w.optLong("commitsZh"),
                    commitsEn = w.optLong("commitsEn"),
                    commitsByScheme = w.longList("commitsByScheme"),
                    commitsBySource = w.longList("commitsBySource"),
                    rankBuckets = w.longList("rankBuckets"),
                    compositionsStarted = w.optLong("compositionsStarted"),
                    compositionsCancelled = w.optLong("compositionsCancelled"),
                    rawCommits = w.optLong("rawCommits"),
                    backspacesInComposition = w.optLong("backspacesInComposition"),
                    externalBackspaces = w.optLong("externalBackspaces"),
                    pagingEvents = w.optLong("pagingEvents"),
                    fuzzyCommits = w.optLong("fuzzyCommits")
                )
            }
        } catch (_: Exception) {
            emptyList()
        }
    }

    private fun JSONObject.longList(key: String): List<Long> {
        val arr = optJSONArray(key) ?: return emptyList()
        return (0 until arr.length()).map { arr.optLong(it) }
    }
}
