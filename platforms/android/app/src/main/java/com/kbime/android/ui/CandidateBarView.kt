package com.kbime.android.ui

import android.content.Context
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
import android.util.AttributeSet
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import com.kbime.android.R
import com.kbime.android.model.CandidateItem
import com.kbime.android.model.InputMode

/**
 * Top strip, one 46dp row: the 中/EN mode badge (left) and the
 * settings gear (right) are ALWAYS visible — mode switching and
 * settings must stay reachable while composing. Between them, the
 * toolbar buttons (clipboard, emoji drawer) show when idle, and
 * length-based candidate/suggestion/prediction chips plus an
 * expand (⌄) button replace them while typing: chips that do not
 * fully fit are hidden (overflow hidden, no fixed count, first
 * candidate always shown — see [ChipLayout]). (Previously the
 * whole toolbar hid under candidates/predictions, which in
 * practice meant it was almost never seen and settings was
 * unreachable from the keyboard.) The preedit line above the row
 * stays visible while composing.
 *
 * Candidate click indices are indices into the list passed to
 * [update] — for Chinese that is the full candidate list (global
 * indices, up to maxCandidates), for English the suggestion or
 * prediction list.
 */
class CandidateBarView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0
) : LinearLayout(context, attrs, defStyleAttr) {

    interface Listener {
        fun onCandidateClick(index: Int)
        fun onExpandCandidates()
        fun onToggleDrawer()
        fun onToggleMode()
        fun onOpenClipboard()
        fun onOpenSettings()

        /** Swipe down-left from the toolbar opens Clipboard (spec §1). */
        fun onSwipeOpenClipboard()

        /** Swipe down-right from the toolbar opens Snippets (spec §1). */
        fun onSwipeOpenSnippets()

        /** Quick Action Bar slot tap (spec §8). */
        fun onToolbarAction(action: ToolbarAction)

        /** Fixed More item: overflow with every action. */
        fun onToolbarMore()
    }

    var listener: Listener? = null

    private var swipeDownX = 0f
    private var swipeDownY = 0f
    private var swipeHandled = false

    override fun onInterceptTouchEvent(event: android.view.MotionEvent): Boolean {
        when (event.actionMasked) {
            android.view.MotionEvent.ACTION_DOWN -> {
                swipeDownX = event.x
                swipeDownY = event.y
                swipeHandled = false
            }
            android.view.MotionEvent.ACTION_MOVE -> {
                val dx = event.x - swipeDownX
                val dy = event.y - swipeDownY
                val dyThreshold = KeyboardTheme.dpToPx(context, 32f)
                val dxThreshold = KeyboardTheme.dpToPx(context, 24f)
                if (!swipeHandled && dy > dyThreshold &&
                    kotlin.math.abs(dx) > dxThreshold
                ) {
                    swipeHandled = true
                    if (dx < 0) listener?.onSwipeOpenClipboard()
                    else listener?.onSwipeOpenSnippets()
                    return true
                }
            }
        }
        return super.onInterceptTouchEvent(event)
    }

    private val preeditView: TextView
    private val toolbarButtons: LinearLayout
    private val candidateRowContainer: LinearLayout
    private val chipViewport: LinearLayout
    private val candidateRow: LinearLayout
    private val modeBadge: TextView

    init {
        orientation = VERTICAL
        setBackgroundColor(KeyboardTheme.SURFACE_COLOR)

        val padH = KeyboardTheme.dpToPx(context, 10f).toInt()
        val padV = KeyboardTheme.dpToPx(context, 4f).toInt()
        val rowHeightPx = KeyboardTheme.dpToPx(
            context, KeyboardTheme.CANDIDATE_BAR_HEIGHT_DP
        ).toInt()

        preeditView = TextView(context).apply {
            textSize = KeyboardTheme.PREEDIT_TEXT_SP
            setTextColor(KeyboardTheme.ACCENT_COLOR)
            setPadding(padH, padV, padH, 0)
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.START
            visibility = View.GONE
        }
        addView(preeditView, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        // One row: mode badge | toolbar buttons or candidates | gear.
        // Badge and gear never hide (see class doc).
        val topRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }

        modeBadge = TextView(context).apply {
            contentDescription = context.getString(R.string.toggle_mode)
            textSize = 15f
            gravity = Gravity.CENTER
            val badgePadH = KeyboardTheme.dpToPx(context, 14f).toInt()
            val badgePadV = KeyboardTheme.dpToPx(context, 5f).toInt()
            setPadding(badgePadH, badgePadV, badgePadH, badgePadV)
            background = GradientDrawable().apply {
                setColor(KeyboardTheme.ACCENT_MUTED_COLOR)
                cornerRadius = KeyboardTheme.dpToPx(context, 8f)
                setStroke(
                    KeyboardTheme.dpToPx(context, 1f).toInt(),
                    KeyboardTheme.ACCENT_COLOR
                )
            }
            setOnClickListener { listener?.onToggleMode() }
        }
        topRow.addView(modeBadge)

        toolbarButtons = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        rebuildToolbar(ToolbarConfig.DEFAULT_SLOTS, emptySet())
        topRow.addView(
            toolbarButtons,
            LayoutParams(0, LayoutParams.MATCH_PARENT, 1f)
        )

        // Candidate row: same slot, shown when items are present.
        candidateRowContainer = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            visibility = View.GONE
            // update() labels this container "Candidates" /
            // "Next-word predictions"; without the flag a
            // non-clickable container is pruned from the
            // accessibility tree and the label never surfaces.
            // Candidate items remain their own nodes.
            importantForAccessibility =
                View.IMPORTANT_FOR_ACCESSIBILITY_YES
        }
        // Not scrollable: chips that do not fit are hidden, the
        // chevron opens the full list (overflow-hidden spec).
        chipViewport = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        candidateRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        chipViewport.addView(candidateRow)
        // Overflow must re-apply when the viewport gets its width
        // (candidate container was GONE at previous layout, and a
        // same-bounds relayout may skip onLayout).
        chipViewport.addOnLayoutChangeListener { _, l, _, r, _, ol, _, orr, _ ->
            if (r - l != orr - ol) applyChipOverflow()
        }
        candidateRowContainer.addView(
            chipViewport,
            LayoutParams(0, LayoutParams.MATCH_PARENT, 1f)
        )
        val expandButton = TextView(context).apply {
            text = "⌄"
            contentDescription = context.getString(R.string.expand_candidates)
            textSize = 22f
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            gravity = Gravity.CENTER
            val expandPadH = KeyboardTheme.dpToPx(context, 14f).toInt()
            setPadding(expandPadH, padV, expandPadH, padV)
            setOnClickListener { listener?.onExpandCandidates() }
        }
        candidateRowContainer.addView(expandButton)
        topRow.addView(
            candidateRowContainer,
            LayoutParams(0, LayoutParams.MATCH_PARENT, 1f)
        )

        // Settings gear: always visible, even while composing.
        topRow.addView(toolbarButton("⚙", R.string.settings_title) {
            listener?.onOpenSettings()
        })
        addView(topRow, LayoutParams(LayoutParams.MATCH_PARENT, rowHeightPx))

        val divider = View(context).apply {
            setBackgroundColor(KeyboardTheme.DIVIDER_COLOR)
        }
        addView(divider, LayoutParams(LayoutParams.MATCH_PARENT, 1))
    }

    /**
     * Quick Action Bar: 5 customisable slots + fixed More. Active
     * toggles (Auto, 1-Hand, Incognito, Float) render highlighted.
     */
    fun setToolbarSlots(slots: List<ToolbarAction>, active: Set<ToolbarAction>) {
        rebuildToolbar(slots, active)
    }

    private fun rebuildToolbar(slots: List<ToolbarAction>, active: Set<ToolbarAction>) {
        toolbarButtons.removeAllViews()
        slots.take(ToolbarConfig.SLOT_COUNT).forEach { action ->
            toolbarButtons.addView(
                slotButton(action, action in active),
                LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f)
            )
        }
        val more = TextView(context).apply {
            text = "•••\nMore"
            contentDescription = "More actions"
            textSize = 11f
            gravity = Gravity.CENTER
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            setOnClickListener { listener?.onToolbarMore() }
        }
        toolbarButtons.addView(
            more,
            LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.MATCH_PARENT, 1f)
        )
    }

    private fun slotButton(action: ToolbarAction, isActive: Boolean): TextView {
        return TextView(context).apply {
            text = "${action.glyph}\n${action.label}"
            contentDescription = when (action) {
                ToolbarAction.CLIP -> context.getString(R.string.tab_paste)
                ToolbarAction.EMOJI -> context.getString(R.string.tab_emoji)
                ToolbarAction.SETTINGS -> context.getString(R.string.settings_title)
                else -> action.label
            }
            textSize = 11f
            gravity = Gravity.CENTER
            setTextColor(
                if (isActive) KeyboardTheme.ACCENT_COLOR
                else KeyboardTheme.TEXT_PRIMARY_COLOR
            )
            if (isActive) {
                background = GradientDrawable().apply {
                    setColor(KeyboardTheme.ACCENT_MUTED_COLOR)
                    cornerRadius = KeyboardTheme.dpToPx(context, 8f)
                }
            }
            setOnClickListener { listener?.onToolbarAction(action) }
        }
    }

    private fun toolbarButton(glyph: String, descriptionRes: Int, onClick: () -> Unit): TextView {
        val padH = KeyboardTheme.dpToPx(context, 12f).toInt()
        val padV = KeyboardTheme.dpToPx(context, 4f).toInt()
        return TextView(context).apply {
            text = glyph
            contentDescription = context.getString(descriptionRes)
            textSize = 17f
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            gravity = Gravity.CENTER
            setPadding(padH, padV, padH, padV)
            setOnClickListener { onClick() }
        }
    }

    /** "中/EN" with the current mode bold accent, the other dimmed. */
    private fun modeBadgeText(mode: InputMode): CharSequence {
        val zh = context.getString(R.string.mode_zh)
        val en = context.getString(R.string.mode_en)
        val label = "$zh/$en"
        val spannable = android.text.SpannableString(label)
        val activeRange = if (mode == InputMode.ZH) 0..zh.lastIndex
            else (zh.length + 1)..label.lastIndex
        val inactiveRange = if (mode == InputMode.ZH)
            (zh.length + 1)..label.lastIndex else 0..zh.lastIndex
        spannable.setSpan(
            android.text.style.ForegroundColorSpan(KeyboardTheme.ACCENT_COLOR),
            activeRange.first, activeRange.last + 1,
            android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
        )
        spannable.setSpan(
            android.text.style.StyleSpan(android.graphics.Typeface.BOLD),
            activeRange.first, activeRange.last + 1,
            android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
        )
        spannable.setSpan(
            android.text.style.ForegroundColorSpan(KeyboardTheme.TEXT_SECONDARY_COLOR),
            inactiveRange.first, inactiveRange.last + 1,
            android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
        )
        return spannable
    }

    /**
     * Show [candidates] (highlighting [highlightedIndex], or none when
     * negative) between the always-visible mode badge and settings
     * gear, or the toolbar buttons there when the list is empty. [isPrediction] marks next-word predictions, which are
     * styled distinctly and described as predictions.
     */
    fun update(
        mode: InputMode,
        preedit: String?,
        candidates: List<CandidateItem>,
        highlightedIndex: Int,
        isPrediction: Boolean = false
    ) {
        modeBadge.text = modeBadgeText(mode)

        if (!preedit.isNullOrEmpty()) {
            preeditView.text = preedit
            preeditView.visibility = View.VISIBLE
        } else {
            preeditView.visibility = View.GONE
        }

        val showingCandidates = ToolbarRowLogic.showingCandidates(candidates.size)
        toolbarButtons.visibility = if (showingCandidates) View.GONE else View.VISIBLE
        candidateRowContainer.visibility = if (showingCandidates) View.VISIBLE else View.GONE
        candidateRowContainer.contentDescription = context.getString(
            if (isPrediction) R.string.predictions else R.string.candidates
        )

        candidateRow.removeAllViews()
        val itemPadH = KeyboardTheme.dpToPx(context, 12f).toInt()
        val itemPadV = KeyboardTheme.dpToPx(context, 6f).toInt()
        val radius = KeyboardTheme.dpToPx(context, 6f)

        candidates.forEachIndexed { index, item ->
            val isHighlighted = index == highlightedIndex
            val tv = TextView(context).apply {
                text = item.text
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
                textSize = KeyboardTheme.CANDIDATE_TEXT_SP
                setTextColor(
                    when {
                        isHighlighted -> KeyboardTheme.ACCENT_COLOR
                        isPrediction -> KeyboardTheme.ACCENT_COLOR
                        else -> KeyboardTheme.TEXT_PRIMARY_COLOR
                    }
                )
                setPadding(itemPadH, itemPadV, itemPadH, itemPadV)
                gravity = Gravity.CENTER
                if (isHighlighted) {
                    background = GradientDrawable().apply {
                        setColor(KeyboardTheme.ACCENT_MUTED_COLOR)
                        cornerRadius = radius
                        setStroke(
                            KeyboardTheme.dpToPx(context, 1f).toInt(),
                            KeyboardTheme.ACCENT_COLOR
                        )
                    }
                }
                setOnClickListener { listener?.onCandidateClick(index) }
            }
            candidateRow.addView(
                tv,
                LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                    .apply {
                        marginEnd = KeyboardTheme.dpToPx(context, 4f).toInt()
                    }
            )
        }
        // Chip overflow depends on the laid-out width; re-apply on
        // every layout pass (rotation, resize, first show) and now
        // if the viewport already has a width (same-bounds relayout
        // may not re-run onLayout).
        requestLayout()
        if (chipViewport.width > 0) applyChipOverflow()
        post { applyChipOverflow() }
    }

    override fun onLayout(
        changed: Boolean, l: Int, t: Int, r: Int, b: Int
    ) {
        super.onLayout(changed, l, t, r, b)
        applyChipOverflow()
    }

    /**
     * Hide every chip from the first one that does not fully fit in
     * the candidate row's width. The first chip always stays; if it
     * alone is wider than the row it is capped and ellipsised.
     */
    private fun applyChipOverflow() {
        val count = candidateRow.childCount
        if (count == 0) return
        val available = chipViewport.width
        if (available <= 0) return
        val spacing = KeyboardTheme.dpToPx(context, 4f).toInt()
        val widths = (0 until count).map { i ->
            val child = candidateRow.getChildAt(i) as TextView
            val textWidth = child.paint.measureText(child.text.toString())
            (textWidth + child.paddingLeft + child.paddingRight).toInt()
        }
        val visible = ChipLayout.visibleCount(widths, available, spacing)
        for (i in 0 until count) {
            val child = candidateRow.getChildAt(i) as TextView
            child.visibility = if (i < visible) View.VISIBLE else View.GONE
            if (i == 0) {
                child.maxWidth = available
            }
        }
    }
}

/**
 * Which middle section of the top row shows. The mode badge and
 * settings gear are outside this decision: they are always visible
 * so zh/en switching and settings stay reachable mid-composition.
 */
object ToolbarRowLogic {
    fun showingCandidates(candidateCount: Int): Boolean = candidateCount > 0
    fun modeBadgeVisible(candidateCount: Int): Boolean = true
    fun settingsVisible(candidateCount: Int): Boolean = true
    fun toolbarButtonsVisible(candidateCount: Int): Boolean =
        !showingCandidates(candidateCount)
}
