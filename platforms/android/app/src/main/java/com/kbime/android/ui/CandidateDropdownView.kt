package com.kbime.android.ui

import android.content.Context
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
import android.util.AttributeSet
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import com.kbime.android.R
import com.kbime.android.model.CandidateItem

/**
 * Pure row-packing for the candidate dropdown: short items pack
 * 4–6 per row, longer words/phrases take proportionally more room,
 * and a very long item gets a row to itself. Returns rows of indices
 * into the input list so tap handling keeps global indices.
 */
object CandidateDropdownLayout {
    /** Row capacity in display-width units (a CJK glyph counts 2). */
    const val ROW_CAPACITY = 32

    /** Display width of [text]: wide (CJK etc.) code points count 2. */
    fun displayWidth(text: String): Int {
        var width = 0
        var i = 0
        while (i < text.length) {
            val cp = text.codePointAt(i)
            width += if (cp >= 0x1100) 2 else 1
            i += Character.charCount(cp)
        }
        return width
    }

    /** Width an item occupies in a row, including chip padding. */
    fun itemCost(text: String): Int =
        (displayWidth(text) + 4).coerceIn(6, ROW_CAPACITY)

    /** Greedily pack [texts] into rows of indices. */
    fun rows(texts: List<String>): List<List<Int>> {
        val rows = ArrayList<List<Int>>()
        var current = ArrayList<Int>()
        var used = 0
        texts.forEachIndexed { index, text ->
            val cost = itemCost(text)
            if (current.isNotEmpty() && used + cost > ROW_CAPACITY) {
                rows.add(current)
                current = ArrayList()
                used = 0
            }
            current.add(index)
            used += cost
        }
        if (current.isNotEmpty()) rows.add(current)
        return rows
    }
}

/**
 * Expanded candidate grid shown in place of the keyboard (same
 * height) when the candidate bar's expand (⌄) button is tapped.
 * Scrollable rows of chips packed by [CandidateDropdownLayout]; a
 * close (⌃) button in the header collapses back to the keyboard.
 * Tap indices are indices into the list passed to [show] — global
 * candidate indices for Chinese, suggestion/prediction indices for
 * English.
 */
class CandidateDropdownView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0
) : LinearLayout(context, attrs, defStyleAttr) {

    interface Listener {
        fun onCandidateClick(index: Int)
        fun onClose()
    }

    var listener: Listener? = null

    private val titleView: TextView
    private val contentContainer: LinearLayout

    init {
        orientation = VERTICAL
        setBackgroundColor(KeyboardTheme.BG_COLOR)
        // show() labels the dropdown "Candidates" / "Next-word
        // predictions"; without the flag a non-clickable container
        // is pruned from the accessibility tree and the label
        // never surfaces. Chips remain their own nodes.
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES

        val padH = KeyboardTheme.dpToPx(context, 12f).toInt()
        val padV = KeyboardTheme.dpToPx(context, 6f).toInt()

        val headerRow = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setBackgroundColor(KeyboardTheme.SURFACE_COLOR)
        }
        titleView = TextView(context).apply {
            text = context.getString(R.string.candidates)
            textSize = KeyboardTheme.SPECIAL_KEY_TEXT_SP
            setTextColor(KeyboardTheme.TEXT_SECONDARY_COLOR)
            gravity = Gravity.CENTER_VERTICAL
            setPadding(padH, padV, padH, padV)
        }
        headerRow.addView(titleView, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        val closeButton = TextView(context).apply {
            text = "⌃"
            contentDescription = context.getString(R.string.collapse_candidates)
            textSize = 22f
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            gravity = Gravity.CENTER
            val closePadH = KeyboardTheme.dpToPx(context, 16f).toInt()
            setPadding(closePadH, padV, closePadH, padV)
            setOnClickListener { listener?.onClose() }
        }
        headerRow.addView(closeButton)
        addView(headerRow, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT))

        val scrollView = ScrollView(context).apply {
            isVerticalScrollBarEnabled = false
        }
        contentContainer = LinearLayout(context).apply {
            orientation = VERTICAL
            setPadding(padH, padV, padH, padV)
        }
        scrollView.addView(contentContainer)
        addView(scrollView, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
    }

    /** Match the keyboard height so expanding doesn't jump. */
    fun setContentHeightPx(px: Int) {
        if (px > 0) {
            layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, px)
        }
    }

    fun show(
        candidates: List<CandidateItem>,
        highlightedIndex: Int,
        isPrediction: Boolean = false
    ) {
        titleView.text = context.getString(
            if (isPrediction) R.string.predictions else R.string.candidates
        )
        contentDescription = titleView.text
        contentContainer.removeAllViews()

        val chipPadH = KeyboardTheme.dpToPx(context, 10f).toInt()
        val chipPadV = KeyboardTheme.dpToPx(context, 9f).toInt()
        val gap = KeyboardTheme.dpToPx(context, 6f).toInt()
        val radius = KeyboardTheme.dpToPx(context, KeyboardTheme.KEY_RADIUS_DP)

        val texts = candidates.map { it.text }
        for (rowIndices in CandidateDropdownLayout.rows(texts)) {
            val row = LinearLayout(context).apply {
                orientation = HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            for (index in rowIndices) {
                val item = candidates[index]
                val isHighlighted = index == highlightedIndex
                val chip = TextView(context).apply {
                    text = item.text
                    textSize = KeyboardTheme.CANDIDATE_TEXT_SP
                    setTextColor(
                        when {
                            isHighlighted -> KeyboardTheme.ACCENT_COLOR
                            isPrediction -> KeyboardTheme.ACCENT_COLOR
                            else -> KeyboardTheme.TEXT_PRIMARY_COLOR
                        }
                    )
                    gravity = Gravity.CENTER
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                    setPadding(chipPadH, chipPadV, chipPadH, chipPadV)
                    background = GradientDrawable().apply {
                        setColor(
                            if (isHighlighted) KeyboardTheme.ACCENT_MUTED_COLOR
                            else KeyboardTheme.KEY_BG_COLOR
                        )
                        cornerRadius = radius
                        if (isHighlighted) {
                            setStroke(
                                KeyboardTheme.dpToPx(context, 1f).toInt(),
                                KeyboardTheme.ACCENT_COLOR
                            )
                        }
                    }
                    setOnClickListener { listener?.onCandidateClick(index) }
                }
                // Chip width share follows its packed cost, so rows
                // fill the width evenly like a flow grid.
                row.addView(
                    chip,
                    LayoutParams(0, LayoutParams.WRAP_CONTENT, CandidateDropdownLayout.itemCost(item.text).toFloat())
                        .apply {
                            marginEnd = gap
                            bottomMargin = gap
                        }
                )
            }
            // Pad a short final row so chip widths stay consistent.
            val usedCost = rowIndices.sumOf { CandidateDropdownLayout.itemCost(texts[it]) }
            val slack = CandidateDropdownLayout.ROW_CAPACITY - usedCost
            if (slack > 0 && rowIndices.size > 1) {
                row.addView(View(context), LayoutParams(0, 1, slack.toFloat()))
            }
            contentContainer.addView(
                row,
                LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
            )
        }
    }
}
