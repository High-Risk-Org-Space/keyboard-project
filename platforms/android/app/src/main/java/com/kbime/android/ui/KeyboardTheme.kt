package com.kbime.android.ui

import android.content.Context
import android.util.TypedValue

/**
 * Visual theme tokens following AGENTS.md:
 * - Signature accent `#99aebb`
 * - Minimum 12px/12sp font size on mobile
 */
object KeyboardTheme {
    const val ACCENT_COLOR = 0xFF99AEBB.toInt()
    const val ACCENT_MUTED_COLOR = 0x3399AEBB
    const val BG_COLOR = 0xFF181A1D.toInt()
    const val SURFACE_COLOR = 0xFF22252A.toInt()
    const val KEY_BG_COLOR = 0xFF2E3238.toInt()
    const val KEY_PRESSED_COLOR = 0xFF434952.toInt()
    const val KEY_SPECIAL_BG_COLOR = 0xFF25282E.toInt()
    const val TEXT_PRIMARY_COLOR = 0xFFF0F2F5.toInt()
    const val TEXT_SECONDARY_COLOR = 0xFF9AA2AE.toInt()
    const val DIVIDER_COLOR = 0xFF32363E.toInt()

    const val MIN_FONT_SIZE_SP = 12f
    const val PRIMARY_KEY_TEXT_SP = 18f
    const val SPECIAL_KEY_TEXT_SP = 14f
    const val FLICK_HINT_TEXT_SP = 12f
    const val CANDIDATE_TEXT_SP = 16f
    const val PREEDIT_TEXT_SP = 14f

    /**
     * Base keyboard height at 100%: four key rows of ~50dp each.
     * The optional number row adds a shorter row on top (see
     * KeyboardLayout.NUMBER_ROW_WEIGHT), so the default total with
     * the 46dp candidate/toolbar row is ~282dp; the height setting
     * (90..140%) scales the row height.
     */
    const val BASE_HEIGHT_DP = 200f

    /** Toolbar/candidate row slot height (they share the one row). */
    const val CANDIDATE_BAR_HEIGHT_DP = 46f

    /** Key corner radius. */
    const val KEY_RADIUS_DP = 7f

    fun spToPx(context: Context, sp: Float): Float {
        val clampedSp = maxOf(sp, MIN_FONT_SIZE_SP)
        return TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_SP,
            clampedSp,
            context.resources.displayMetrics
        )
    }

    fun dpToPx(context: Context, dp: Float): Float {
        return TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP,
            dp,
            context.resources.displayMetrics
        )
    }
}
