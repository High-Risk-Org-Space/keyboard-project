package com.kbime.android.ui

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.os.Handler
import android.os.Looper
import android.util.AttributeSet
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import com.kbime.android.R
import com.kbime.android.model.InputMode
import kotlin.math.abs

/**
 * Low-latency custom Canvas QWERTY keyboard view with gesture/flick support.
 *
 * - Flick up on letter keys to commit secondary digit/symbol (`flickUpLabel`);
 *   long-press (~350ms) commits the same symbol for discoverability.
 *   Long-press comma/period opens a symbol palette grid instead:
 *   slide to highlight, release (or tap) to commit.
 * - Hold-and-slide on the spacebar moves the text cursor
 *   (horizontal per ~12dp, vertical for line up/down).
 * - Optional dedicated number row above QWERTY.
 * - Predicted next letters get enlarged touch targets (weighted hit
 *   test) and an accent tint, with no geometry change.
 * - Swipe left on Backspace to clear composition / delete word.
 * - Minimum 12sp font size enforced across all labels.
 */
class QwertyKeyboardView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0
) : View(context, attrs, defStyleAttr) {

    interface Listener {
        fun onCharKey(charText: String)
        fun onBackspace(clearCompositionOrWord: Boolean)
        fun onEnter()
        fun onSpace()
        fun onShiftToggle()
        fun onModeToggle()
        fun onSpaceSwipe(direction: Int)
        fun onSpaceVerticalSwipe(direction: Int)
        fun onSwitchKeyboard()

        /** Stationary spacebar hold reached the voice threshold. */
        fun onVoiceStart()

        /** Spacebar released (or cancelled) after voice started. */
        fun onVoiceStop(cancelled: Boolean)
    }

    var listener: Listener? = null

    /**
     * Keyboard height as a percentage of the 200dp base (four ~50dp
     * rows at 100%, plus the shorter number row when shown). The
     * service sets this from the user's height preference.
     */
    var heightPercent: Int = 100
        set(value) {
            val clamped = value.coerceIn(90, 140)
            if (field != clamped) {
                field = clamped
                requestLayout()
            }
        }

    /** Dedicated 1-0 row above QWERTY (alpha layer only). */
    var showNumberRow: Boolean = true
        set(value) {
            if (field != value) {
                field = value
                rebuildKeyBoxes()
                requestLayout()
                invalidate()
            }
        }

    /**
     * Likely next letters (lowercase): enlarged touch targets via
     * the weighted hit test plus an accent tint. Geometry is
     * unchanged, so there is no layout jitter while typing.
     */
    var predictedNextLetters: Set<Char> = emptySet()
        set(value) {
            if (field != value) {
                field = value
                invalidate()
            }
        }

    private var mode: InputMode = InputMode.ZH
    private var layer: KeyboardLayer = KeyboardLayer.ALPHA

    /** Back to the alpha layer (new input field / test reset). */
    fun resetLayer() {
        if (layer != KeyboardLayer.ALPHA) {
            layer = KeyboardLayer.ALPHA
            closePalette()
            rebuildKeyBoxes()
            invalidate()
        }
    }

    /** Field-declared pad (spec §6); NONE = normal QWERTY layers. */
    var padKind: PadKind = PadKind.NONE
        set(value) {
            if (field != value) {
                field = value
                closePalette()
                rebuildKeyBoxes()
                invalidate()
            }
        }
    var padDecimalSeparator: String = "."
    var padDecimalAllowed: Boolean = true
    var padSignedAllowed: Boolean = false

    /** Enter/action key label from imeOptions (spec §6). */
    var enterLabel: String = "Return"
        set(value) {
            if (field != value) {
                field = value
                rebuildKeyBoxes()
                invalidate()
            }
        }
    private var shifted: Boolean = false

    private data class KeyBox(val spec: KeySpec, val rect: RectF)

    private var keyBoxes: List<KeyBox> = emptyList()
    private var activePointerId: Int = MotionEvent.INVALID_POINTER_ID
    private var pressedKey: KeyBox? = null
    private var downX: Float = 0f
    private var downY: Float = 0f
    private var flickTriggered: Boolean = false
    private var longPressTriggered: Boolean = false
    private var downTimeMs: Long = 0L
    private var maxMovePx: Float = 0f

    // Symbol palette (long-press comma/period) state.
    private var paletteOpen: Boolean = false
    private var paletteHighlight: Int = -1
    /** The finger that opened the palette is still down (slide-to-pick). */
    private var paletteTouchActive: Boolean = false
    /** A later tap is picking from the open palette. */
    private var palettePicking: Boolean = false
    private var paletteMoved: Boolean = false

    // Spacebar hold-and-slide cursor state.
    private var cursorModeEngaged: Boolean = false
    private var voiceModeEngaged: Boolean = false
    private var cursorStepsX: Int = 0
    private var cursorStepsY: Int = 0

    private val repeatHandler = Handler(Looper.getMainLooper())
    private val backspaceRepeatRunnable = object : Runnable {
        override fun run() {
            if (pressedKey?.spec?.action == KeyAction.BACKSPACE) {
                listener?.onBackspace(clearCompositionOrWord = false)
                repeatHandler.postDelayed(this, 55L)
            }
        }
    }

    private val longPressRunnable = Runnable {
        val key = pressedKey ?: return@Runnable
        val symbol = key.spec.flickUpLabel ?: return@Runnable
        if (!LongPressPolicy.shouldCommit(
                downTimeMs, android.os.SystemClock.uptimeMillis(),
                maxMovePx, longPressSlopPx, longPressTriggered || flickTriggered
            )
        ) {
            return@Runnable
        }
        longPressTriggered = true
        performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        if (key.spec.action == KeyAction.COMMA ||
            key.spec.action == KeyAction.PERIOD
        ) {
            // Long-press punctuation expands to the symbol palette;
            // slide to highlight, release/tap to commit.
            paletteOpen = true
            paletteTouchActive = true
            palettePicking = false
            paletteMoved = false
            paletteHighlight = SymbolPalette.symbols(mode)
                .indexOf(key.spec.tapText).coerceAtLeast(0)
        } else {
            commitFlickLabel(symbol)
        }
        pressedKey = null
        invalidate()
    }

    private val spaceHoldRunnable = Runnable {
        // Stationary hold -> voice typing (spec §2). A slide beyond
        // the engage distance before this fires cancels the runnable
        // and engages cursor mode instead; drift within the slop
        // still counts as stationary.
        if (pressedKey?.spec?.action == KeyAction.SPACE &&
            !flickTriggered && !longPressTriggered && !cursorModeEngaged &&
            maxMovePx <= slideEngagePx
        ) {
            voiceModeEngaged = true
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            listener?.onVoiceStart()
            invalidate()
        }
    }

    private val keyRadius = KeyboardTheme.dpToPx(context, KeyboardTheme.KEY_RADIUS_DP)
    private val keyHPad = KeyboardTheme.dpToPx(context, 3f)
    private val keyVPad = KeyboardTheme.dpToPx(context, 4f)
    private val flickThresholdPx = KeyboardTheme.dpToPx(context, 28f)
    private val swipeThresholdPx = KeyboardTheme.dpToPx(context, 36f)
    private val longPressSlopPx = KeyboardTheme.dpToPx(context, 12f)
    private val cursorStepPx = KeyboardTheme.dpToPx(context, SpaceCursorPolicy.STEP_DP)
    private val slideEngagePx =
        KeyboardTheme.dpToPx(context, SpaceGesturePolicy.SLIDE_ENGAGE_DP)

    private val keyBgPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
    }
    private val accentStrokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = KeyboardTheme.dpToPx(context, 1.5f)
        color = KeyboardTheme.ACCENT_COLOR
    }
    private val primaryTextPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = KeyboardTheme.TEXT_PRIMARY_COLOR
        textAlign = Paint.Align.CENTER
        textSize = KeyboardTheme.spToPx(context, KeyboardTheme.PRIMARY_KEY_TEXT_SP)
    }
    private val specialTextPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = KeyboardTheme.TEXT_PRIMARY_COLOR
        textAlign = Paint.Align.CENTER
        textSize = KeyboardTheme.spToPx(context, KeyboardTheme.SPECIAL_KEY_TEXT_SP)
    }
    private val predictedTextPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = KeyboardTheme.ACCENT_COLOR
        textAlign = Paint.Align.CENTER
        textSize = KeyboardTheme.spToPx(
            context, KeyboardTheme.PRIMARY_KEY_TEXT_SP * 1.15f
        )
        isFakeBoldText = true
    }
    private val flickHintPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = KeyboardTheme.TEXT_SECONDARY_COLOR
        textAlign = Paint.Align.RIGHT
        textSize = KeyboardTheme.spToPx(context, KeyboardTheme.FLICK_HINT_TEXT_SP)
    }

    init {
        setBackgroundColor(KeyboardTheme.BG_COLOR)
        isHapticFeedbackEnabled = true
        // The keys are canvas-drawn (no per-key nodes), but the
        // keyboard as a whole must exist in the accessibility tree:
        // a plain non-clickable View with no content description is
        // pruned under IMPORTANT_FOR_ACCESSIBILITY_AUTO, which made
        // the showing keyboard invisible to TalkBack and to
        // UIAutomator (emulator tests could not find the view at
        // all). One labelled node for the whole keyboard, matching
        // the candidate bar's labelled controls.
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        contentDescription = context.getString(R.string.keyboard)
    }

    fun setInputMode(newMode: InputMode) {
        if (mode != newMode) {
            closePalette()
            mode = newMode
            if (mode == InputMode.ZH) {
                shifted = false
            }
            rebuildKeyBoxes()
            invalidate()
        }
    }

    fun setShifted(isShifted: Boolean) {
        if (shifted != isShifted) {
            shifted = isShifted
            rebuildKeyBoxes()
            invalidate()
        }
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val desiredWidth = MeasureSpec.getSize(widthMeasureSpec)
        val desiredHeight = KeyboardTheme.dpToPx(
            context,
            KeyboardTheme.BASE_HEIGHT_DP * heightPercent / 100f *
                KeyboardLayout.totalRowWeight(showNumberRow) / 4f
        ).toInt()
        setMeasuredDimension(
            resolveSize(desiredWidth, widthMeasureSpec),
            resolveSize(desiredHeight, heightMeasureSpec)
        )
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        rebuildKeyBoxes()
    }

    private fun rebuildKeyBoxes() {
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return

        val rows = if (padKind != PadKind.NONE) {
            PadLayout.rows(
                padKind, mode, enterLabel,
                padDecimalSeparator, padDecimalAllowed, padSignedAllowed
            )
        } else {
            KeyboardLayout.rows(layer, mode, shifted, showNumberRow, enterLabel)
        }
        val weights = if (padKind != PadKind.NONE) {
            List(rows.size) { 1f }
        } else {
            KeyboardLayout.rowWeights(layer, showNumberRow)
        }
        val totalRowWeight = weights.sum()
        val boxes = ArrayList<KeyBox>(50)

        var rowTop = 0f
        rows.forEachIndexed { rowIdx, row ->
            val totalWeight = row.sumOf { it.weight.toDouble() }.toFloat()
            val rowHeight = h * weights[rowIdx] / totalRowWeight
            val top = rowTop + keyVPad
            val bottom = rowTop + rowHeight - keyVPad
            rowTop += rowHeight
            var x = 0f

            // Center the a-row slightly on alpha layer for classic
            // staggered QWERTY feel (index shifts with the number row).
            val staggerRowIdx = if (showNumberRow) 2 else 1
            val isStaggeredAlphaRow2 = padKind == PadKind.NONE &&
                layer == KeyboardLayer.ALPHA && rowIdx == staggerRowIdx
            val usableWidth = if (isStaggeredAlphaRow2) w * 0.92f else w
            if (isStaggeredAlphaRow2) {
                x = (w - usableWidth) / 2f
            }

            for (spec in row) {
                val cellW = (spec.weight / totalWeight) * usableWidth
                val rect = RectF(x + keyHPad, top, x + cellW - keyHPad, bottom)
                boxes.add(KeyBox(spec, rect))
                x += cellW
            }
        }
        keyBoxes = boxes
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        for (box in keyBoxes) {
            val isPressed = box == pressedKey
            val spec = box.spec

            val isPredicted = spec.label.length == 1 &&
                spec.label[0].lowercaseChar() in predictedNextLetters
            keyBgPaint.color = when {
                spec.action == KeyAction.SPACE &&
                    (cursorModeEngaged || voiceModeEngaged) ->
                    KeyboardTheme.ACCENT_MUTED_COLOR
                isPressed -> KeyboardTheme.KEY_PRESSED_COLOR
                spec.action == KeyAction.ENTER -> KeyboardTheme.ACCENT_MUTED_COLOR
                isPredicted -> KeyboardTheme.ACCENT_MUTED_COLOR
                spec.isSpecial -> KeyboardTheme.KEY_SPECIAL_BG_COLOR
                else -> KeyboardTheme.KEY_BG_COLOR
            }

            canvas.drawRoundRect(box.rect, keyRadius, keyRadius, keyBgPaint)

            // Signature #99aebb accent border on pressed key, active Shift, or Enter
            val showAccentBorder = isPressed ||
                (spec.action == KeyAction.SHIFT && shifted) ||
                spec.action == KeyAction.ENTER
            if (showAccentBorder) {
                canvas.drawRoundRect(box.rect, keyRadius, keyRadius, accentStrokePaint)
            }

            // Flick hint in top-right corner (>= 12sp)
            if (spec.flickUpLabel != null) {
                val hintX = box.rect.right - KeyboardTheme.dpToPx(context, 4f)
                val hintY = box.rect.top - flickHintPaint.ascent() + KeyboardTheme.dpToPx(context, 2f)
                canvas.drawText(spec.flickUpLabel, hintX, hintY, flickHintPaint)
            }

            // Primary label centered; predicted keys get a larger,
            // bold accent label (no geometry change).
            val paint = when {
                isPredicted -> predictedTextPaint
                spec.isSpecial || spec.label.length > 1 -> specialTextPaint
                else -> primaryTextPaint
            }
            if (!isPredicted) {
                paint.color = if (spec.action == KeyAction.ENTER || (spec.action == KeyAction.SHIFT && shifted)) {
                    KeyboardTheme.ACCENT_COLOR
                } else {
                    KeyboardTheme.TEXT_PRIMARY_COLOR
                }
            }
            val textX = box.rect.centerX()
            val textY = box.rect.centerY() - (paint.ascent() + paint.descent()) / 2f
            val label = when {
                spec.action == KeyAction.SPACE && voiceModeEngaged ->
                    "🎤 Listening… release to stop"
                spec.action == KeyAction.SPACE && cursorModeEngaged -> "◂ ▸"
                else -> spec.label
            }
            canvas.drawText(label, textX, textY, paint)
        }
        if (paletteOpen) drawSymbolPalette(canvas)
    }

    /** Palette overlay rect: covers the rows above the bottom row. */
    private fun paletteRect(): RectF {
        val pad = KeyboardTheme.dpToPx(context, 8f)
        val weights = if (padKind != PadKind.NONE) {
            listOf(1f, 1f, 1f, 1f)
        } else {
            KeyboardLayout.rowWeights(layer, showNumberRow)
        }
        val bottomRowHeight = height * 1f / weights.sum()
        return RectF(pad, pad, width - pad, height - bottomRowHeight - pad)
    }

    private fun drawSymbolPalette(canvas: Canvas) {
        val rect = paletteRect()
        val symbols = SymbolPalette.symbols(mode)
        val rowCount = SymbolPalette.rows(mode)
        keyBgPaint.color = KeyboardTheme.SURFACE_COLOR
        canvas.drawRoundRect(rect, keyRadius, keyRadius, keyBgPaint)
        canvas.drawRoundRect(rect, keyRadius, keyRadius, accentStrokePaint)

        val cellW = rect.width() / SymbolPalette.COLUMNS
        val cellH = rect.height() / rowCount
        val inset = KeyboardTheme.dpToPx(context, 3f)
        symbols.forEachIndexed { index, symbol ->
            val col = index % SymbolPalette.COLUMNS
            val row = index / SymbolPalette.COLUMNS
            val cell = RectF(
                rect.left + col * cellW, rect.top + row * cellH,
                rect.left + (col + 1) * cellW, rect.top + (row + 1) * cellH
            )
            val highlighted = index == paletteHighlight
            if (highlighted) {
                keyBgPaint.color = KeyboardTheme.ACCENT_MUTED_COLOR
                canvas.drawRoundRect(
                    RectF(
                        cell.left + inset, cell.top + inset,
                        cell.right - inset, cell.bottom - inset
                    ),
                    keyRadius, keyRadius, keyBgPaint
                )
            }
            val paint = if (highlighted) predictedTextPaint else primaryTextPaint
            if (!highlighted) paint.color = KeyboardTheme.TEXT_PRIMARY_COLOR
            val textY = cell.centerY() - (paint.ascent() + paint.descent()) / 2f
            canvas.drawText(symbol, cell.centerX(), textY, paint)
        }
    }

    private fun paletteCellAt(x: Float, y: Float): Int {
        val rect = paletteRect()
        return SymbolPalette.cellIndexAt(
            x, y, rect.left, rect.top, rect.right, rect.bottom,
            SymbolPalette.symbols(mode).size
        )
    }

    private fun closePalette() {
        paletteOpen = false
        paletteHighlight = -1
        paletteTouchActive = false
        palettePicking = false
        paletteMoved = false
    }

    private fun commitPaletteSymbol(index: Int) {
        val symbol = SymbolPalette.symbols(mode).getOrNull(index) ?: return
        closePalette()
        listener?.onCharKey(symbol)
        invalidate()
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        // No touch sequence may crash the IME (stale pointer ids,
        // multi-touch races, listener failures): swallow, reset
        // transient state, stay alive for the next tap.
        return try {
            onTouchEventInner(event)
        } catch (_: Throwable) {
            repeatHandler.removeCallbacks(backspaceRepeatRunnable)
            repeatHandler.removeCallbacks(longPressRunnable)
            repeatHandler.removeCallbacks(spaceHoldRunnable)
            pressedKey = null
            closePalette()
            cursorModeEngaged = false
            if (voiceModeEngaged) {
                voiceModeEngaged = false
                listener?.onVoiceStop(cancelled = true)
            }
            activePointerId = MotionEvent.INVALID_POINTER_ID
            invalidate()
            true
        }
    }

    private fun onTouchEventInner(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                val idx = event.actionIndex
                activePointerId = event.getPointerId(idx)
                downX = event.getX(idx)
                downY = event.getY(idx)
                downTimeMs = event.eventTime
                maxMovePx = 0f
                flickTriggered = false
                longPressTriggered = false
                cursorModeEngaged = false
                voiceModeEngaged = false
                cursorStepsX = 0
                cursorStepsY = 0

                if (paletteOpen && !paletteTouchActive) {
                    // Tap-to-pick from the open palette; a tap outside
                    // dismisses it and is swallowed.
                    val cell = paletteCellAt(downX, downY)
                    if (cell >= 0) {
                        palettePicking = true
                        paletteHighlight = cell
                    } else {
                        closePalette()
                    }
                    pressedKey = null
                    invalidate()
                    return true
                }

                pressedKey = findKeyAt(downX, downY)
                if (pressedKey != null) {
                    performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                    when {
                        pressedKey?.spec?.action == KeyAction.BACKSPACE -> {
                            repeatHandler.removeCallbacks(backspaceRepeatRunnable)
                            repeatHandler.postDelayed(backspaceRepeatRunnable, 350L)
                        }
                        pressedKey?.spec?.action == KeyAction.SPACE -> {
                            repeatHandler.removeCallbacks(spaceHoldRunnable)
                            repeatHandler.postDelayed(
                                spaceHoldRunnable,
                                SpaceGesturePolicy.VOICE_HOLD_MS
                            )
                        }
                        pressedKey?.spec?.flickUpLabel != null -> {
                            // Long-press commits the flick-up symbol
                            // (or opens the palette on comma/period).
                            repeatHandler.removeCallbacks(longPressRunnable)
                            repeatHandler.postDelayed(
                                longPressRunnable, LongPressPolicy.LONG_PRESS_MS
                            )
                        }
                    }
                    invalidate()
                }
                return true
            }

            MotionEvent.ACTION_MOVE -> {
                val idx = event.findPointerIndex(activePointerId)
                if (idx < 0) return true
                val curX = event.getX(idx)
                val curY = event.getY(idx)
                maxMovePx = maxOf(
                    maxMovePx,
                    kotlin.math.hypot(curX - downX, curY - downY)
                )
                if (maxMovePx > longPressSlopPx) {
                    repeatHandler.removeCallbacks(longPressRunnable)
                }

                if (paletteTouchActive || palettePicking) {
                    if (maxMovePx > longPressSlopPx) paletteMoved = true
                    paletteHighlight = paletteCellAt(curX, curY)
                    invalidate()
                    return true
                }

                val key = pressedKey ?: return true
                val dy = curY - downY
                val dx = curX - downX

                if (key.spec.action == KeyAction.SPACE &&
                    !flickTriggered && !longPressTriggered
                ) {
                    // Once voice has started, movement is ignored
                    // until release (spec §2 edge case).
                    if (voiceModeEngaged) return true
                    // Horizontal slide beyond 10dp before the voice
                    // threshold engages cursor mode and cancels voice.
                    if (!cursorModeEngaged && abs(dx) > slideEngagePx) {
                        cursorModeEngaged = true
                        repeatHandler.removeCallbacks(spaceHoldRunnable)
                        performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
                    }
                    if (cursorModeEngaged) {
                        val deltaX = SpaceCursorPolicy.deltaSteps(
                            cursorStepsX, dx, cursorStepPx
                        )
                        repeat(abs(deltaX)) {
                            listener?.onSpaceSwipe(if (deltaX > 0) 1 else -1)
                        }
                        cursorStepsX += deltaX
                        val deltaY = SpaceCursorPolicy.deltaSteps(
                            cursorStepsY, dy, cursorStepPx
                        )
                        repeat(abs(deltaY)) {
                            listener?.onSpaceVerticalSwipe(if (deltaY > 0) 1 else -1)
                        }
                        cursorStepsY += deltaY
                        invalidate()
                    }
                    return true
                }

                if (!flickTriggered && !longPressTriggered) {
                    // Flick UP on key with flickUpLabel
                    if (key.spec.flickUpLabel != null && dy < -flickThresholdPx && abs(dy) > abs(dx)) {
                        flickTriggered = true
                        repeatHandler.removeCallbacks(longPressRunnable)
                        commitFlickLabel(key.spec.flickUpLabel)
                        pressedKey = null
                        invalidate()
                    } else if (key.spec.action == KeyAction.BACKSPACE && dx < -swipeThresholdPx) {
                        flickTriggered = true
                        repeatHandler.removeCallbacks(backspaceRepeatRunnable)
                        listener?.onBackspace(clearCompositionOrWord = true)
                        pressedKey = null
                        invalidate()
                    }
                }
                return true
            }

            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                repeatHandler.removeCallbacks(backspaceRepeatRunnable)
                repeatHandler.removeCallbacks(longPressRunnable)
                repeatHandler.removeCallbacks(spaceHoldRunnable)
                val upIdx = event.actionIndex
                val upX = event.getX(upIdx)
                val upY = event.getY(upIdx)
                val isUp = event.actionMasked == MotionEvent.ACTION_UP

                if (paletteTouchActive) {
                    // Release after sliding into the palette commits;
                    // release without sliding keeps it open for
                    // tap-to-pick; slide-away release dismisses.
                    val highlight = paletteHighlight
                    val insidePalette = paletteCellAt(upX, upY) >= 0
                    paletteTouchActive = false
                    when {
                        isUp && highlight >= 0 && (paletteMoved || insidePalette) ->
                            commitPaletteSymbol(highlight)
                        isUp && !paletteMoved -> {
                            // Stay open; next tap picks or dismisses.
                            paletteMoved = false
                        }
                        else -> closePalette()
                    }
                    pressedKey = null
                    invalidate()
                    activePointerId = MotionEvent.INVALID_POINTER_ID
                    return true
                }
                if (palettePicking) {
                    val highlight = paletteHighlight
                    palettePicking = false
                    if (isUp && highlight >= 0) {
                        commitPaletteSymbol(highlight)
                    } else {
                        closePalette()
                    }
                    pressedKey = null
                    invalidate()
                    activePointerId = MotionEvent.INVALID_POINTER_ID
                    return true
                }

                val key = pressedKey
                pressedKey = null
                val wasCursorMode = cursorModeEngaged
                val wasVoiceMode = voiceModeEngaged
                cursorModeEngaged = false
                voiceModeEngaged = false
                if (wasVoiceMode) {
                    listener?.onVoiceStop(cancelled = !isUp)
                }
                cursorStepsX = 0
                cursorStepsY = 0
                invalidate()

                // A space hold/slide that engaged cursor mode does
                // not insert a space on release.
                if (isUp && key != null && !flickTriggered &&
                    !longPressTriggered && !wasCursorMode && !wasVoiceMode
                ) {
                    dispatchKeyAction(key.spec)
                }
                activePointerId = MotionEvent.INVALID_POINTER_ID
                return true
            }
        }
        return super.onTouchEvent(event)
    }

    override fun onDetachedFromWindow() {
        repeatHandler.removeCallbacks(backspaceRepeatRunnable)
        repeatHandler.removeCallbacks(longPressRunnable)
        repeatHandler.removeCallbacks(spaceHoldRunnable)
        closePalette()
        super.onDetachedFromWindow()
    }

    private fun dispatchKeyAction(spec: KeySpec) {
        when (spec.action) {
            KeyAction.CHAR, KeyAction.COMMA, KeyAction.PERIOD -> {
                listener?.onCharKey(spec.tapText)
                if (mode == InputMode.EN && shifted) {
                    shifted = false
                    rebuildKeyBoxes()
                    invalidate()
                }
            }
            KeyAction.BACKSPACE -> listener?.onBackspace(clearCompositionOrWord = false)
            KeyAction.ENTER -> listener?.onEnter()
            KeyAction.SPACE -> listener?.onSpace()
            KeyAction.SHIFT -> {
                if (mode == InputMode.ZH) {
                    listener?.onShiftToggle()
                } else {
                    shifted = !shifted
                    rebuildKeyBoxes()
                    invalidate()
                    listener?.onShiftToggle()
                }
            }
            KeyAction.MODE_TOGGLE -> listener?.onModeToggle()
            KeyAction.GLOBE -> listener?.onSwitchKeyboard()
            KeyAction.KEYPAD_TOGGLE -> {
                layer = if (layer == KeyboardLayer.KEYPAD) {
                    KeyboardLayer.ALPHA
                } else {
                    KeyboardLayer.KEYPAD
                }
                rebuildKeyBoxes()
                invalidate()
            }
            KeyAction.SYMBOLS_TOGGLE -> {
                // 符 -> symbols -> 更多 extensive -> ABC back.
                layer = when (layer) {
                    KeyboardLayer.SYMBOLS -> KeyboardLayer.SYMBOLS_EXT
                    KeyboardLayer.SYMBOLS_EXT -> KeyboardLayer.ALPHA
                    else -> KeyboardLayer.SYMBOLS
                }
                rebuildKeyBoxes()
                invalidate()
            }
        }
    }

    /** Flick-up / long-press symbol commit; ends EN shift like a tap. */
    private fun commitFlickLabel(label: String) {
        listener?.onCharKey(label)
        if (mode == InputMode.EN && shifted) {
            shifted = false
            rebuildKeyBoxes()
            invalidate()
        }
    }

    private fun findKeyAt(x: Float, y: Float): KeyBox? {
        // No dead zones: gaps between keys resolve to the nearest key,
        // with predicted next letters getting enlarged targets.
        val rects = keyBoxes.map {
            KeyRect(it.spec, it.rect.left, it.rect.top, it.rect.right, it.rect.bottom)
        }
        val hit = KeyHitTest.nearest(rects, x, y, predictedNextLetters) ?: return null
        return keyBoxes.getOrNull(rects.indexOf(hit))
    }
}
