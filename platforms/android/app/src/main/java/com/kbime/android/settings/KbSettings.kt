package com.kbime.android.settings

import android.content.Context
import android.content.SharedPreferences
import com.kbime.android.KbInputMethodService
import com.kbime.android.engine.RerankPreference

/**
 * User settings for the Android host, persisted in the IME's private
 * SharedPreferences. Written by [SettingsActivity], read by the service on
 * create and on every input-view start, so changes apply the next time the
 * keyboard opens (height/fuzzy/scheme/page-size/stats apply live then).
 *
 * Nothing here leaves the device.
 */
data class KbSettings(
    /** Keyboard height as a percentage of the 200dp base (90..140). */
    val heightPercent: Int = DEFAULT_HEIGHT_PERCENT,
    val autocorrect: Boolean = true,
    val autoCapitalize: Boolean = true,
    val doubleSpacePeriod: Boolean = true,
    val statsEnabled: Boolean = true,
    /**
     * Typing scheme id: 0 full pinyin, 1 Microsoft, 2 Xiaohe,
     * 3 Natural Code. Microsoft shuangpin is the default for fresh
     * installs (2026-12-29 spec); a stored choice is preserved.
     */
    val pinyinScheme: Int = 1,
    /** Candidates per page, 3..9. */
    val pageSize: Int = DEFAULT_PAGE_SIZE,
    /** Dedicated 1-0 number row above QWERTY (Gboard-style). */
    val showNumberRow: Boolean = true,
    /** Unpinned clipboard history auto-clears after 1 hour (spec §1). */
    val clipboardAutoClear: Boolean = true,
    /**
     * Allow the system speech recognizer when no on-device
     * recognizer exists. Default off: the system recognizer may
     * send audio to its provider; on-device is always preferred.
     */
    val allowSystemVoiceRecognizer: Boolean = false,
    /** Quick Action Bar slots, comma-separated ToolbarAction names. */
    val toolbarSlots: String = "", 
    val fuzzy: FuzzySettings = FuzzySettings()
) {
    fun clamped(): KbSettings = copy(
        heightPercent = heightPercent.coerceIn(MIN_HEIGHT_PERCENT, MAX_HEIGHT_PERCENT),
        pinyinScheme = pinyinScheme.coerceIn(0, 3),
        pageSize = pageSize.coerceIn(3, 9)
    )

    companion object {
        /** Four ~50dp key rows at 100% (see KeyboardTheme.BASE_HEIGHT_DP). */
        const val BASE_HEIGHT_DP = 200f
        const val MIN_HEIGHT_PERCENT = 90
        const val MAX_HEIGHT_PERCENT = 140

        /**
         * 200dp at 100%; with the number row the keyboard is ~236dp
         * and ~282dp including the candidate/toolbar row.
         */
        const val DEFAULT_HEIGHT_PERCENT = 100

        /** Candidates shown before paging/scrolling (setting range 3..9). */
        const val DEFAULT_PAGE_SIZE = 6

        fun load(context: Context): KbSettings {
            val prefs = context.getSharedPreferences(
                KbInputMethodService.PREFS_NAME, Context.MODE_PRIVATE
            )
            return fromPrefs(prefs)
        }

        fun fromPrefs(prefs: SharedPreferences): KbSettings = KbSettings(
            heightPercent = prefs.getInt(KEY_HEIGHT, DEFAULT_HEIGHT_PERCENT),
            autocorrect = prefs.getBoolean(KEY_AUTOCORRECT, true),
            autoCapitalize = prefs.getBoolean(KEY_AUTO_CAP, true),
            doubleSpacePeriod = prefs.getBoolean(KEY_DOUBLE_SPACE, true),
            statsEnabled = prefs.getBoolean(KEY_STATS, true),
            pinyinScheme = prefs.getInt(KEY_SCHEME, 1),
            pageSize = prefs.getInt(KEY_PAGE_SIZE, DEFAULT_PAGE_SIZE),
            showNumberRow = prefs.getBoolean(KEY_NUMBER_ROW, true),
            clipboardAutoClear = prefs.getBoolean(KEY_CLIPBOARD_AUTOCLEAR, true),
            allowSystemVoiceRecognizer = prefs.getBoolean(
                KEY_ALLOW_SYSTEM_VOICE, false
            ),
            toolbarSlots = prefs.getString(KEY_TOOLBAR_SLOTS, "") ?: "",
            fuzzy = FuzzySettings.fromPrefs(prefs)
        ).clamped()

        fun save(context: Context, settings: KbSettings) {
            val prefs = context.getSharedPreferences(
                KbInputMethodService.PREFS_NAME, Context.MODE_PRIVATE
            )
            save(prefs, settings)
        }

        fun save(prefs: SharedPreferences, settings: KbSettings) {
            val s = settings.clamped()
            val editor = prefs.edit()
            editor
                .putInt(KEY_HEIGHT, s.heightPercent)
                .putBoolean(KEY_AUTOCORRECT, s.autocorrect)
                .putBoolean(KEY_AUTO_CAP, s.autoCapitalize)
                .putBoolean(KEY_DOUBLE_SPACE, s.doubleSpacePeriod)
                .putBoolean(KEY_STATS, s.statsEnabled)
                .putInt(KEY_SCHEME, s.pinyinScheme)
                .putInt(KEY_PAGE_SIZE, s.pageSize)
                .putBoolean(KEY_NUMBER_ROW, s.showNumberRow)
                .putBoolean(KEY_CLIPBOARD_AUTOCLEAR, s.clipboardAutoClear)
                .putBoolean(
                    KEY_ALLOW_SYSTEM_VOICE, s.allowSystemVoiceRecognizer
                )
                .putString(KEY_TOOLBAR_SLOTS, s.toolbarSlots)
            s.fuzzy.writeTo(editor)
            editor.apply()
        }

        const val KEY_HEIGHT = "keyboard_height_percent"
        const val KEY_AUTOCORRECT = "autocorrect_en"
        const val KEY_AUTO_CAP = "auto_capitalize"
        const val KEY_DOUBLE_SPACE = "double_space_period"
        const val KEY_STATS = "stats_enabled"
        const val KEY_SCHEME = "pinyin_scheme"
        const val KEY_PAGE_SIZE = "candidate_page_size"
        const val KEY_NUMBER_ROW = "show_number_row"
        const val KEY_CLIPBOARD_AUTOCLEAR = "clipboard_auto_clear_1h"
        const val KEY_TOOLBAR_SLOTS = "toolbar_slots"
        const val KEY_ALLOW_SYSTEM_VOICE = "allow_system_voice_recognizer"
    }
}

/** The 11 fuzzy-pinyin pairs the engine supports; all off by default. */
data class FuzzySettings(
    val zhZ: Boolean = false,
    val chC: Boolean = false,
    val shS: Boolean = false,
    val nL: Boolean = false,
    val fH: Boolean = false,
    val inIng: Boolean = false,
    val enEng: Boolean = false,
    val anAng: Boolean = false,
    val rL: Boolean = false,
    val ianIang: Boolean = false,
    val uanUang: Boolean = false
) {
    fun writeTo(editor: SharedPreferences.Editor) {
        editor
            .putBoolean("fuzzy_zh_z", zhZ)
            .putBoolean("fuzzy_ch_c", chC)
            .putBoolean("fuzzy_sh_s", shS)
            .putBoolean("fuzzy_n_l", nL)
            .putBoolean("fuzzy_f_h", fH)
            .putBoolean("fuzzy_in_ing", inIng)
            .putBoolean("fuzzy_en_eng", enEng)
            .putBoolean("fuzzy_an_ang", anAng)
            .putBoolean("fuzzy_r_l", rL)
            .putBoolean("fuzzy_ian_iang", ianIang)
            .putBoolean("fuzzy_uan_uang", uanUang)
    }

    companion object {
        fun fromPrefs(prefs: SharedPreferences): FuzzySettings = FuzzySettings(
            zhZ = prefs.getBoolean("fuzzy_zh_z", false),
            chC = prefs.getBoolean("fuzzy_ch_c", false),
            shS = prefs.getBoolean("fuzzy_sh_s", false),
            nL = prefs.getBoolean("fuzzy_n_l", false),
            fH = prefs.getBoolean("fuzzy_f_h", false),
            inIng = prefs.getBoolean("fuzzy_in_ing", false),
            enEng = prefs.getBoolean("fuzzy_en_eng", false),
            anAng = prefs.getBoolean("fuzzy_an_ang", false),
            rL = prefs.getBoolean("fuzzy_r_l", false),
            ianIang = prefs.getBoolean("fuzzy_ian_iang", false),
            uanUang = prefs.getBoolean("fuzzy_uan_uang", false)
        )
    }
}

/** Reranker opt-in, shared with the service's engine construction. */
object RerankSetting {
    fun load(context: Context): Boolean {
        val prefs = context.getSharedPreferences(
            KbInputMethodService.PREFS_NAME, Context.MODE_PRIVATE
        )
        return RerankPreference.read(prefs::getBoolean)
    }

    fun save(context: Context, enabled: Boolean) {
        context.getSharedPreferences(KbInputMethodService.PREFS_NAME, Context.MODE_PRIVATE)
            .edit().putBoolean(RerankPreference.KEY, enabled).apply()
    }
}
