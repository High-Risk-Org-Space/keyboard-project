package com.kbime.android.settings

import android.Manifest
import android.app.Activity
import android.content.pm.PackageManager
import android.widget.Button
import android.os.Bundle
import android.view.Gravity
import android.widget.LinearLayout
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import com.kbime.android.R
import com.kbime.android.ui.KeyboardTheme
import com.kbime.android.ui.ToolbarAction
import com.kbime.android.ui.ToolbarConfig

/**
 * Keyboard settings, reachable from the ⚙ button in the candidate bar and
 * from the system keyboard settings (declared via `android:settingsActivity`
 * in method.xml). Programmatic UI, same theme tokens as the keyboard.
 * Every change is saved immediately; the service reloads on input start.
 */
class SettingsActivity : Activity() {

    private lateinit var settings: KbSettings

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        title = getString(R.string.settings_title)
        settings = KbSettings.load(this)
        showMain()
    }

    private fun page(build: LinearLayout.() -> Unit): Unit {
        val pad = KeyboardTheme.dpToPx(this, 20f).toInt()
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(KeyboardTheme.BG_COLOR)
            setPadding(pad, pad, pad, pad)
        }
        root.build()
        setContentView(ScrollView(this).apply {
            setBackgroundColor(KeyboardTheme.BG_COLOR)
            addView(root)
        })
    }

    private fun navRow(label: String, onClick: () -> Unit): TextView =
        TextView(this).apply {
            text = "$label  ›"
            textSize = 16f
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            setPadding(0, KeyboardTheme.dpToPx(context, 14f).toInt(), 0,
                KeyboardTheme.dpToPx(context, 14f).toInt())
            setOnClickListener { onClick() }
        }

    private fun backRow(): TextView = TextView(this).apply {
        text = "‹ ${getString(R.string.settings_title)}"
        textSize = 16f
        setTextColor(KeyboardTheme.ACCENT_COLOR)
        setPadding(0, 0, 0, KeyboardTheme.dpToPx(context, 10f).toInt())
        setOnClickListener { showMain() }
    }

    /** Main settings list (screen C11) with submenu entries. */
    private fun showMain(): Unit = page {
        addView(sectionTitle(R.string.settings_keyboard))
        addView(heightRow())
        addView(switchRow(R.string.settings_number_row, settings.showNumberRow) {
            update { copy(showNumberRow = it) }
        })
        addView(navRow(getString(R.string.settings_typing_pinyin)) { showTyping() })
        addView(navRow(getString(R.string.settings_candidates_stats)) {
            showCandidates()
        })
        addView(navRow(getString(R.string.settings_toolbar)) { showToolbar() })
        addView(sectionTitle(R.string.settings_english))
        addView(switchRow(R.string.settings_autocorrect, settings.autocorrect) {
            update { copy(autocorrect = it) }
        })
        addView(switchRow(R.string.settings_auto_cap, settings.autoCapitalize) {
            update { copy(autoCapitalize = it) }
        })
        addView(switchRow(R.string.settings_double_space, settings.doubleSpacePeriod) {
            update { copy(doubleSpacePeriod = it) }
        })
        addView(sectionTitle(R.string.settings_voice))
        addView(note(R.string.settings_voice_note))
        addView(Button(this@SettingsActivity).apply {
            text = getString(R.string.settings_voice_grant)
            isEnabled = checkSelfPermission(Manifest.permission.RECORD_AUDIO) !=
                PackageManager.PERMISSION_GRANTED
            setOnClickListener {
                requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1)
            }
        })
        addView(switchRow(
            R.string.settings_voice_system,
            settings.allowSystemVoiceRecognizer
        ) {
            update { copy(allowSystemVoiceRecognizer = it) }
        })
        addView(sectionTitle(R.string.settings_privacy))
        addView(switchRow(
            R.string.settings_clipboard_autoclear, settings.clipboardAutoClear
        ) {
            update { copy(clipboardAutoClear = it) }
        })
        addView(note(R.string.settings_privacy_note))
        addView(sectionTitle(R.string.settings_about))
        addView(navRow(getString(R.string.settings_licences)) { showLicences() })
    }

    /**
     * Open-source licences page: renders the bundled
     * THIRD-PARTY-NOTICES.txt asset. Loaded off the UI thread (the file
     * is ~100 KB+); a missing asset shows fallback text, never a crash.
     */
    private fun showLicences(): Unit = page {
        addView(backRow())
        addView(sectionTitle(R.string.settings_licences))
        val body = TextView(this@SettingsActivity).apply {
            textSize = 12f
            typeface = android.graphics.Typeface.MONOSPACE
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            setTextIsSelectable(true)
            text = "…"
        }
        addView(body)
        Thread {
            val text = LicencesText.load(this@SettingsActivity)
            body.post { body.text = text }
        }.start()
    }

    /** Typing & pinyin submenu (screen C30). */
    private fun showTyping(): Unit = page {
        addView(backRow())
        addView(sectionTitle(R.string.settings_typing_pinyin))
        addView(schemeRow())
        addView(note(R.string.settings_fuzzy_note))
        val fuzzy = settings.fuzzy
        addView(fuzzyRow("zh / z", fuzzy.zhZ) { updateFuzzy { copy(zhZ = it) } })
        addView(fuzzyRow("ch / c", fuzzy.chC) { updateFuzzy { copy(chC = it) } })
        addView(fuzzyRow("sh / s", fuzzy.shS) { updateFuzzy { copy(shS = it) } })
        addView(fuzzyRow("n / l", fuzzy.nL) { updateFuzzy { copy(nL = it) } })
        addView(fuzzyRow("f / h", fuzzy.fH) { updateFuzzy { copy(fH = it) } })
        addView(fuzzyRow("in / ing", fuzzy.inIng) { updateFuzzy { copy(inIng = it) } })
        addView(fuzzyRow("en / eng", fuzzy.enEng) { updateFuzzy { copy(enEng = it) } })
        addView(fuzzyRow("an / ang", fuzzy.anAng) { updateFuzzy { copy(anAng = it) } })
        addView(fuzzyRow("r / l", fuzzy.rL) { updateFuzzy { copy(rL = it) } })
        addView(fuzzyRow("ian / iang", fuzzy.ianIang) { updateFuzzy { copy(ianIang = it) } })
        addView(fuzzyRow("uan / uang", fuzzy.uanUang) { updateFuzzy { copy(uanUang = it) } })
    }

    /** Candidates & stats submenu (screen C31). */
    private fun showCandidates(): Unit = page {
        addView(backRow())
        addView(sectionTitle(R.string.settings_candidates_stats))
        addView(pageSizeRow())
        addView(note(R.string.settings_candidates_note))
        addView(switchRow(R.string.settings_double_space, settings.doubleSpacePeriod) {
            update { copy(doubleSpacePeriod = it) }
        })
        addView(switchRow(R.string.settings_stats, settings.statsEnabled) {
            update { copy(statsEnabled = it) }
        })
        addView(switchRow(R.string.settings_rerank, RerankSetting.load(this@SettingsActivity)) {
            RerankSetting.save(this@SettingsActivity, it)
        })
    }

    /** Toolbar customiser (screen C09): 5 slots + fixed More. */
    private fun showToolbar(): Unit = page {
        addView(backRow())
        addView(sectionTitle(R.string.settings_toolbar))
        addView(note(R.string.settings_toolbar_note))
        val slots = ToolbarConfig.parse(settings.toolbarSlots)
        slots.forEachIndexed { index, action ->
            addView(navRow("Slot ${index + 1}: ${action.glyph} ${action.label}") {
                val next = ToolbarConfig.cycle(
                    ToolbarConfig.parse(settings.toolbarSlots), index
                )
                update { copy(toolbarSlots = ToolbarConfig.serialize(next)) }
                showToolbar()
            })
        }
        addView(note(R.string.settings_toolbar_more))
    }

    private fun update(change: KbSettings.() -> KbSettings) {
        settings = settings.change().clamped()
        KbSettings.save(this, settings)
    }

    private fun updateFuzzy(change: FuzzySettings.() -> FuzzySettings) {
        update { copy(fuzzy = fuzzy.change()) }
    }

    private fun sectionTitle(res: Int): TextView = TextView(this).apply {
        text = getString(res)
        textSize = 16f
        setTextColor(KeyboardTheme.ACCENT_COLOR)
        setPadding(0, KeyboardTheme.dpToPx(context, 20f).toInt(), 0,
            KeyboardTheme.dpToPx(context, 6f).toInt())
    }

    private fun note(res: Int): TextView = TextView(this).apply {
        text = getString(res)
        textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
        setTextColor(KeyboardTheme.TEXT_SECONDARY_COLOR)
        setPadding(0, KeyboardTheme.dpToPx(context, 4f).toInt(), 0,
            KeyboardTheme.dpToPx(context, 4f).toInt())
    }

    private fun labelView(text: String): TextView = TextView(this).apply {
        this.text = text
        textSize = 15f
        setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
    }

    private fun switchRow(labelRes: Int, initial: Boolean, onChange: (Boolean) -> Unit): LinearLayout =
        switchRow(getString(labelRes), initial, onChange)

    private fun fuzzyRow(label: String, initial: Boolean, onChange: (Boolean) -> Unit): LinearLayout =
        switchRow(label, initial, onChange)

    private fun switchRow(label: String, initial: Boolean, onChange: (Boolean) -> Unit): LinearLayout {
        val row = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, KeyboardTheme.dpToPx(context, 6f).toInt(), 0,
                KeyboardTheme.dpToPx(context, 6f).toInt())
        }
        row.addView(labelView(label), LinearLayout.LayoutParams(0,
            LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        row.addView(Switch(this).apply {
            isChecked = initial
            setOnCheckedChangeListener { _, checked -> onChange(checked) }
        })
        return row
    }

    private fun heightRow(): LinearLayout {
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val value = labelView(heightLabel(settings.heightPercent))
        col.addView(value)
        // 90..140% in 5% steps.
        col.addView(SeekBar(this).apply {
            max = (KbSettings.MAX_HEIGHT_PERCENT - KbSettings.MIN_HEIGHT_PERCENT) / 5
            progress = (settings.heightPercent - KbSettings.MIN_HEIGHT_PERCENT) / 5
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, p: Int, fromUser: Boolean) {
                    val percent = KbSettings.MIN_HEIGHT_PERCENT + p * 5
                    value.text = heightLabel(percent)
                    if (fromUser) update { copy(heightPercent = percent) }
                }
                override fun onStartTrackingTouch(bar: SeekBar?) = Unit
                override fun onStopTrackingTouch(bar: SeekBar?) = Unit
            })
        })
        return col
    }

    private fun heightLabel(percent: Int): String =
        getString(R.string.settings_height, percent)

    private fun pageSizeRow(): LinearLayout {
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        val value = labelView(getString(R.string.settings_page_size, settings.pageSize))
        col.addView(value)
        col.addView(SeekBar(this).apply {
            max = 6 // 3..9
            progress = settings.pageSize - 3
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar?, p: Int, fromUser: Boolean) {
                    value.text = getString(R.string.settings_page_size, p + 3)
                    if (fromUser) update { copy(pageSize = p + 3) }
                }
                override fun onStartTrackingTouch(bar: SeekBar?) = Unit
                override fun onStopTrackingTouch(bar: SeekBar?) = Unit
            })
        })
        return col
    }

    private fun schemeRow(): LinearLayout {
        val col = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        col.addView(labelView(getString(R.string.settings_scheme)))
        val labels = listOf(
            R.string.scheme_quanpin,
            R.string.scheme_microsoft,
            R.string.scheme_xiaohe,
            R.string.scheme_natural
        )
        val group = RadioGroup(this).apply { orientation = RadioGroup.VERTICAL }
        labels.forEachIndexed { index, res ->
            group.addView(RadioButton(this).apply {
                id = index + 1
                text = getString(res)
                textSize = 15f
                setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
                isChecked = settings.pinyinScheme == index
            })
        }
        group.setOnCheckedChangeListener { _, checkedId ->
            update { copy(pinyinScheme = checkedId - 1) }
        }
        col.addView(group)
        return col
    }
}
