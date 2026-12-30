package com.kbime.android.ui

import android.content.Context
import android.util.AttributeSet
import android.view.Gravity
import android.widget.LinearLayout
import android.widget.TextView
import com.kbime.android.R

/**
 * Cursor-edit D-pad panel (screen C24). Spec: no Quick Action Bar
 * above the panel (the drawing's extra row is a deviation); the
 * candidate/toolbar row is replaced by this panel's own header in
 * the service layout. ABC returns to the keyboard.
 */
class CursorPanelView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0
) : LinearLayout(context, attrs, defStyleAttr) {

    interface Listener {
        fun onMove(dx: Int, dy: Int)
        fun onSelectToggle()
        fun onCopy()
        fun onCut()
        fun onPaste()
        fun onSelectAll()
        fun onHome()
        fun onEnd()
        fun onPageUp()
        fun onPageDown()
        fun onSpace()
        fun onBackspace()
        fun onClose()
    }

    var listener: Listener? = null
    var selecting: Boolean = false
        set(value) {
            field = value
            selectButton?.text = if (value) "Select ✓" else "Select"
        }

    private var selectButton: TextView? = null

    init {
        orientation = VERTICAL
        setBackgroundColor(KeyboardTheme.BG_COLOR)
        val pad = KeyboardTheme.dpToPx(context, 6f).toInt()
        setPadding(pad, pad, pad, pad)

        addView(row(
            button("Home") { listener?.onHome() },
            button("↑") { listener?.onMove(0, -1) },
            button("End") { listener?.onEnd() },
            button("PgUp") { listener?.onPageUp() }
        ))
        addView(row(
            button("←") { listener?.onMove(-1, 0) },
            button("↓") { listener?.onMove(0, 1) },
            button("→") { listener?.onMove(1, 0) },
            button("PgDn") { listener?.onPageDown() }
        ))
        selectButton = button("Select") { listener?.onSelectToggle() }
        addView(row(
            selectButton!!,
            button("Copy") { listener?.onCopy() },
            button("Cut") { listener?.onCut() },
            button("Paste") { listener?.onPaste() }
        ))
        addView(row(
            button("ABC") { listener?.onClose() },
            button("Select all") { listener?.onSelectAll() },
            button(context.getString(R.string.cursor_space)) { listener?.onSpace() },
            button("⌫") { listener?.onBackspace() }
        ))
    }

    private fun row(vararg views: TextView): LinearLayout {
        val row = LinearLayout(context).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        views.forEach { view ->
            row.addView(view, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        }
        return row
    }

    private fun button(label: String, onClick: () -> Unit): TextView {
        val padH = KeyboardTheme.dpToPx(context, 8f).toInt()
        val padV = KeyboardTheme.dpToPx(context, 12f).toInt()
        return TextView(context).apply {
            text = label
            contentDescription = label
            textSize = 15f
            gravity = Gravity.CENTER
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            setPadding(padH, padV, padH, padV)
            setOnClickListener { onClick() }
        }
    }
}
