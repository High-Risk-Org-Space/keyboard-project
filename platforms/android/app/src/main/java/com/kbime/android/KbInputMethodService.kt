package com.kbime.android

import android.content.ClipData
import android.content.ClipboardManager
import android.os.Build
import android.util.Log
import android.content.Context
import android.content.Intent
import android.inputmethodservice.InputMethodService
import android.view.KeyEvent
import android.view.WindowInsets
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import android.app.AlertDialog
import android.text.InputType
import android.view.WindowManager
import android.hardware.display.DisplayManager
import android.view.Display
import android.widget.CheckBox
import android.widget.EditText
import com.kbime.android.engine.JniKeyboardEngine
import com.kbime.android.engine.KeyboardEngine
import com.kbime.android.engine.PasswordFieldPolicy
import com.kbime.android.engine.RerankPreference
import com.kbime.android.model.CandidateItem
import com.kbime.android.ocr.OcrActivity
import com.kbime.android.model.EngineOutput
import com.kbime.android.model.InputMode
import com.kbime.android.model.KeyCodes
import com.kbime.android.autocorrect.EnglishAutocorrect
import com.kbime.android.calc.InlineCalc
import com.kbime.android.clipboard.ClipboardEntry
import com.kbime.android.clipboard.ClipboardHistoryPolicy
import com.kbime.android.clipboard.ClipboardHistoryStore
import com.kbime.android.report.AutoReportGate
import com.kbime.android.report.IncidentReportSender
import com.kbime.android.report.TapRing
import com.kbime.android.report.TapType
import com.kbime.android.report.tapTypeOf
import com.kbime.android.settings.KbSettings
import com.kbime.android.settings.SettingsActivity
import com.kbime.android.report.ReportSettings
import com.kbime.android.ui.BottomNavBarView
import com.kbime.android.ui.CandidateBarView
import com.kbime.android.ui.CursorPanelView
import com.kbime.android.ui.EnterActionPolicy
import com.kbime.android.ui.FieldPadPolicy
import com.kbime.android.ui.PadKind
import com.kbime.android.ui.ToolbarAction
import com.kbime.android.ui.ToolbarConfig
import com.kbime.android.ui.CandidateDropdownView
import com.kbime.android.ui.KeyboardLayout
import com.kbime.android.ui.KeyboardTheme
import com.kbime.android.ui.PredictedNextLetters
import com.kbime.android.ui.QwertyKeyboardView
import com.kbime.android.ui.UtilityDrawerView
import com.kbime.android.voice.VoiceInputController
import java.io.File
import java.security.MessageDigest

/**
 * Android [InputMethodService] hosting the Rust `libkb_jni.so` engine,
 * custom low-latency QWERTY keyboard, candidate strip, and emoji/kaomoji/paste drawers.
 */
class KbInputMethodService : InputMethodService() {

    private lateinit var engine: KeyboardEngine
    private lateinit var rootContainer: LinearLayout
    private lateinit var candidateBar: CandidateBarView
    private lateinit var dropdownView: CandidateDropdownView
    private lateinit var keyboardView: QwertyKeyboardView
    private lateinit var drawerView: UtilityDrawerView
    private lateinit var errorBanner: TextView
    private lateinit var bottomNavBar: BottomNavBarView
    private lateinit var cursorPanel: CursorPanelView
    private lateinit var resizeBar: LinearLayout
    private lateinit var morePanel: LinearLayout
    private var cursorSelecting: Boolean = false

    /** Field-declared pad for the current editor (spec §6). */
    private var fieldPad: PadKind = PadKind.NONE
    private var voiceController: VoiceInputController? = null

    // Clipboard history (spec §1): encrypted app-private store,
    // containment only, no content classification. Incognito
    // (phase 2) and sensitive fields pause recording.
    private var clipboardStore: ClipboardHistoryStore? = null
    private var clipboardHistory: List<ClipboardEntry> = emptyList()
    private var clipboardNextId: Long = 1L
    internal var incognitoMode: Boolean = false
    internal var oneHandMode: Boolean = false
    internal var floatingMode: Boolean = false
    private val clipboardListener =
        ClipboardManager.OnPrimaryClipChangedListener {
            safe { captureClipboard() }
        }
    private var fieldImeOptions: Int = 0
    private var fieldActionLabel: CharSequence? = null

    private var drawerOpen: Boolean = false
    /** Guards onDestroy: InputMethodService.onDestroy may run only once. */
    private var destroyed: Boolean = false
    private var settings: KbSettings = KbSettings()
    /** English suggestion bar contents (literal word first); EN mode only. */
    private var enSuggestions: List<String> = emptyList()
    /** Expression behind an inline calc candidate, if showing. */
    private var calcExpression: String? = null
    /** Next-word predictions shown in the candidate bar after a commit. */
    private var predictions: List<String> = emptyList()
    /** Mode predictions were produced in (EN predictions get a trailing space). */
    private var predictionMode: InputMode? = null
    private var dropdownOpen: Boolean = false
    private var lastLetterKey: Char? = null
    private var dictionaryAvailable: Boolean = false
    private var lastOutput: EngineOutput = EngineOutput.empty()

    /** Last ~20 tap TYPES (never content) for auto crash reports. */
    private val tapRing = TapRing()
    private val autoReportGate = AutoReportGate()

    // --- Test hooks (Robolectric simulated-event tests) -----------------
    // Null in production; behaviour is then exactly the platform
    // default. Tests inject a fake engine / InputConnection /
    // EditorInfo because the native engine and a real editor do not
    // exist on the JVM. Nothing here is reachable from user input.
    internal var inputConnectionForTest: InputConnection? = null
    internal var editorInfoForTest: EditorInfo? = null

    override fun getCurrentInputConnection(): InputConnection? =
        inputConnectionForTest ?: super.getCurrentInputConnection()

    override fun getCurrentInputEditorInfo(): EditorInfo? =
        editorInfoForTest ?: super.getCurrentInputEditorInfo()

    /** Tap-type sequence (types only) for privacy assertions in tests. */
    internal fun tapSequenceForTest(): String = tapRing.snapshot()

    /** Record a tap type; nothing is recorded in sensitive fields. */
    private fun recordTap(type: TapType) {
        if (::engine.isInitialized && engine.isSensitiveField()) return
        tapRing.record(type)
    }

    /**
     * Crash guard for every tap/lifecycle path: an unexpected
     * exception (stale candidate index, dead InputConnection, JNI
     * linkage error, editor misbehaviour) must never kill the IME.
     * On failure, drop transient UI state and resync; the next tap
     * starts clean. Only the exception class is logged — never any
     * typed text.
     */
    private fun safe(block: () -> Unit) {
        try {
            block()
        } catch (t: Throwable) {
            Log.w(TAG, "guarded failure: " + t.javaClass.simpleName)
            reportUnexpected(t)
            try {
                clearPredictions()
                closeDropdown()
                enSuggestions = emptyList()
                if (::engine.isInitialized) {
                    syncUiState(EngineOutput.empty(engine.getMode()))
                }
            } catch (_: Throwable) {
                // Resync is best-effort; swallowing here keeps the
                // IME alive for the next input view.
            }
        }
    }

    /**
     * Automatic crash/unexpected-state report (user decision
     * 2026-12-14, reversing user-initiated-only). Sends the scrubbed
     * bundle — tap-type sequence + class.method stack frames, never
     * typed text/candidate text/app names — via the manually
     * entered endpoint/route/key. Unconfigured: silent no-op.
     * Sensitive field: no report (ring is empty by construction).
     * Dedupe/rate-limited locally; the reporter itself is fully
     * guarded so it cannot crash-loop the IME.
     */
    private fun reportUnexpected(t: Throwable) {
        try {
            if (!::engine.isInitialized || engine.isSensitiveField()) return
            val stateType = t.javaClass.simpleName.ifEmpty { "UnknownState" }
            if (!autoReportGate.shouldSend(
                    stateType, android.os.SystemClock.elapsedRealtime()
                )
            ) return
            val settings = ReportSettings.load(this)
            if (!settings.isConfigured || settings.reportUrl() == null) return
            val version = try {
                packageManager.getPackageInfo(packageName, 0).versionName ?: "0.1.0"
            } catch (_: Exception) {
                "0.1.0"
            }
            // Class.method only — exception messages are excluded
            // (they could contain typed text).
            val stack = t.stackTrace.take(15).joinToString("\n") {
                it.className.substringAfterLast('.') + "." + it.methodName
            }
            val bundle = engine.autoReportJson(
                appVersion = version,
                timestamp = java.time.Instant.now().toString(),
                stateType = stateType,
                tapSequence = tapRing.snapshot(),
                stackJoined = stack,
                clientKey = settings.clientKey,
                endpoint = settings.endpoint,
                route = settings.route
            )
            if (bundle.isBlank() || bundle == "{}") return
            Thread {
                try {
                    IncidentReportSender.send(settings, bundle)
                } catch (_: Throwable) {
                    // Silent: reporting must never affect typing.
                }
            }.start()
        } catch (_: Throwable) {
            // Silent by design.
        }
    }

    override fun onCreate() {
        super.onCreate()
        settings = KbSettings.load(this)
        engine = createEngine()
        engine.setCurrentDay(java.time.LocalDate.now().toEpochDay())
        applySettingsToEngine()
        clipboardStore = ClipboardHistoryStore(this)
        clipboardHistory = ClipboardHistoryPolicy.prune(
            clipboardStore?.load().orEmpty(),
            System.currentTimeMillis(), settings.clipboardAutoClear
        )
        clipboardNextId = (clipboardHistory.maxOfOrNull { it.id } ?: 0L) + 1L
        (getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager)
            ?.addPrimaryClipChangedListener(clipboardListener)
        instanceForTest = this
    }

    /**
     * Build the engine exactly as at service start: install/verify
     * the packaged dictionary in filesDir, then construct the JNI
     * engine over the user-learning/snippet/stats files. Shared by
     * [onCreate] and the instrumentation reset hook so the two can
     * never drift apart.
     */
    private fun createEngine(): KeyboardEngine {
        val dictPath = ensureAssetDictionary()
        dictionaryAvailable = dictPath != null
        if (dictPath == null) {
            Log.w(TAG, "Dictionary failed to load; Chinese candidates will be unavailable")
        }
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        return engineFactoryForTest?.invoke() ?: JniKeyboardEngine(
            dictPath = dictPath,
            userDbPath = File(filesDir, "user_learning.kbl").absolutePath,
            snippetPath = File(filesDir, "snippets.dat").absolutePath,
            statsPath = File(filesDir, "stats.dat").absolutePath,
            maxCandidates = 60,
            enableRerank = RerankPreference.read(prefs::getBoolean),
            enableLearning = true
        )
    }

    /**
     * Test-only reset for emulator instrumentation tests; never
     * called in production and not reachable from user input or IPC
     * (in-process callers only). Must run on the main thread, like
     * every other IME lifecycle callback, so it serialises with
     * input handling.
     *
     * Instrumentation runs inside this app's process, so the usual
     * `pm clear` / `am force-stop` reset would kill the test runner
     * itself (signal 9). This establishes the same first-run state
     * in-process instead: settings and report preferences back to
     * defaults (unconfigured report destination, reranker off),
     * user learning/snippets/stats discarded, and a fresh engine in
     * ZH mode. The installed dictionary (dict.bin) and its install
     * markers are kept, so the dictionary is neither re-copied nor
     * re-hashed; [createEngine] still reinstalls it from the asset
     * if it is missing or stale.
     */
    fun resetForInstrumentationTest() {
        // Preferences to first-run defaults, preserving only the
        // dictionary install markers (see ensureAssetDictionary).
        val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val dictUpdated = prefs.getLong(KEY_DICT_APK_UPDATED, -1L)
        val dictSize = prefs.getLong(KEY_DICT_SIZE, -1L)
        val editor = prefs.edit().clear()
        if (dictUpdated != -1L) editor.putLong(KEY_DICT_APK_UPDATED, dictUpdated)
        if (dictSize != -1L) editor.putLong(KEY_DICT_SIZE, dictSize)
        editor.commit()
        getSharedPreferences(ReportSettings.PREFS_NAME, Context.MODE_PRIVATE)
            .edit().clear().commit()

        // Discard the engine WITHOUT saveUserData: its in-memory
        // learning/snippets/stats must not be written back over the
        // files deleted below (onFinishInputView/onDestroy would
        // otherwise resurrect them).
        if (::engine.isInitialized) engine.destroy()
        filesDir.listFiles()?.forEach { file ->
            if (file.name != DICT_FILE_NAME) file.deleteRecursively()
        }
        cacheDir.listFiles()?.forEach { it.deleteRecursively() }
        noBackupFilesDir.listFiles()?.forEach { it.deleteRecursively() }

        // Fresh engine over the now-empty user files: ZH mode, no
        // learning/snippets/stats, default settings applied.
        // Pin full pinyin: fresh-install default is Microsoft
        // shuangpin, but instrumentation typing tests drive full
        // pinyin codes deterministically.
        settings = KbSettings(pinyinScheme = 0)
        // Persist it: onStartInputView reloads settings from prefs,
        // which would otherwise restore the Microsoft default.
        KbSettings.save(this, settings)
        engine = createEngine()
        engine.setCurrentDay(java.time.LocalDate.now().toEpochDay())
        engine.setMode(InputMode.ZH)
        engine.setSensitiveField(false)
        applySettingsToEngine()

        // Transient UI state back to the idle keyboard: drawer and
        // dropdown closed, no composition/predictions/suggestions,
        // drawer on its first tab, not sensitive, shift cleared.
        drawerOpen = false
        clearPredictions()
        closeDropdown()
        enSuggestions = emptyList()
        lastLetterKey = null
        tapRing.clear()
        lastOutput = EngineOutput.empty(InputMode.ZH)
        if (::drawerView.isInitialized) {
            drawerView.setSensitiveField(false)
            drawerView.setActiveTab(UtilityDrawerView.Tab.EMOJI)
        }
        closeDrawer()
        if (::keyboardView.isInitialized && ::drawerView.isInitialized) {
            applySettingsToViews()
        }
        if (::keyboardView.isInitialized) {
            keyboardView.setShifted(false)
            keyboardView.resetLayer()
        }
        if (::errorBanner.isInitialized) {
            errorBanner.visibility =
                if (engine.isReady && dictionaryAvailable) View.GONE else View.VISIBLE
        }
        syncUiState(lastOutput)
    }

    /**
     * Never run in fullscreen (extract) mode. The framework default
     * selects it in landscape, which makes the IME window cover the
     * whole display and replaces the app UI with the stock extract
     * editor: the user loses all app context, and the host field is
     * not even present in the accessibility tree (the rotation
     * emulator test timed out looking for it while the keyboard was
     * up). This keyboard is fixed-height (candidate bar + key rows),
     * so in landscape the app stays visible above it, as with
     * mainstream keyboards.
     */
    override fun onEvaluateFullscreenMode(): Boolean = false

    override fun onCreateInputView(): View {
        rootContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(KeyboardTheme.BG_COLOR)
            // The IME window draws behind the system navigation bar on
            // gesture-nav devices; without this inset the bottom key row
            // (enter bottom-right) is clipped by the nav bar. Pad the
            // root by the nav-bar height so keys sit fully above it.
            setOnApplyWindowInsetsListener { view, insets ->
                val navBottom = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    insets.getInsets(WindowInsets.Type.navigationBars()).bottom
                } else {
                    @Suppress("DEPRECATION")
                    insets.systemWindowInsetBottom
                }
                view.setPadding(0, 0, 0, navBottom)
                insets
            }
        }
        rootContainer.requestApplyInsets()

        candidateBar = CandidateBarView(this).apply {
            listener = object : CandidateBarView.Listener {
                override fun onCandidateClick(index: Int) {
                    safe { handleCandidateClick(index) }
                }

                override fun onExpandCandidates() {
                    safe { if (dropdownOpen) closeDropdown() else openDropdown() }
                }

                override fun onToggleDrawer() {
                    safe { toggleDrawer() }
                }

                override fun onToggleMode() {
                    safe { handleModeToggle() }
                }

                override fun onOpenClipboard() {
                    safe { openDrawer(UtilityDrawerView.Tab.PASTE) }
                }

                override fun onOpenSettings() {
                    safe { openSettings() }
                }

                override fun onSwipeOpenClipboard() {
                    safe { openDrawer(UtilityDrawerView.Tab.PASTE) }
                }

                override fun onSwipeOpenSnippets() {
                    // Snippets live below history in the same drawer;
                    // the swipe lands on the Paste tab either way.
                    safe { openDrawer(UtilityDrawerView.Tab.PASTE) }
                }

                override fun onToolbarAction(action: ToolbarAction) {
                    safe { handleToolbarAction(action) }
                }

                override fun onToolbarMore() {
                    safe { showToolbarMore() }
                }
            }
        }

        keyboardView = QwertyKeyboardView(this).apply {
            listener = object : QwertyKeyboardView.Listener {
                override fun onCharKey(charText: String) {
                    safe { handleCharInput(charText) }
                }

                override fun onBackspace(clearCompositionOrWord: Boolean) {
                    safe { handleBackspace(clearCompositionOrWord) }
                }

                override fun onEnter() {
                    safe { handleEnter() }
                }

                override fun onSpace() {
                    safe { handleSpace() }
                }

                override fun onShiftToggle() {
                    safe {
                    if (engine.getMode() == InputMode.ZH) {
                        // Shift in Chinese mode: switch to English caps,
                        // like mainstream bilingual IMEs. The toolbar
                        // 中/EN badge is the plain mode toggle.
                        safe { handleModeToggle() }
                        keyboardView.setShifted(true)
                    } else {
                        clearPredictions()
                        closeDropdown()
                        syncUiState(EngineOutput.empty(engine.getMode()))
                    }
                    }
                }

                override fun onModeToggle() {
                    safe { handleModeToggle() }
                }

                override fun onSwitchKeyboard() {
                    safe { switchKeyboard() }
                }

                override fun onSpaceSwipe(direction: Int) {
                    safe { sendDpad(
                        if (direction > 0) KeyEvent.KEYCODE_DPAD_RIGHT
                        else KeyEvent.KEYCODE_DPAD_LEFT
                    ) }
                }

                override fun onSpaceVerticalSwipe(direction: Int) {
                    safe { sendDpad(
                        if (direction > 0) KeyEvent.KEYCODE_DPAD_DOWN
                        else KeyEvent.KEYCODE_DPAD_UP
                    ) }
                }

                override fun onVoiceStart() {
                    safe { startVoice() }
                }

                override fun onVoiceStop(cancelled: Boolean) {
                    safe {
                        if (cancelled) voiceController?.cancel()
                        else voiceController?.stop()
                    }
                }
            }
        }

        drawerView = UtilityDrawerView(this).apply {
            visibility = View.GONE
            listener = object : UtilityDrawerView.Listener {
                override fun onInsertText(text: String) {
                    safe {
                        currentInputConnection?.commitText(text, 1)
                        clearPredictions()
                        syncUiState(EngineOutput.empty(engine.getMode()))
                    }
                }

                override fun onPasteClipboard() {
                    safe { pasteCurrentClipboard() }
                }

                override fun onClearClipboard() {
                    safe { clearClipboard() }
                }

                override fun onPasteHistoryEntry(entry: ClipboardEntry) {
                    safe {
                        currentInputConnection?.commitText(entry.text, 1)
                        clearPredictions()
                        closeDrawer()
                        syncUiState(EngineOutput.empty(engine.getMode()))
                    }
                }

                override fun onPinHistoryEntry(
                    entry: ClipboardEntry, pinned: Boolean
                ) {
                    safe {
                        updateClipboardHistory(
                            ClipboardHistoryPolicy.setPinned(
                                clipboardHistory, entry.id, pinned
                            )
                        )
                        refreshDrawerTab(UtilityDrawerView.Tab.PASTE)
                    }
                }

                override fun onEditHistoryEntry(
                    entry: ClipboardEntry, text: String
                ) {
                    safe {
                        updateClipboardHistory(
                            ClipboardHistoryPolicy.edit(
                                clipboardHistory, entry.id, text
                            )
                        )
                        refreshDrawerTab(UtilityDrawerView.Tab.PASTE)
                    }
                }

                override fun onDeleteHistoryEntry(entry: ClipboardEntry) {
                    safe {
                        updateClipboardHistory(
                            ClipboardHistoryPolicy.remove(
                                clipboardHistory, entry.id
                            )
                        )
                        refreshDrawerTab(UtilityDrawerView.Tab.PASTE)
                    }
                }

                override fun onClearUnpinnedHistory() {
                    safe {
                        updateClipboardHistory(
                            ClipboardHistoryPolicy.clearUnpinned(clipboardHistory)
                        )
                        refreshDrawerTab(UtilityDrawerView.Tab.PASTE)
                    }
                }

                override fun onAddSnippet(trigger: String?, label: String, text: String) {
                    safe {
                        engine.snippetAdd(trigger, label, text)
                        refreshDrawerTab(UtilityDrawerView.Tab.PASTE)
                    }
                }

                override fun onDeleteSnippet(id: Long) {
                    safe {
                        engine.snippetRemove(id)
                        refreshDrawerTab(UtilityDrawerView.Tab.PASTE)
                    }
                }

                override fun onExportStats() {
                    safe { exportStats() }
                }

                override fun onReportProblem() {
                    safe { showReportDialog() }
                }

                override fun onReportSettings() {
                    safe { showReportSettingsDialog() }
                }

                override fun onCloseDrawer() {
                    safe { closeDrawer() }
                }

                override fun onTabSelected(tab: UtilityDrawerView.Tab) {
                    safe { refreshDrawerTab(tab) }
                }

                override fun onEmojiCategory(category: String) {
                    safe {
                        if (category == "kaomoji") {
                            drawerView.showEmojis(
                                engine.getEmoji(null, "kaomoji"), isKaomoji = true
                            )
                        } else {
                            drawerView.showEmojis(
                                engine.getEmoji(null, category), isKaomoji = false
                            )
                        }
                    }
                }

                override fun onDrawerBackspace() {
                    safe { handleBackspace(clearCompositionOrWord = false) }
                }
            }
        }

        dropdownView = CandidateDropdownView(this).apply {
            visibility = View.GONE
            listener = object : CandidateDropdownView.Listener {
                override fun onCandidateClick(index: Int) {
                    safe { handleCandidateClick(index) }
                }

                override fun onClose() {
                    safe { closeDropdown() }
                }
            }
        }

        errorBanner = TextView(this).apply {
            text = getString(R.string.engine_unavailable)
            textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
            setTextColor(KeyboardTheme.ACCENT_COLOR)
            setBackgroundColor(KeyboardTheme.SURFACE_COLOR)
            val padH = KeyboardTheme.dpToPx(context, 12f).toInt()
            val padV = KeyboardTheme.dpToPx(context, 8f).toInt()
            setPadding(padH, padV, padH, padV)
            visibility = if (engine.isReady && dictionaryAvailable) View.GONE else View.VISIBLE
        }

        cursorPanel = CursorPanelView(this).apply {
            visibility = View.GONE
            listener = object : CursorPanelView.Listener {
                override fun onMove(dx: Int, dy: Int) {
                    safe {
                        val shift = if (cursorSelecting) {
                            KeyEvent.META_SHIFT_ON
                        } else 0
                        val code = when {
                            dx < 0 -> KeyEvent.KEYCODE_DPAD_LEFT
                            dx > 0 -> KeyEvent.KEYCODE_DPAD_RIGHT
                            dy < 0 -> KeyEvent.KEYCODE_DPAD_UP
                            else -> KeyEvent.KEYCODE_DPAD_DOWN
                        }
                        sendKeyWithMeta(code, shift)
                    }
                }

                override fun onSelectToggle() {
                    safe {
                        cursorSelecting = !cursorSelecting
                        cursorPanel.selecting = cursorSelecting
                    }
                }

                override fun onCopy() {
                    safe {
                        currentInputConnection?.performContextMenuAction(
                            android.R.id.copy
                        )
                    }
                }

                override fun onCut() {
                    safe {
                        currentInputConnection?.performContextMenuAction(
                            android.R.id.cut
                        )
                    }
                }

                override fun onPaste() {
                    safe {
                        currentInputConnection?.performContextMenuAction(
                            android.R.id.paste
                        )
                    }
                }

                override fun onSelectAll() {
                    safe {
                        currentInputConnection?.performContextMenuAction(
                            android.R.id.selectAll
                        )
                    }
                }

                override fun onHome() {
                    safe { sendKeyWithMeta(KeyEvent.KEYCODE_MOVE_HOME, 0) }
                }

                override fun onEnd() {
                    safe { sendKeyWithMeta(KeyEvent.KEYCODE_MOVE_END, 0) }
                }

                override fun onPageUp() {
                    safe { sendKeyWithMeta(KeyEvent.KEYCODE_PAGE_UP, 0) }
                }

                override fun onPageDown() {
                    safe { sendKeyWithMeta(KeyEvent.KEYCODE_PAGE_DOWN, 0) }
                }

                override fun onSpace() {
                    safe { handleSpace() }
                }

                override fun onBackspace() {
                    safe { handleBackspace(clearCompositionOrWord = false) }
                }

                override fun onClose() {
                    safe { toggleCursorPanel() }
                }
            }
        }

        resizeBar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = android.view.Gravity.CENTER_VERTICAL
            visibility = View.GONE
            setBackgroundColor(KeyboardTheme.SURFACE_COLOR)
            val label = TextView(this@KbInputMethodService).apply {
                text = getString(R.string.resize_title)
                textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
                setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            }
            addView(label)
            addView(android.widget.SeekBar(this@KbInputMethodService).apply {
                max = (KbSettings.MAX_HEIGHT_PERCENT -
                    KbSettings.MIN_HEIGHT_PERCENT) / 5
                progress = (settings.heightPercent -
                    KbSettings.MIN_HEIGHT_PERCENT) / 5
                setOnSeekBarChangeListener(
                    object : android.widget.SeekBar.OnSeekBarChangeListener {
                        override fun onProgressChanged(
                            bar: android.widget.SeekBar?, p: Int, fromUser: Boolean
                        ) {
                            if (!fromUser) return
                            // Live preview: height applies as you drag.
                            settings = settings.copy(
                                heightPercent =
                                    KbSettings.MIN_HEIGHT_PERCENT + p * 5
                            )
                            KbSettings.save(this@KbInputMethodService, settings)
                            applySettingsToViews()
                        }

                        override fun onStartTrackingTouch(
                            bar: android.widget.SeekBar?
                        ) = Unit

                        override fun onStopTrackingTouch(
                            bar: android.widget.SeekBar?
                        ) = Unit
                    }
                )
            }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
            addView(TextView(this@KbInputMethodService).apply {
                text = "Done"
                textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
                setTextColor(KeyboardTheme.ACCENT_COLOR)
                setPadding(24, 12, 24, 12)
                setOnClickListener { resizeBar.visibility = View.GONE }
            })
        }

        bottomNavBar = BottomNavBarView(this).apply {
            listener = object : BottomNavBarView.Listener {
                override fun onToggleMode() {
                    safe { handleModeToggle() }
                }

                override fun onSwitchKeyboard() {
                    safe { switchKeyboard() }
                }

                override fun onHideKeyboard() {
                    safe { requestHideSelf(0) }
                }
            }
        }

        // More overflow as an in-IME panel, not an AlertDialog:
        // dialogs from an IME service hit window-type token
        // failures on API 30+ (emulator run 52683711355).
        morePanel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE
            setBackgroundColor(KeyboardTheme.SURFACE_COLOR)
            ToolbarAction.values().forEach { action ->
                addView(TextView(this@KbInputMethodService).apply {
                    text = "${action.glyph} ${action.label}"
                    contentDescription = action.label
                    textSize = 16f
                    setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
                    val pad = KeyboardTheme.dpToPx(
                        this@KbInputMethodService, 14f
                    ).toInt()
                    setPadding(pad, pad, pad, pad)
                    setOnClickListener {
                        safe {
                            morePanel.visibility = View.GONE
                            handleToolbarAction(action)
                        }
                    }
                })
            }
        }

        rootContainer.addView(errorBanner)
        rootContainer.addView(candidateBar)
        rootContainer.addView(keyboardView)
        rootContainer.addView(dropdownView)
        rootContainer.addView(drawerView)
        rootContainer.addView(cursorPanel)
        rootContainer.addView(resizeBar)
        rootContainer.addView(morePanel)
        rootContainer.addView(bottomNavBar)
        applySettingsToViews()
        // View recreation (rotation/theme) must not drop an in-flight
        // composition: keep the last output (preedit + candidates)
        // until onStartInputView flushes/resets it. On first create
        // lastOutput is empty, so this is the plain empty state.
        syncUiState(lastOutput.copy(mode = engine.getMode()))
        return rootContainer
    }

    /**
     * Commit any composing text in the editor as-is (finishComposingText
     * leaves the composing region in place as plain text). Call before
     * resetting/toggling the engine, which drops its preedit: without
     * this the editor's composing region survives orphaned and the next
     * setComposingText/commitText silently replaces (loses) it.
     * Callers gate this off for sensitive fields, where no composition
     * exists and the editor connection is left untouched.
     */
    private fun flushComposingText() {
        currentInputConnection?.finishComposingText()
    }

    override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
        super.onStartInputView(info, restarting)
        safe { onStartInputViewInner(info) }
    }

    private fun onStartInputViewInner(info: EditorInfo?) {
        // Pick up settings changes made in SettingsActivity.
        settings = KbSettings.load(this)
        applySettingsToEngine()
        if (::keyboardView.isInitialized) applySettingsToViews()
        engine.setCurrentDay(java.time.LocalDate.now().toEpochDay())
        val sensitive = PasswordFieldPolicy.isSensitiveField(info)
        if (sensitive) {
            tapRing.clear()
        } else {
            // Restarting input on the same editor (view recreated):
            // preserve typed composing text before the reset below.
            flushComposingText()
        }
        engine.setSensitiveField(sensitive)
        engine.reset()
        if (::drawerView.isInitialized) {
            drawerView.setSensitiveField(sensitive)
            if (sensitive && engine.getMode() == InputMode.ZH) {
                engine.setMode(InputMode.EN)
            }
        }
        safe { closeDrawer() }
        clearPredictions()
        closeDropdown()
        enSuggestions = emptyList()
        // Field-type pad + enter label from the declared type (§6).
        fieldPad = if (info == null) PadKind.NONE
            else FieldPadPolicy.padFor(info.inputType)
        if (::keyboardView.isInitialized) keyboardView.resetLayer()
        if (::morePanel.isInitialized) morePanel.visibility = View.GONE
        fieldImeOptions = info?.imeOptions ?: 0
        fieldActionLabel = info?.actionLabel
        if (::keyboardView.isInitialized) {
            keyboardView.padKind = fieldPad
            if (info != null) {
                keyboardView.padDecimalAllowed =
                    FieldPadPolicy.decimalAllowed(info.inputType)
                keyboardView.padSignedAllowed =
                    FieldPadPolicy.signedAllowed(info.inputType)
                keyboardView.padDecimalSeparator =
                    java.text.DecimalFormatSymbols.getInstance()
                        .decimalSeparator.toString()
            }
            keyboardView.enterLabel = EnterActionPolicy.label(
                fieldImeOptions, fieldActionLabel, engine.getMode()
            )
        }
        // Digit pads have no candidates/toolbar row (screens C15-C17).
        if (::candidateBar.isInitialized) {
            candidateBar.visibility =
                if (fieldPad.isDigitPad) View.GONE else View.VISIBLE
        }
        syncUiState(EngineOutput.empty(engine.getMode()))
    }

    override fun onFinishInputView(finishingInput: Boolean) {
        super.onFinishInputView(finishingInput)
        safe {
        clearPredictions()
        closeDropdown()
        // Hiding/switching away must not lose composing text.
        if (!engine.isSensitiveField()) flushComposingText()
        engine.reset()
        if (!engine.isSensitiveField()) {
            engine.saveUserData()
        }
        }
    }

    override fun onDestroy() {
        if (instanceForTest === this) instanceForTest = null
        // Idempotent: super.onDestroy() throws if called twice
        // (dismissForDestroyIfNecessary can be called only once).
        if (destroyed) return
        destroyed = true
        try {
            (getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager)
                ?.removePrimaryClipChangedListener(clipboardListener)
        } catch (_: Throwable) {
            // Teardown must not crash the process either.
        }
        try {
            if (::engine.isInitialized) {
                if (!engine.isSensitiveField()) {
                    engine.saveUserData()
                }
                engine.destroy()
            }
        } catch (_: Throwable) {
            // Teardown must not crash the process either.
        }
        super.onDestroy()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        // Same crash guard as tap paths: a hardware-key event must
        // never kill the IME (see safe()).
        return try {
            onKeyDownInner(keyCode, event)
        } catch (t: Throwable) {
            Log.w(TAG, "guarded failure: " + t.javaClass.simpleName)
            reportUnexpected(t)
            super.onKeyDown(keyCode, event)
        }
    }

    private fun onKeyDownInner(keyCode: Int, event: KeyEvent): Boolean {
        if (!::engine.isInitialized || !engine.isReady) return super.onKeyDown(keyCode, event)
        clearPredictions()
        closeDropdown()
        if (keyCode == KeyEvent.KEYCODE_SHIFT_LEFT || keyCode == KeyEvent.KEYCODE_SHIFT_RIGHT) {
            if (event.repeatCount == 0) {
                val out = engine.processKey(KeyCodes.SHIFT, 0, KeyCodes.MOD_SHIFT, true)
                if (out.consumed) {
                    applyEngineOutput(out)
                    return true
                }
            }
        }
        val unicode = event.unicodeChar
        if (unicode > 0 && !event.isCtrlPressed && !event.isAltPressed) {
            val out = engine.processKey(0, unicode, 0, true)
            if (out.consumed) {
                applyEngineOutput(out)
                return true
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    private fun handleCharInput(text: String) {
        if (text.isEmpty()) return
        recordTap(tapTypeOf(text))
        clearPredictions()
        closeDropdown()
        val ic = currentInputConnection ?: return
        if (fieldPad.isDigitPad) {
            // Digit pads commit directly: no composition, no
            // autocorrect, no learning.
            ic.commitText(text, 1)
            return
        }
        if (!engine.isReady || engine.isSensitiveField()) {
            ic.commitText(text, 1)
            return
        }
        if (engine.getMode() == InputMode.EN && lastOutput.preeditText.isNullOrEmpty()) {
            // Sentence punctuation ends a word: autocorrect it first.
            if (text.length == 1 && text[0] in ".,!?;:") {
                maybeAutocorrectWordBeforeCursor()
            }
            if (settings.autoCapitalize && text.length == 1 && text[0].isLowerCase() &&
                EnglishAutocorrect.shouldCapitalize(ic.getTextBeforeCursor(32, 0))
            ) {
                ic.commitText(text.uppercase(), 1)
                syncUiState(EngineOutput.empty(engine.getMode()))
                return
            }
        }
        val cp = text.codePointAt(0)
        val mods = if (text.length == 1 && text[0].isUpperCase()) KeyCodes.MOD_SHIFT else 0
        if (text.length == 1 && text[0].isLetter()) lastLetterKey = text[0]
        val out = engine.processKey(0, cp, mods, true)
        if (out.consumed) {
            applyEngineOutput(out)
        } else {
            ic.commitText(text, 1)
            syncUiState(EngineOutput.empty(engine.getMode()))
        }
    }

    private fun handleBackspace(clearCompositionOrWord: Boolean) {
        recordTap(TapType.BACKSPACE)
        clearPredictions()
        closeDropdown()
        val ic = currentInputConnection ?: return
        if (clearCompositionOrWord && !lastOutput.preeditText.isNullOrEmpty()) {
            engine.reset()
            ic.setComposingText("", 1)
            syncUiState(EngineOutput.empty(engine.getMode()))
            return
        }
        if (engine.isReady && !lastOutput.preeditText.isNullOrEmpty()) {
            val out = engine.processKey(KeyCodes.BACKSPACE, 0, 0, true)
            applyEngineOutput(out)
            return
        }
        ic.deleteSurroundingText(1, 0)
        syncUiState(EngineOutput.empty(engine.getMode()))
    }

    private fun handleEnter() {
        recordTap(TapType.ENTER)
        val ic = currentInputConnection ?: return
        closeDropdown()
        if (engine.isReady && !lastOutput.preeditText.isNullOrEmpty()) {
            applyEngineOutput(engine.commitRaw())
            return
        }
        clearPredictions()
        val action = currentInputEditorInfo?.imeOptions?.and(EditorInfo.IME_MASK_ACTION)
            ?: EditorInfo.IME_ACTION_NONE
        if (action != EditorInfo.IME_ACTION_NONE && action != EditorInfo.IME_ACTION_UNSPECIFIED) {
            ic.performEditorAction(action)
        } else {
            ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER))
            ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER))
        }
        syncUiState(EngineOutput.empty(engine.getMode()))
    }

    private fun handleSpace() {
        recordTap(TapType.SPACE)
        val ic = currentInputConnection ?: return
        closeDropdown()
        if (engine.isReady && !lastOutput.preeditText.isNullOrEmpty()) {
            // Space selects the highlighted Chinese candidate; the
            // commit path in applyEngineOutput then predicts next word.
            applyEngineOutput(engine.processKey(KeyCodes.SPACE, ' '.code, 0, true))
            return
        }
        val hadPredictions = predictions.isNotEmpty()
        clearPredictions()
        if (engine.getMode() == InputMode.EN && !engine.isSensitiveField()) {
            if (settings.doubleSpacePeriod &&
                EnglishAutocorrect.shouldDoubleSpacePeriod(ic.getTextBeforeCursor(64, 0))
            ) {
                // Replace the single trailing space with ". ".
                ic.deleteSurroundingText(1, 0)
                ic.commitText(". ", 1)
                syncUiState(EngineOutput.empty(engine.getMode()))
                return
            }
            val fixed = maybeAutocorrectWordBeforeCursor()
            // Build the prediction context ourselves: the editor may
            // not reflect the autocorrect + space commits immediately.
            var before = ic.getTextBeforeCursor(64, 0)?.toString().orEmpty()
            if (fixed != null) before = replaceTrailingWord(before, fixed)
            ic.commitText(" ", 1)
            val word = before.takeLastWhile { it.isLetter() || it == '\'' }
            if (!hadPredictions && word.isNotEmpty()) {
                showPredictions(before + " ", InputMode.EN)
            } else {
                syncUiState(EngineOutput.empty(engine.getMode()))
            }
            return
        }
        ic.commitText(" ", 1)
        syncUiState(EngineOutput.empty(engine.getMode()))
    }

    /** [text] with its trailing letter/apostrophe run replaced by [replacement]. */
    private fun replaceTrailingWord(text: String, replacement: String): String {
        val word = text.takeLastWhile { it.isLetter() || it == '\'' }
        return text.dropLast(word.length) + replacement
    }

    /**
     * English autocorrect: replace the word immediately before the cursor
     * if [EnglishAutocorrect] has a confident fix. EN mode only, never in
     * sensitive fields, only when enabled in settings. Reads at most the
     * last 64 chars before the cursor from the editor; nothing is stored.
     * Returns the replacement word when a correction was committed, else null.
     */
    private fun maybeAutocorrectWordBeforeCursor(): String? {
        if (!settings.autocorrect || engine.isSensitiveField()) return null
        if (engine.getMode() != InputMode.EN) return null
        val ic = currentInputConnection ?: return null
        val before = ic.getTextBeforeCursor(64, 0)?.toString() ?: return null
        val word = before.takeLastWhile { it.isLetter() || it == '\'' }
        if (word.isEmpty()) return null
        val preferred = lastLetterKey?.let { EnglishAutocorrect.neighborsOf(it) }
            ?: emptySet()
        val fixed = EnglishAutocorrect.correct(word, preferred) ?: return null
        ic.deleteSurroundingText(word.length, 0)
        ic.commitText(fixed, 1)
        return fixed
    }

    /**
     * Rebuild the English suggestion bar from the word before the cursor:
     * literal typed word first, then the autocorrect fix (if any), then
     * dictionary completions. A complete word with no longer completions
     * is padded (drop-last-letter completions, edit neighbours, word
     * forms) so it never shows alone. Never in sensitive fields.
     */
    private fun refreshEnSuggestions() {
        if (engine.isSensitiveField() || engine.getMode() != InputMode.EN) {
            enSuggestions = emptyList()
            return
        }
        val ic = currentInputConnection
        val before = ic?.getTextBeforeCursor(64, 0)?.toString().orEmpty()
        val word = before.takeLastWhile { it.isLetter() || it == '\'' }
        if (word.isEmpty()) {
            // Inline calculation candidate (spec §8).
            val calc = InlineCalc.candidateFor(before)
            calcExpression = calc?.first
            enSuggestions = if (calc != null) listOf(calc.second) else emptyList()
            return
        }
        calcExpression = null
        val capitalized = word.first().isUpperCase()
        fun matchCase(w: String): String =
            if (capitalized) w.replaceFirstChar { it.uppercase() } else w
        val out = LinkedHashSet<String>()
        out.add(word)
        if (settings.autocorrect) {
            val preferred = lastLetterKey?.let { EnglishAutocorrect.neighborsOf(it) }
                ?: emptySet()
            EnglishAutocorrect.correct(word, preferred)?.let { out.add(it) }
        }
        engine.enSuggestions(word.lowercase(), 10).forEach { out.add(matchCase(it)) }
        var result: List<String> = out.toList()
        if (result.size < 4) {
            val extra = if (word.length >= 3) {
                engine.enSuggestions(word.dropLast(1).lowercase(), 10)
                    .map { matchCase(it) }
            } else {
                emptyList()
            }
            result = EnglishAutocorrect.fillSuggestions(
                word, result, extra, limit = 10
            )
        }
        // Inline emoji candidates (spec §8): keyword matches for
        // the current word, after the word suggestions.
        val emoji = try {
            engine.getEmoji(word.lowercase(), null)
                .map { it.glyph }
                .filter { it.isNotBlank() }
                .take(3)
        } catch (_: Throwable) {
            emptyList()
        }
        enSuggestions = (result + emoji).distinct().take(12)
    }

    /** Tap on a suggestion: replace the current word, add a trailing space. */
    private fun commitEnSuggestion(index: Int) {
        val suggestion = enSuggestions.getOrNull(index) ?: return
        val ic = currentInputConnection ?: return
        closeDropdown()
        clearPredictions()
        // Inline calc: replace the expression with the result.
        val calcExpr = calcExpression
        if (calcExpr != null && suggestion.startsWith("= ")) {
            val beforeCalc = ic.getTextBeforeCursor(64, 0)?.toString().orEmpty()
            val suffix = InlineCalc.expressionSuffix(beforeCalc)
            if (suffix != null) {
                // Delete the expression as typed (may include a
                // trailing '=' the suffix trimmed).
                val typed = beforeCalc.takeLastWhile {
                    it.isDigit() || it in "+-*/%().,= "
                }
                ic.deleteSurroundingText(typed.length, 0)
                ic.commitText(suggestion.removePrefix("= "), 1)
            }
            calcExpression = null
            enSuggestions = emptyList()
            syncUiState(EngineOutput.empty(engine.getMode()))
            return
        }
        val before = ic.getTextBeforeCursor(64, 0)?.toString().orEmpty()
        val word = before.takeLastWhile { it.isLetter() || it == '\'' }
        if (word.isNotEmpty()) ic.deleteSurroundingText(word.length, 0)
        ic.commitText("$suggestion ", 1)
        // Context built from the pre-commit text: the editor may not
        // reflect the commit yet when predictNext is called.
        showPredictions(before.dropLast(word.length) + suggestion + " ", InputMode.EN)
    }

    /**
     * Tap on a bar/dropdown item. Indices are into the list currently
     * shown: predictions first, then English suggestions, otherwise
     * the full Chinese candidate list (global index).
     */
    private fun handleCandidateClick(index: Int) {
        recordTap(TapType.CANDIDATE_SELECT)
        closeDropdown()
        when {
            predictions.isNotEmpty() -> commitPrediction(index)
            engine.getMode() == InputMode.EN && enSuggestions.isNotEmpty() ->
                commitEnSuggestion(index)
            else -> {
                // Stale tap after the list changed: ignore rather
                // than selecting whatever now sits at that index.
                if (index in lastOutput.candidates.indices) {
                    applyEngineOutput(engine.selectCandidateGlobal(index))
                }
            }
        }
    }

    /** Tap on a next-word prediction: commit it, then predict again. */
    private fun commitPrediction(index: Int) {
        val prediction = predictions.getOrNull(index) ?: return
        val mode = predictionMode ?: engine.getMode()
        val ic = currentInputConnection ?: run {
            clearPredictions()
            return
        }
        closeDropdown()
        val before = ic.getTextBeforeCursor(64, 0)?.toString().orEmpty()
        val text = if (mode == InputMode.EN &&
            EnglishAutocorrect.shouldCapitalize(before)
        ) {
            prediction.replaceFirstChar { it.uppercase() }
        } else {
            prediction
        }
        val committed = if (mode == InputMode.EN && !text.endsWith(" ")) {
            "$text "
        } else {
            text
        }
        clearPredictions()
        ic.commitText(committed, 1)
        showPredictions(before + committed, mode)
    }

    private fun clearPredictions() {
        predictions = emptyList()
        predictionMode = null
    }

    /**
     * Ask the engine for next-word predictions for [context] (text
     * before the cursor, including the just-committed text) and show
     * them in the candidate bar in place of the toolbar. Never in
     * sensitive fields. Falls back to the normal bar/toolbar when the
     * engine has nothing to predict.
     */
    private fun showPredictions(context: String, mode: InputMode) {
        predictions = if (engine.isSensitiveField() || !engine.isReady ||
            context.isBlank()
        ) {
            emptyList()
        } else {
            try {
                engine.predictNext(context.takeLast(64), 8)
            } catch (e: Exception) {
                Log.w(TAG, "predictNext failed", e)
                emptyList()
            }
        }
        predictionMode = if (predictions.isEmpty()) null else mode
        if (predictions.isNotEmpty()) enSuggestions = emptyList()
        syncUiState(EngineOutput.empty(mode))
    }

    /** Items currently in the candidate bar, for the dropdown. */
    private data class BarItems(
        val items: List<CandidateItem>,
        val highlightedIndex: Int,
        val isPrediction: Boolean
    )

    private fun currentBarItems(): BarItems = when {
        predictions.isNotEmpty() -> BarItems(
            predictions.map { CandidateItem(it, "", null, 0.0, PREDICTION_KIND) },
            highlightedIndex = -1,
            isPrediction = true
        )
        engine.getMode() == InputMode.EN && lastOutput.preeditText.isNullOrEmpty() &&
            enSuggestions.isNotEmpty() -> BarItems(
            enSuggestions.map { CandidateItem(it, "", null, 0.0, EN_SUGGESTION_KIND) },
            highlightedIndex = 0,
            isPrediction = false
        )
        else -> BarItems(
            lastOutput.candidates,
            highlightedIndex = lastOutput.highlightedIndex,
            isPrediction = false
        )
    }

    /** Expand the full candidate/suggestion/prediction grid over the keyboard. */
    private fun openDropdown() {
        if (!::dropdownView.isInitialized || !::keyboardView.isInitialized) return
        val bar = currentBarItems()
        if (bar.items.isEmpty()) return
        if (drawerOpen) {
            drawerOpen = false
            drawerView.visibility = View.GONE
        }
        dropdownOpen = true
        keyboardView.visibility = View.GONE
        dropdownView.visibility = View.VISIBLE
        dropdownView.show(bar.items, bar.highlightedIndex, bar.isPrediction)
    }

    private fun closeDropdown() {
        dropdownOpen = false
        if (!::dropdownView.isInitialized) return
        dropdownView.visibility = View.GONE
        if (!drawerOpen && ::keyboardView.isInitialized) {
            keyboardView.visibility = View.VISIBLE
        }
    }

    private fun sendDpad(keyCode: Int) {
        recordTap(TapType.GESTURE)
        val ic = currentInputConnection ?: return
        ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, keyCode))
        ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, keyCode))
    }

    /** Globe key: next IME if the system offers switching, else the picker. */
    private fun switchKeyboard() {
        recordTap(TapType.GLOBE)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P &&
            shouldOfferSwitchingToNextInputMethod()
        ) {
            switchToNextInputMethod(false)
        } else {
            val imm = getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
            imm?.showInputMethodPicker()
        }
    }

    private fun handleModeToggle() {
        clearPredictions()
        closeDropdown()
        // Toggling drops the engine preedit; keep the typed text.
        if (!engine.isSensitiveField()) flushComposingText()
        val newMode = engine.toggleMode()
        recordTap(
            if (newMode == InputMode.ZH) TapType.MODE_SWITCH_ZH
            else TapType.MODE_SWITCH_EN
        )
        lastOutput = EngineOutput.empty(newMode)
        syncUiState(lastOutput)
    }

    private fun applyEngineOutput(output: EngineOutput) {
        val ic = currentInputConnection
        var predictionContext: String? = null
        if (ic != null) {
            if (!output.commitText.isNullOrEmpty()) {
                // A commit collapses the dropdown and replaces any
                // predictions that were showing.
                closeDropdown()
                clearPredictions()
                if (shouldPredictAfterCommit(output)) {
                    // Capture context before committing and build the
                    // post-commit context ourselves: the editor may not
                    // reflect the commit immediately, and its text
                    // before the cursor may still include the preedit.
                    val before = ic.getTextBeforeCursor(64, 0)?.toString().orEmpty()
                    val previousPreedit = lastOutput.preeditText.orEmpty()
                    val base = if (previousPreedit.isNotEmpty() &&
                        before.endsWith(previousPreedit)
                    ) {
                        before.dropLast(previousPreedit.length)
                    } else {
                        before
                    }
                    predictionContext = base + output.commitText
                }
                ic.commitText(output.commitText, 1)
            }
            val preedit = output.preeditText.orEmpty()
            if (preedit.isNotEmpty()) {
                ic.setComposingText(preedit, 1)
            } else if (output.commitText.isNullOrEmpty()) {
                // Composition cleared with nothing committed (e.g.
                // backspace deleted its last character): remove the
                // composing region. finishComposingText() would keep
                // the deleted text as committed text instead.
                ic.setComposingText("", 1)
            }
            // Else commitText above already replaced the composing
            // region; nothing further to finish.
        }
        if (predictionContext != null) {
            showPredictions(predictionContext, output.mode)
        } else {
            syncUiState(output)
        }
    }

    /**
     * Predict after a finished Chinese commit (candidate tap, space
     * selection, digit selection): composition over, committed text
     * contains Chinese. Raw pinyin commits and partial (still
     * composing) commits do not predict. Never in sensitive fields.
     */
    private fun shouldPredictAfterCommit(output: EngineOutput): Boolean {
        if (engine.isSensitiveField() || output.mode != InputMode.ZH) return false
        if (!output.preeditText.isNullOrEmpty()) return false
        val commit = output.commitText ?: return false
        return commit.any { it.code in 0x3400..0x9FFF }
    }

    private fun syncUiState(output: EngineOutput) {
        lastOutput = output
        // Predictions take precedence over English suggestions; any
        // other state (composing, typing, mode change) clears them.
        // Callers clear predictions before typing/backspace/toggle,
        // so reaching here with predictions means showPredictions
        // just produced them.
        if (predictions.isEmpty() || !output.preeditText.isNullOrEmpty()) {
            if (output.mode == InputMode.EN && output.preeditText.isNullOrEmpty()) {
                clearPredictions()
                refreshEnSuggestions()
            } else {
                clearPredictions()
                enSuggestions = emptyList()
            }
        }
        if (::candidateBar.isInitialized) {
            val bar = currentBarItems()
            candidateBar.update(
                mode = output.mode,
                preedit = output.preeditText,
                candidates = bar.items,
                highlightedIndex = bar.highlightedIndex,
                isPrediction = bar.isPrediction
            )
            if (dropdownOpen) {
                if (bar.items.isEmpty()) {
                    closeDropdown()
                } else if (::dropdownView.isInitialized) {
                    dropdownView.show(bar.items, bar.highlightedIndex, bar.isPrediction)
                }
            }
        }
        if (::bottomNavBar.isInitialized) {
            bottomNavBar.update(output.mode)
        }
        if (::keyboardView.isInitialized) {
            keyboardView.setInputMode(output.mode)
            keyboardView.enterLabel = EnterActionPolicy.label(
                fieldImeOptions, fieldActionLabel, output.mode
            )
            // Enlarge likely next-letter keys (candidate readings in
            // Chinese, completions in English); never in sensitive
            // fields, and not while predictions are showing.
            keyboardView.predictedNextLetters =
                if (engine.isSensitiveField() || predictions.isNotEmpty()) {
                    emptySet()
                } else {
                    PredictedNextLetters.forState(
                        mode = output.mode,
                        preedit = output.preeditText,
                        candidates = output.candidates,
                        enSuggestions = enSuggestions
                    )
                }
        }
    }

    /**
     * Hold-space voice typing: transcript commits as plain text;
     * partials show as composing text. Never in sensitive fields.
     */
    private fun startVoice() {
        if (engine.isSensitiveField() || fieldPad.isDigitPad) return
        val controller = voiceController ?: VoiceInputController(
            context = this,
            onTranscript = { text ->
                safe {
                    currentInputConnection?.commitText(text, 1)
                    clearPredictions()
                    syncUiState(EngineOutput.empty(engine.getMode()))
                }
            },
            onPartial = { text ->
                safe { currentInputConnection?.setComposingText(text, 1) }
            },
            onUnavailable = { reason ->
                safe {
                    val message = if (
                        reason == VoiceInputController.Reason.NO_PERMISSION
                    ) {
                        R.string.voice_no_permission
                    } else {
                        R.string.voice_unavailable
                    }
                    Toast.makeText(this, message, Toast.LENGTH_LONG).show()
                }
            },
            allowSystemRecognizer = { settings.allowSystemVoiceRecognizer }
        ).also { voiceController = it }
        controller.start(engine.getMode())
    }

    private fun handleToolbarAction(action: ToolbarAction) {
        recordTap(TapType.TOOLBAR)
        when (action) {
            ToolbarAction.CLIP, ToolbarAction.SNIP ->
                openDrawer(UtilityDrawerView.Tab.PASTE)
            ToolbarAction.EMOJI -> openDrawer(UtilityDrawerView.Tab.EMOJI)
            ToolbarAction.SETTINGS -> openSettings()
            ToolbarAction.AUTO -> {
                settings = settings.copy(autocorrect = !settings.autocorrect)
                KbSettings.save(this, settings)
                refreshToolbar()
            }
            ToolbarAction.ONE_HAND -> toggleOneHand()
            ToolbarAction.INCOGNITO -> toggleIncognito()
            ToolbarAction.FLOATING -> toggleFloating()
            ToolbarAction.CURSOR -> toggleCursorPanel()
            ToolbarAction.OCR -> openOcr()
            ToolbarAction.RESIZE -> {
                resizeBar.visibility =
                    if (resizeBar.visibility == View.VISIBLE) View.GONE
                    else View.VISIBLE
            }
        }
    }

    private fun showToolbarMore() {
        if (!::morePanel.isInitialized) return
        morePanel.visibility =
            if (morePanel.visibility == View.VISIBLE) View.GONE
            else View.VISIBLE
    }

    private fun refreshToolbar() {
        if (!::candidateBar.isInitialized) return
        val active = mutableSetOf<ToolbarAction>()
        if (settings.autocorrect) active += ToolbarAction.AUTO
        if (oneHandMode) active += ToolbarAction.ONE_HAND
        if (incognitoMode) active += ToolbarAction.INCOGNITO
        if (floatingMode) active += ToolbarAction.FLOATING
        candidateBar.setToolbarSlots(
            ToolbarConfig.parse(settings.toolbarSlots), active
        )
    }

    private fun sendKeyWithMeta(keyCode: Int, meta: Int) {
        val ic = currentInputConnection ?: return
        val now = android.os.SystemClock.uptimeMillis()
        ic.sendKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_DOWN, keyCode, 0, meta))
        ic.sendKeyEvent(KeyEvent(now, now, KeyEvent.ACTION_UP, keyCode, 0, meta))
    }

    /** Cursor D-pad replaces the keyboard; ABC returns (C24). */
    private fun toggleCursorPanel() {
        val show = cursorPanel.visibility != View.VISIBLE
        cursorPanel.visibility = if (show) View.VISIBLE else View.GONE
        keyboardView.visibility = if (show) View.GONE else View.VISIBLE
        if (show) {
            closeDrawer()
            closeDropdown()
            candidateBar.visibility = View.GONE
        } else if (!fieldPad.isDigitPad) {
            candidateBar.visibility = View.VISIBLE
        }
    }

    /** One-handed: dock the panel to the right at 82% width (C13). */
    private fun toggleOneHand() {
        oneHandMode = !oneHandMode
        val widthPx = resources.displayMetrics.widthPixels
        rootContainer.setPadding(
            if (oneHandMode) (widthPx * 0.18f).toInt() else 0,
            0, 0, rootContainer.paddingBottom
        )
        refreshToolbar()
    }

    /**
     * Incognito (C12): pauses clipboard recording and learning,
     * hides history/snippets, dark surface. User-chosen privacy.
     */
    private fun toggleIncognito() {
        incognitoMode = !incognitoMode
        engine.setSensitiveField(
            incognitoMode || PasswordFieldPolicy.isSensitiveField(
                currentInputEditorInfo
            )
        )
        if (::drawerView.isInitialized) {
            drawerView.setSensitiveField(incognitoMode)
        }
        val bg = if (incognitoMode) 0xFF14181D.toInt() else KeyboardTheme.BG_COLOR
        rootContainer.setBackgroundColor(bg)
        if (::keyboardView.isInitialized) keyboardView.setBackgroundColor(bg)
        clearPredictions()
        syncUiState(EngineOutput.empty(engine.getMode()))
        refreshToolbar()
    }

    /** Floating (C25): shrink and lift the IME window. */
    private fun toggleFloating() {
        floatingMode = !floatingMode
        try {
            val window = window?.window ?: return
            val params = window.attributes
            val metrics = resources.displayMetrics
            if (floatingMode) {
                params.width = (metrics.widthPixels * 0.85f).toInt()
                params.gravity = android.view.Gravity.BOTTOM or
                    android.view.Gravity.CENTER_HORIZONTAL
                params.y = (metrics.heightPixels * 0.08f).toInt()
            } else {
                params.width = android.view.WindowManager.LayoutParams.MATCH_PARENT
                params.gravity = android.view.Gravity.BOTTOM
                params.y = 0
            }
            window.attributes = params
        } catch (_: Throwable) {
            // Window manipulation is best-effort across OEMs.
        }
        refreshToolbar()
    }

    /** OCR (C27): helper activity, on-device recognition only. */
    private fun openOcr() {
        if (engine.isSensitiveField() || incognitoMode) return
        OcrActivity.onTextChosen = { text ->
            safe {
                currentInputConnection?.commitText(text, 1)
                clearPredictions()
                syncUiState(EngineOutput.empty(engine.getMode()))
            }
            OcrActivity.onTextChosen = null
        }
        try {
            startActivity(
                Intent(this, OcrActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        } catch (e: Exception) {
            Log.w(TAG, "OCR activity failed to open", e)
            Toast.makeText(this, R.string.ocr_unavailable, Toast.LENGTH_LONG)
                .show()
        }
    }

    private fun openDrawer(tab: UtilityDrawerView.Tab) {
        recordTap(TapType.TOOLBAR)
        closeDropdown()
        drawerOpen = true
        keyboardView.visibility = View.GONE
        drawerView.visibility = View.VISIBLE
        drawerView.setActiveTab(tab)
        safe { refreshDrawerTab(tab) }
    }

    private fun openSettings() {
        recordTap(TapType.SETTINGS_OPEN)
        try {
            startActivity(
                Intent(this, SettingsActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            )
        } catch (e: Exception) {
            Log.w(TAG, "settings activity failed to open", e)
        }
    }

    private fun applySettingsToEngine() {
        engine.setFuzzy(settings.fuzzy)
        engine.setPinyinScheme(settings.pinyinScheme)
        engine.setPageSize(settings.pageSize)
        engine.setStatsEnabled(settings.statsEnabled)
    }

    private fun applySettingsToViews() {
        refreshToolbar()
        // Landscape (C28): cap height so the app stays usable.
        val landscape = resources.configuration.orientation ==
            android.content.res.Configuration.ORIENTATION_LANDSCAPE
        keyboardView.heightPercent =
            if (landscape) minOf(settings.heightPercent, 85)
            else settings.heightPercent
        keyboardView.showNumberRow = settings.showNumberRow
        val heightPx = KeyboardTheme.dpToPx(
            this,
            KbSettings.BASE_HEIGHT_DP * settings.heightPercent / 100f *
                KeyboardLayout.totalRowWeight(settings.showNumberRow) / 4f
        ).toInt()
        drawerView.setContentHeightPx(heightPx)
        if (::dropdownView.isInitialized) dropdownView.setContentHeightPx(heightPx)
    }

    private fun toggleDrawer() {
        recordTap(TapType.DRAWER)
        if (drawerOpen) {
            safe { closeDrawer() }
        } else {
            closeDropdown()
            drawerOpen = true
            keyboardView.visibility = View.GONE
            drawerView.visibility = View.VISIBLE
            refreshDrawerTab(drawerView.getActiveTab())
        }
    }

    private fun closeDrawer() {
        if (!::drawerView.isInitialized) return
        drawerOpen = false
        drawerView.visibility = View.GONE
        if (!dropdownOpen && ::keyboardView.isInitialized) {
            keyboardView.visibility = View.VISIBLE
        }
    }

    private fun refreshDrawerTab(tab: UtilityDrawerView.Tab) {
        when (tab) {
            UtilityDrawerView.Tab.EMOJI -> drawerView.showEmojis(engine.getEmoji(null, "emoji"), isKaomoji = false)
            UtilityDrawerView.Tab.KAOMOJI -> drawerView.showEmojis(engine.getEmoji(null, "kaomoji"), isKaomoji = true)
            UtilityDrawerView.Tab.PASTE -> {
                clipboardHistory = ClipboardHistoryPolicy.prune(
                    clipboardHistory, System.currentTimeMillis(),
                    settings.clipboardAutoClear
                )
                drawerView.showPaste(engine.snippetList(), clipboardHistory)
            }
            UtilityDrawerView.Tab.STATS -> drawerView.showStats(engine.statsSummaryJson())
        }
    }

    /**
     * User-initiated export of the per-day aggregate counters via the
     * system share sheet. Nothing is uploaded by the IME itself (it has no
     * INTERNET permission); the user picks the destination app.
     */
    private fun exportStats() {
        val json = engine.statsSnapshotJson()
        val send = Intent(Intent.ACTION_SEND).apply {
            type = "application/json"
            putExtra(Intent.EXTRA_SUBJECT, getString(R.string.stats_export_title))
            putExtra(Intent.EXTRA_TEXT, json)
        }
        val chooser = Intent.createChooser(send, getString(R.string.export_stats)).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        try {
            startActivity(chooser)
        } catch (e: Exception) {
            Log.w(TAG, "stats export chooser failed", e)
        }
    }

    /**
     * Context for IME dialogs. On API 30+ the builder context's window
     * type must match the dialog window type: the service context is
     * TYPE_INPUT_METHOD (2011), so setting TYPE_INPUT_METHOD_DIALOG
     * (2012) on the dialog alone throws BadTokenException (emulator
     * run 52683711355, More overflow). Create a window context of the
     * dialog type instead; pre-30 keeps the old setType route.
     */
    private fun imeDialogContext(): Context =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val display = (getSystemService(Context.DISPLAY_SERVICE)
                as DisplayManager).getDisplay(Display.DEFAULT_DISPLAY)
            // Robolectric shadows do not implement window contexts;
            // fall back to the service context there (dialog still
            // shows in the shadow). Real devices take the window
            // context path above.
            try {
                createWindowContext(
                    display,
                    WindowManager.LayoutParams.TYPE_INPUT_METHOD_DIALOG,
                    null
                )
            } catch (_: Throwable) {
                this
            }
        } else {
            this
        }

    private fun imeDialog(builder: AlertDialog.Builder): AlertDialog {
        val dialog = builder.create()
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
            // IME windows need the input-method dialog type to show
            // above the keyboard.
            dialog.window?.setType(
                WindowManager.LayoutParams.TYPE_INPUT_METHOD_DIALOG
            )
        }
        return dialog
    }

    /**
     * Report destination settings. Endpoint/route/client key are entered
     * by the user after install and stored only in app-private
     * preferences; nothing is baked into the (public) build.
     */
    private fun showReportSettingsDialog() {
        val current = ReportSettings.load(this)
        val pad = KeyboardTheme.dpToPx(this, 16f).toInt()
        val endpointInput = EditText(this).apply {
            hint = getString(R.string.report_endpoint_hint)
            setSingleLine(true)
            setText(current.endpoint)
        }
        val routeInput = EditText(this).apply {
            hint = getString(R.string.report_route_hint)
            setSingleLine(true)
            setText(current.route)
        }
        val keyInput = EditText(this).apply {
            hint = getString(R.string.report_key_hint)
            setSingleLine(true)
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            setText(current.clientKey)
        }
        val form = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, 0)
            addView(TextView(this@KbInputMethodService).apply {
                text = getString(R.string.report_settings_note)
            })
            addView(endpointInput)
            addView(routeInput)
            addView(keyInput)
        }
        imeDialog(
            AlertDialog.Builder(imeDialogContext())
                .setTitle(R.string.report_settings)
                .setView(form)
                .setPositiveButton(R.string.save) { _, _ ->
                    ReportSettings.save(
                        this,
                        ReportSettings(
                            endpointInput.text.toString(),
                            routeInput.text.toString(),
                            keyInput.text.toString()
                        )
                    )
                }
                .setNegativeButton(R.string.cancel, null)
        ).show()
    }

    /**
     * User-initiated incident report: note + optional aggregate stats,
     * scrubbed on-device by the engine, POSTed only on explicit Send to
     * the user-configured destination.
     */
    private fun showReportDialog() {
        val settings = ReportSettings.load(this)
        if (!settings.isConfigured || settings.reportUrl() == null) {
            Toast.makeText(this, R.string.report_not_configured, Toast.LENGTH_LONG).show()
            safe { showReportSettingsDialog() }
            return
        }
        val pad = KeyboardTheme.dpToPx(this, 16f).toInt()
        val noteInput = EditText(this).apply {
            hint = getString(R.string.report_note_hint)
            minLines = 3
        }
        val includeStats = CheckBox(this).apply {
            text = getString(R.string.report_include_stats)
            isChecked = true
        }
        val form = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad, pad, 0)
            addView(noteInput)
            addView(includeStats)
        }
        imeDialog(
            AlertDialog.Builder(imeDialogContext())
                .setTitle(R.string.report_problem)
                .setView(form)
                .setPositiveButton(R.string.report_send) { _, _ ->
                    sendReport(settings, noteInput.text.toString(), includeStats.isChecked)
                }
                .setNegativeButton(R.string.cancel, null)
        ).show()
    }

    private fun sendReport(settings: ReportSettings, note: String, includeStats: Boolean) {
        val version = try {
            packageManager.getPackageInfo(packageName, 0).versionName ?: "0.1.0"
        } catch (_: Exception) {
            "0.1.0"
        }
        val bundle = engine.userReportJson(
            appVersion = version,
            timestamp = java.time.Instant.now().toString(),
            note = note,
            includeStats = includeStats,
            clientKey = settings.clientKey,
            endpoint = settings.endpoint,
            route = settings.route
        )
        Thread {
            val ok = IncidentReportSender.send(settings, bundle)
            android.os.Handler(mainLooper).post {
                Toast.makeText(
                    this,
                    if (ok) R.string.report_sent else R.string.report_failed,
                    Toast.LENGTH_LONG
                ).show()
            }
        }.start()
    }

    /**
     * Paste the current clipboard on explicit user tap only. The clip is read
     * here, committed immediately, and never cached, logged, or previewed;
     * sensitive-flagged clips get exactly the same no-preview treatment.
     */
    /**
     * Record the current clip into history. No classification: the
     * only gates are user-chosen privacy (incognito, sensitive
     * field). Reading can throw when this IME is not the default /
     * not foreground — then nothing is recorded.
     */
    private fun captureClipboard() {
        if (incognitoMode) return
        if (::engine.isInitialized && engine.isSensitiveField()) return
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE)
            as? ClipboardManager ?: return
        val clip = try {
            clipboard.primaryClip
        } catch (_: Throwable) {
            return
        } ?: return
        if (clip.itemCount == 0) return
        val text = clip.getItemAt(0).coerceToText(this)?.toString().orEmpty()
        if (text.isEmpty()) return
        // Source app's own sensitive flag (API 33+); stored with the
        // entry so the drawer can mask it until tapped. The keyboard
        // itself never classifies content.
        val sensitiveFlagged = try {
            clip.description?.extras?.getBoolean(
                android.content.ClipDescription.EXTRA_IS_SENSITIVE
            ) == true
        } catch (_: Throwable) {
            false
        }
        updateClipboardHistory(
            ClipboardHistoryPolicy.add(
                ClipboardHistoryPolicy.prune(
                    clipboardHistory, System.currentTimeMillis(),
                    settings.clipboardAutoClear
                ),
                text, System.currentTimeMillis(), clipboardNextId++,
                sensitiveFlagged
            )
        )
    }

    private fun updateClipboardHistory(entries: List<ClipboardEntry>) {
        clipboardHistory = entries
        // Fail-closed store: if encryption is unavailable the
        // history simply is not persisted, never plaintext.
        clipboardStore?.save(entries)
    }

    /** Test hook: current in-memory history (Robolectric tests). */
    internal fun clipboardHistoryForTest(): List<ClipboardEntry> =
        clipboardHistory

    private fun pasteCurrentClipboard() {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
        val clip = clipboard.primaryClip ?: return
        if (clip.itemCount == 0) return
        val text = clip.getItemAt(0).coerceToText(this)?.toString().orEmpty()
        if (text.isEmpty()) return
        currentInputConnection?.commitText(text, 1)
        clearPredictions()
        safe { closeDrawer() }
        syncUiState(EngineOutput.empty(engine.getMode()))
    }

    private fun clearClipboard() {
        val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            clipboard.clearPrimaryClip()
        } else {
            clipboard.setPrimaryClip(ClipData.newPlainText("", ""))
        }
    }

    /**
     * Copy the packaged dictionary into filesDir, replacing any stale
     * copy. Fast path: if the APK has not changed since the copy was
     * installed (recorded update time + size), skip entirely — the
     * dictionary is ~52MB and hashing/reading it on every service
     * start was slow and memory-heavy. Slow path streams the asset
     * to a temp file (never whole-file in memory), compares hashes
     * streamed, and renames only when different, so an updated
     * dict.bin in a new APK is never shadowed by an old copy.
     * Returns null (visible error state) if the asset is absent.
     */
    private fun ensureAssetDictionary(): String? {
        val target = File(filesDir, DICT_FILE_NAME)
        return try {
            val prefs = getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            val apkUpdated = try {
                packageManager.getPackageInfo(packageName, 0).lastUpdateTime
            } catch (_: Exception) {
                0L
            }
            if (target.exists() && target.length() > 0 &&
                apkUpdated != 0L &&
                prefs.getLong(KEY_DICT_APK_UPDATED, -1L) == apkUpdated &&
                prefs.getLong(KEY_DICT_SIZE, -1L) == target.length()
            ) {
                return target.absolutePath
            }
            val tmp = File(filesDir, "$DICT_FILE_NAME.tmp")
            val assetHash = assets.open(DICT_FILE_NAME).use { input ->
                tmp.outputStream().use { output ->
                    val digest = MessageDigest.getInstance("SHA-256")
                    val buffer = ByteArray(64 * 1024)
                    while (true) {
                        val read = input.read(buffer)
                        if (read < 0) break
                        digest.update(buffer, 0, read)
                        output.write(buffer, 0, read)
                    }
                    digest.digest()
                }
            }
            if (tmp.length() == 0L) {
                tmp.delete()
                Log.e(TAG, "Packaged dictionary asset is empty")
                return null
            }
            val upToDate = target.exists() && target.length() == tmp.length() &&
                sha256File(target).contentEquals(assetHash)
            if (upToDate) {
                tmp.delete()
            } else if (!tmp.renameTo(target)) {
                tmp.delete()
                Log.e(TAG, "Failed to install dictionary into filesDir")
                return null
            }
            prefs.edit()
                .putLong(KEY_DICT_APK_UPDATED, apkUpdated)
                .putLong(KEY_DICT_SIZE, target.length())
                .apply()
            target.absolutePath
        } catch (e: Exception) {
            Log.e(TAG, "Failed to load dictionary from assets", e)
            if (target.exists() && target.length() > 0) target.absolutePath else null
        }
    }

    private fun sha256File(file: File): ByteArray {
        val digest = MessageDigest.getInstance("SHA-256")
        file.inputStream().use { input ->
            val buffer = ByteArray(64 * 1024)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest()
    }

    companion object {
        private const val TAG = "KbIme"

        /**
         * Test-only engine factory (Robolectric). Null in production,
         * where the JNI engine is always constructed. Tests must
         * reset this to null afterwards.
         */
        internal var engineFactoryForTest: (() -> KeyboardEngine)? = null

        /**
         * Test-only handle to the live service instance, set in
         * [onCreate] and cleared in [onDestroy]. Emulator
         * instrumentation tests run in this process and use it to
         * call [resetForInstrumentationTest]; nothing in production
         * reads it. Public (not internal) because the androidTest
         * source set is a separate compilation.
         */
        @Volatile
        var instanceForTest: KbInputMethodService? = null

        /** Private SharedPreferences file for IME settings (see SettingsActivity). */
        const val PREFS_NAME = "kb_ime_prefs"

        /** Installed dictionary file in filesDir (asset of the same name). */
        private const val DICT_FILE_NAME = "dict.bin"
        private const val KEY_DICT_APK_UPDATED = "dict_apk_updated"
        private const val KEY_DICT_SIZE = "dict_size"
        private const val EN_SUGGESTION_KIND = -1
        private const val PREDICTION_KIND = -2
    }
}
