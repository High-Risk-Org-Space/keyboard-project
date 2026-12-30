package com.kbime.android.ui

import android.app.AlertDialog
import android.content.Context
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
import android.util.AttributeSet
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.kbime.android.R
import com.kbime.android.clipboard.ClipboardEntry
import com.kbime.android.model.EmojiEntry
import com.kbime.android.model.SnippetEntry
import com.kbime.android.model.StatsSummaryParser

/**
 * Tabbed drawer for Emoji, Kaomoji, and Paste/snippets.
 *
 * Paste tab (spec §1): clipboard history (tap to paste, pin/unpin,
 * edit, select text, delete; unpinned auto-clear after 1 hour) plus
 * the separate snippets list. History is containment-secured by the
 * service; nothing is classified automatically. In sensitive
 * fields history and snippets are hidden and recording is paused.
 */
class UtilityDrawerView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0
) : LinearLayout(context, attrs, defStyleAttr) {

    enum class Tab { EMOJI, KAOMOJI, PASTE, STATS }

    interface Listener {
        fun onInsertText(text: String)
        fun onPasteClipboard()
        fun onClearClipboard()
        fun onPasteHistoryEntry(entry: ClipboardEntry)
        fun onPinHistoryEntry(entry: ClipboardEntry, pinned: Boolean)
        fun onEditHistoryEntry(entry: ClipboardEntry, text: String)
        fun onDeleteHistoryEntry(entry: ClipboardEntry)
        fun onClearUnpinnedHistory()
        fun onAddSnippet(trigger: String?, label: String, text: String)
        fun onDeleteSnippet(id: Long)
        fun onExportStats()
        fun onReportProblem()
        fun onReportSettings()
        fun onCloseDrawer()
        fun onTabSelected(tab: Tab)
        fun onEmojiCategory(category: String)
        fun onDrawerBackspace()
    }

    var listener: Listener? = null

    private var activeTab: Tab = Tab.EMOJI
    private var sensitiveField: Boolean = false

    /**
     * History entries the user has tapped to reveal. Entries the
     * copying app flagged EXTRA_IS_SENSITIVE render masked until
     * revealed here (user decision 2026-12-30); reveal is per
     * drawer session, never persisted.
     */
    private val revealedHistoryIds = mutableSetOf<Long>()

    private val tabViews = mutableMapOf<Tab, TextView>()
    private val contentContainer: LinearLayout
    private lateinit var scrollView: ScrollView

    init {
        orientation = VERTICAL
        setBackgroundColor(KeyboardTheme.BG_COLOR)

        val padH = KeyboardTheme.dpToPx(context, 12f).toInt()
        val padV = KeyboardTheme.dpToPx(context, 8f).toInt()

        val headerRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            setBackgroundColor(KeyboardTheme.SURFACE_COLOR)
            gravity = Gravity.CENTER_VERTICAL
        }

        listOf(
            Tab.EMOJI to R.string.tab_emoji,
            Tab.KAOMOJI to R.string.tab_kaomoji,
            Tab.PASTE to R.string.tab_paste,
            Tab.STATS to R.string.tab_stats
        ).forEach { (tab, titleRes) ->
            val title = context.getString(titleRes)
            val tv = TextView(context).apply {
                text = title
                contentDescription = title
                textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
                gravity = Gravity.CENTER
                setPadding(padH, padV, padH, padV)
                setOnClickListener {
                    activeTab = tab
                    updateTabStyles()
                    listener?.onTabSelected(tab)
                }
            }
            tabViews[tab] = tv
            headerRow.addView(tv, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        }

        val closeBtn = TextView(context).apply {
            text = "✕"
            contentDescription = context.getString(R.string.close)
            textSize = 16f
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            setPadding(padH, padV, padH, padV)
            setOnClickListener { listener?.onCloseDrawer() }
        }
        headerRow.addView(closeBtn)

        addView(headerRow, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        scrollView = ScrollView(context)
        contentContainer = LinearLayout(context).apply {
            orientation = VERTICAL
            setPadding(padH, padV, padH, padV)
        }
        scrollView.addView(contentContainer)
        addView(scrollView, LayoutParams(LayoutParams.MATCH_PARENT, KeyboardTheme.dpToPx(context, KeyboardTheme.BASE_HEIGHT_DP).toInt()))

        updateTabStyles()
    }

    fun getActiveTab(): Tab = activeTab

    fun setActiveTab(tab: Tab) {
        activeTab = tab
        updateTabStyles()
    }

    /** Match the keyboard height so toggling the drawer doesn't jump. */
    fun setContentHeightPx(px: Int) {
        if (::scrollView.isInitialized && px > 0) {
            scrollView.layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, px)
        }
    }

    fun setSensitiveField(sensitive: Boolean) {
        sensitiveField = sensitive
    }

    private fun updateTabStyles() {
        tabViews.forEach { (tab, tv) ->
            val selected = tab == activeTab
            tv.setTextColor(
                if (selected) KeyboardTheme.ACCENT_COLOR else KeyboardTheme.TEXT_SECONDARY_COLOR
            )
        }
    }

    fun showEmojis(entries: List<EmojiEntry>, isKaomoji: Boolean) {
        activeTab = if (isKaomoji) Tab.KAOMOJI else Tab.EMOJI
        updateTabStyles()
        contentContainer.removeAllViews()

        if (!isKaomoji) {
            // Category row (screen C23) + ABC return / backspace.
            val categories = LinearLayout(context).apply {
                orientation = HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            listOf("emoji" to "😀", "symbol" to "✦", "kaomoji" to "(^_^)")
                .forEach { (category, glyph) ->
                    categories.addView(TextView(context).apply {
                        text = glyph
                        contentDescription = "Emoji category $category"
                        textSize = 18f
                        gravity = Gravity.CENTER
                        setOnClickListener { listener?.onEmojiCategory(category) }
                    }, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
                }
            contentContainer.addView(categories)
            val footer = LinearLayout(context).apply {
                orientation = HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            footer.addView(makeActionButton("ABC") { listener?.onCloseDrawer() },
                LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            footer.addView(makeActionButton("⌫") { listener?.onDrawerBackspace() },
                LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            contentContainer.addView(footer)
        }

        val items = if (entries.isNotEmpty()) {
            entries.map { it.glyph }
        } else if (isKaomoji) {
            DEFAULT_KAOMOJI
        } else {
            DEFAULT_EMOJI
        }

        val cols = if (isKaomoji) 3 else 7
        val cellPad = KeyboardTheme.dpToPx(context, 6f).toInt()

        items.chunked(cols).forEach { rowItems ->
            val row = LinearLayout(context).apply {
                orientation = HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            for (item in rowItems) {
                val tv = TextView(context).apply {
                    text = item
                    textSize = if (isKaomoji) 14f else 22f
                    setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
                    gravity = Gravity.CENTER
                    setPadding(cellPad, cellPad, cellPad, cellPad)
                    setOnClickListener { listener?.onInsertText(item) }
                }
                row.addView(tv, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            }
            // Pad incomplete final row
            repeat(cols - rowItems.size) {
                row.addView(View(context), LayoutParams(0, 1, 1f))
            }
            contentContainer.addView(row, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
        }
    }

    /**
     * Paste tab: paste-current/clear actions, clipboard history,
     * then the separate snippets list.
     */
    fun showPaste(
        snippets: List<SnippetEntry>,
        history: List<ClipboardEntry> = emptyList()
    ) {
        activeTab = Tab.PASTE
        updateTabStyles()
        contentContainer.removeAllViews()

        val actionRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        actionRow.addView(
            makeActionButton(context.getString(R.string.paste_current)) {
                listener?.onPasteClipboard()
            },
            LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f)
        )
        actionRow.addView(
            makeActionButton(context.getString(R.string.clear_clipboard)) {
                listener?.onClearClipboard()
            },
            LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f)
        )
        contentContainer.addView(
            actionRow,
            LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = KeyboardTheme.dpToPx(context, 8f).toInt()
            }
        )

        if (sensitiveField) {
            contentContainer.addView(makeMessageView(context.getString(R.string.snippets_hidden_sensitive)))
            return
        }

        contentContainer.addView(makeSectionTitle(R.string.clipboard_history))
        if (history.isEmpty()) {
            contentContainer.addView(
                makeMessageView(context.getString(R.string.clipboard_history_empty))
            )
        } else {
            history.forEach { entry ->
                contentContainer.addView(makeHistoryRow(entry))
            }
            contentContainer.addView(
                makeActionButton(context.getString(R.string.clipboard_clear_unpinned)) {
                    listener?.onClearUnpinnedHistory()
                },
                LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
                    bottomMargin = KeyboardTheme.dpToPx(context, 8f).toInt()
                }
            )
        }

        contentContainer.addView(makeSectionTitle(R.string.snippets_section))

        contentContainer.addView(
            makeActionButton(context.getString(R.string.add_snippet)) { showAddSnippetDialog() },
            LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = KeyboardTheme.dpToPx(context, 8f).toInt()
            }
        )

        if (snippets.isEmpty()) {
            contentContainer.addView(makeMessageView(context.getString(R.string.snippets_empty)))
            return
        }

        snippets.forEach { entry ->
            contentContainer.addView(makeSnippetRow(entry))
        }
    }

    /**
     * Stats tab: derived usefulness metrics from the local aggregate
     * counters (top-1 rate, corrections, rank distribution, ...). The
     * counters contain no typed text; export is user-initiated sharing of
     * the per-day JSON, handled by the service.
     */
    fun showStats(summaryJson: String) {
        activeTab = Tab.STATS
        updateTabStyles()
        contentContainer.removeAllViews()

        contentContainer.addView(
            makeActionButton(context.getString(R.string.export_stats)) {
                listener?.onExportStats()
            },
            LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = KeyboardTheme.dpToPx(context, 8f).toInt()
            }
        )
        val reportRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        reportRow.addView(
            makeActionButton(context.getString(R.string.report_problem)) {
                listener?.onReportProblem()
            },
            LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f)
        )
        reportRow.addView(
            makeActionButton(context.getString(R.string.report_settings)) {
                listener?.onReportSettings()
            },
            LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f)
        )
        contentContainer.addView(
            reportRow,
            LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = KeyboardTheme.dpToPx(context, 8f).toInt()
            }
        )
        contentContainer.addView(makeMessageView(context.getString(R.string.stats_note)).apply {
            gravity = Gravity.START
            setPadding(0, 0, 0, KeyboardTheme.dpToPx(context, 8f).toInt())
        })

        val windows = StatsSummaryParser.parse(summaryJson)
            .filter { it.label != "retained" }
        if (windows.isEmpty() || windows.all { it.commitsZh + it.commitsEn == 0L }) {
            contentContainer.addView(makeMessageView(context.getString(R.string.stats_empty)))
            return
        }
        windows.forEach { window ->
            contentContainer.addView(TextView(context).apply {
                text = "${window.title}  (${window.daysWithData} day(s) with data)"
                textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
                setTextColor(KeyboardTheme.ACCENT_COLOR)
                setPadding(0, KeyboardTheme.dpToPx(context, 8f).toInt(), 0,
                    KeyboardTheme.dpToPx(context, 4f).toInt())
            })
            window.rows().forEach { (label, value) ->
                val row = LinearLayout(context).apply {
                    orientation = HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                }
                row.addView(TextView(context).apply {
                    text = label
                    textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
                    setTextColor(KeyboardTheme.TEXT_SECONDARY_COLOR)
                }, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
                row.addView(TextView(context).apply {
                    text = value
                    textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
                    setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
                    gravity = Gravity.END
                })
                contentContainer.addView(row,
                    LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))
            }
        }
    }

    private fun makeSectionTitle(res: Int): TextView = TextView(context).apply {
        text = context.getString(res)
        textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
        setTextColor(KeyboardTheme.ACCENT_COLOR)
        setPadding(0, KeyboardTheme.dpToPx(context, 8f).toInt(), 0,
            KeyboardTheme.dpToPx(context, 6f).toInt())
    }

    private fun isMasked(entry: ClipboardEntry): Boolean =
        entry.sensitiveFlagged && entry.id !in revealedHistoryIds

    private fun displayText(entry: ClipboardEntry): String =
        if (isMasked(entry)) {
            context.getString(R.string.clipboard_masked_tap_to_reveal)
        } else {
            entry.text
        }

    /** Re-render one history row in place after reveal. */
    private fun refreshHistoryRow(entry: ClipboardEntry) {
        val row = contentContainer.findViewWithTag<View>(entry.id)
            as? LinearLayout ?: return
        (row.getChildAt(0) as? TextView)?.text = displayText(entry)
    }

    private fun makeHistoryRow(entry: ClipboardEntry): View {
        val padH = KeyboardTheme.dpToPx(context, 10f).toInt()
        val padV = KeyboardTheme.dpToPx(context, 10f).toInt()
        val radius = KeyboardTheme.dpToPx(context, 6f)
        val row = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = GradientDrawable().apply {
                setColor(KeyboardTheme.KEY_BG_COLOR)
                cornerRadius = radius
            }
            setPadding(padH, padV, padH, padV)
            setOnClickListener {
                if (isMasked(entry)) {
                    // First tap only reveals; paste needs a second,
                    // explicit tap on the revealed text.
                    revealedHistoryIds.add(entry.id)
                    refreshHistoryRow(entry)
                } else {
                    listener?.onPasteHistoryEntry(entry)
                }
            }
            setOnLongClickListener {
                if (isMasked(entry)) {
                    revealedHistoryIds.add(entry.id)
                    refreshHistoryRow(entry)
                } else {
                    showHistoryMenu(entry)
                }
                true
            }
        }
        row.tag = entry.id
        row.addView(TextView(context).apply {
            text = displayText(entry)
            textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
        }, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        row.addView(TextView(context).apply {
            text = if (entry.pinned) "📌" else "📍"
            contentDescription = context.getString(
                if (entry.pinned) R.string.clipboard_unpin else R.string.clipboard_pin
            )
            textSize = 16f
            setPadding(padH, padV, padH, padV)
            setOnClickListener { listener?.onPinHistoryEntry(entry, !entry.pinned) }
        })
        row.addView(TextView(context).apply {
            text = "✕"
            contentDescription = context.getString(R.string.clipboard_delete)
            textSize = 16f
            setTextColor(KeyboardTheme.TEXT_SECONDARY_COLOR)
            setPadding(padH, padV, padH, padV)
            setOnClickListener { listener?.onDeleteHistoryEntry(entry) }
        })
        row.layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
            bottomMargin = KeyboardTheme.dpToPx(context, 6f).toInt()
        }
        return row
    }

    /** Long-press menu: pin/unpin, edit, select text, delete. */
    private fun showHistoryMenu(entry: ClipboardEntry) {
        val items = arrayOf(
            context.getString(
                if (entry.pinned) R.string.clipboard_unpin else R.string.clipboard_pin
            ),
            context.getString(R.string.clipboard_edit),
            context.getString(R.string.clipboard_select_text),
            context.getString(R.string.clipboard_delete)
        )
        val dialog = AlertDialog.Builder(context)
            .setItems(items) { _, which ->
                when (which) {
                    0 -> listener?.onPinHistoryEntry(entry, !entry.pinned)
                    1 -> showEditHistoryDialog(entry)
                    2 -> showSelectTextDialog(entry)
                    3 -> listener?.onDeleteHistoryEntry(entry)
                }
            }
            .create()
        dialog.window?.setType(WindowManager.LayoutParams.TYPE_INPUT_METHOD_DIALOG)
        dialog.show()
    }

    private fun showEditHistoryDialog(entry: ClipboardEntry) {
        val pad = KeyboardTheme.dpToPx(context, 16f).toInt()
        val input = EditText(context).apply {
            setText(entry.text)
            setSelection(entry.text.length)
        }
        val form = LinearLayout(context).apply {
            orientation = VERTICAL
            setPadding(pad, pad, pad, 0)
            addView(input)
        }
        val dialog = AlertDialog.Builder(context)
            .setTitle(R.string.clipboard_edit)
            .setView(form)
            .setPositiveButton(R.string.save) { _, _ ->
                listener?.onEditHistoryEntry(entry, input.text.toString())
            }
            .setNegativeButton(R.string.cancel, null)
            .create()
        dialog.window?.setType(WindowManager.LayoutParams.TYPE_INPUT_METHOD_DIALOG)
        dialog.show()
    }

    private fun showSelectTextDialog(entry: ClipboardEntry) {
        val pad = KeyboardTheme.dpToPx(context, 16f).toInt()
        val view = TextView(context).apply {
            text = entry.text
            textSize = 15f
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            setTextIsSelectable(true)
            setPadding(pad, pad, pad, pad)
        }
        val dialog = AlertDialog.Builder(context)
            .setTitle(R.string.clipboard_select_text)
            .setView(ScrollView(context).apply { addView(view) })
            .setPositiveButton(R.string.close, null)
            .create()
        dialog.window?.setType(WindowManager.LayoutParams.TYPE_INPUT_METHOD_DIALOG)
        dialog.show()
    }

    private fun makeSnippetRow(entry: SnippetEntry): View {
        val padH = KeyboardTheme.dpToPx(context, 10f).toInt()
        val padV = KeyboardTheme.dpToPx(context, 10f).toInt()
        val radius = KeyboardTheme.dpToPx(context, 6f)

        val row = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            background = GradientDrawable().apply {
                setColor(KeyboardTheme.KEY_BG_COLOR)
                cornerRadius = radius
            }
            setPadding(padH, padV, padH, padV)
            setOnClickListener { listener?.onInsertText(entry.text) }
        }

        val labels = LinearLayout(context).apply { orientation = VERTICAL }
        val title = if (entry.trigger.isNullOrBlank()) {
            entry.label
        } else {
            "${entry.label}  (${entry.trigger})"
        }
        labels.addView(TextView(context).apply {
            text = title
            textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
            setTextColor(KeyboardTheme.ACCENT_COLOR)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.END
        })
        labels.addView(TextView(context).apply {
            text = entry.text
            textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
        })
        row.addView(labels, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))

        row.addView(TextView(context).apply {
            text = "✕"
            contentDescription = context.getString(R.string.delete_snippet)
            textSize = 16f
            setTextColor(KeyboardTheme.TEXT_SECONDARY_COLOR)
            setPadding(padH, padV, padH, padV)
            setOnClickListener { listener?.onDeleteSnippet(entry.id) }
        })

        row.layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply {
            bottomMargin = KeyboardTheme.dpToPx(context, 6f).toInt()
        }
        return row
    }

    private fun showAddSnippetDialog() {
        val pad = KeyboardTheme.dpToPx(context, 16f).toInt()
        val triggerInput = EditText(context).apply {
            hint = context.getString(R.string.snippet_trigger_hint)
            setSingleLine(true)
        }
        val labelInput = EditText(context).apply {
            hint = context.getString(R.string.snippet_label_hint)
            setSingleLine(true)
        }
        val textInput = EditText(context).apply {
            hint = context.getString(R.string.snippet_text_hint)
        }
        val form = LinearLayout(context).apply {
            orientation = VERTICAL
            setPadding(pad, pad, pad, 0)
            addView(triggerInput)
            addView(labelInput)
            addView(textInput)
        }

        val dialog = AlertDialog.Builder(context)
            .setTitle(R.string.add_snippet)
            .setView(form)
            .setPositiveButton(R.string.save) { _, _ ->
                val label = labelInput.text.toString().trim()
                val text = textInput.text.toString()
                if (label.isNotEmpty() && text.isNotEmpty()) {
                    listener?.onAddSnippet(
                        triggerInput.text.toString().trim().takeIf { it.isNotEmpty() },
                        label,
                        text
                    )
                }
            }
            .setNegativeButton(R.string.cancel, null)
            .create()
        // IME windows need the input-method dialog type to show above the keyboard.
        dialog.window?.setType(WindowManager.LayoutParams.TYPE_INPUT_METHOD_DIALOG)
        dialog.show()
    }

    private fun makeActionButton(label: String, onClick: () -> Unit): TextView {
        val padH = KeyboardTheme.dpToPx(context, 10f).toInt()
        val padV = KeyboardTheme.dpToPx(context, 10f).toInt()
        val radius = KeyboardTheme.dpToPx(context, 6f)
        return TextView(context).apply {
            text = label
            contentDescription = label
            textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
            setTextColor(KeyboardTheme.ACCENT_COLOR)
            gravity = Gravity.CENTER
            setPadding(padH, padV, padH, padV)
            background = GradientDrawable().apply {
                setColor(KeyboardTheme.KEY_BG_COLOR)
                cornerRadius = radius
            }
            setOnClickListener { onClick() }
        }
    }

    private fun makeMessageView(msg: String): TextView {
        return TextView(context).apply {
            text = msg
            textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
            setTextColor(KeyboardTheme.TEXT_SECONDARY_COLOR)
            gravity = Gravity.CENTER
            setPadding(0, KeyboardTheme.dpToPx(context, 32f).toInt(), 0, 0)
        }
    }

    companion object {
        private val DEFAULT_EMOJI = listOf(
            "😀", "😂", "🥹", "😊", "😍", "🤔", "😎",
            "😭", "😤", "👍", "👎", "👏", "🙏", "🎉",
            "❤️", "🔥", "✨", "💯", "🚀", "☕", "🌙"
        )
        private val DEFAULT_KAOMOJI = listOf(
            "(^_^)", "(>_<)", "(T_T)",
            "¯\\_(ツ)_/¯", "(づ｡◕‿‿◕｡)づ", "(╯°□°)╯︵ ┻━┻",
            "(•‿•)", "(¬_¬)", "(*^▽^*)"
        )
    }
}
