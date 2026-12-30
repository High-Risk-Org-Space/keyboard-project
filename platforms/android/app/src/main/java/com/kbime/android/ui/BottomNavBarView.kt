package com.kbime.android.ui

import android.content.Context
import android.util.AttributeSet
import android.view.Gravity
import android.widget.LinearLayout
import android.widget.TextView
import com.kbime.android.R
import com.kbime.android.model.InputMode

/**
 * Bottom nav bar as drawn (2026-12-29 spec §5):
 * EN/ZH (hold IME) | middle placeholder | Hide.
 *
 * Tap the left element to toggle EN/ZH; hold it to switch IME.
 * The centre is a deliberately empty reserved slot — it renders
 * nothing functional until a use is chosen. Hide dismisses the
 * keyboard.
 */
class BottomNavBarView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0
) : LinearLayout(context, attrs, defStyleAttr) {

    interface Listener {
        fun onToggleMode()
        fun onSwitchKeyboard()
        fun onHideKeyboard()
    }

    var listener: Listener? = null

    private val modeView: TextView

    init {
        orientation = HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setBackgroundColor(KeyboardTheme.SURFACE_COLOR)
        val padH = KeyboardTheme.dpToPx(context, 14f).toInt()
        val padV = KeyboardTheme.dpToPx(context, 6f).toInt()

        modeView = TextView(context).apply {
            textSize = 14f
            gravity = Gravity.CENTER
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            setPadding(padH, padV, padH, padV)
            contentDescription = context.getString(R.string.bottom_nav_mode)
            setOnClickListener { listener?.onToggleMode() }
            setOnLongClickListener {
                listener?.onSwitchKeyboard()
                true
            }
        }
        addView(modeView)

        // Reserved centre slot: empty placeholder, no function yet.
        val placeholder = TextView(context).apply {
            text = ""
            contentDescription = null
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        addView(placeholder, LayoutParams(0, LayoutParams.MATCH_PARENT, 1f))

        val hideView = TextView(context).apply {
            text = context.getString(R.string.bottom_nav_hide)
            textSize = 14f
            gravity = Gravity.CENTER
            setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
            setPadding(padH, padV, padH, padV)
            contentDescription = context.getString(R.string.bottom_nav_hide)
            setOnClickListener { listener?.onHideKeyboard() }
        }
        addView(hideView)
    }

    fun update(mode: InputMode) {
        modeView.text = if (mode == InputMode.ZH) {
            "🌐 中文/EN (hold IME)"
        } else {
            "🌐 EN/中文 (hold IME)"
        }
    }
}
