package com.kbime.android.fakes

import android.os.SystemClock
import android.text.InputType
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.TextView
import com.kbime.android.KbInputMethodService
import com.kbime.android.ui.CandidateBarView
import com.kbime.android.ui.QwertyKeyboardView
import com.kbime.android.ui.UtilityDrawerView
import org.robolectric.Robolectric
import org.robolectric.android.controller.ServiceController

/** All views in the tree rooted at [root], depth-first. */
fun View.walk(): List<View> {
    val out = mutableListOf<View>()
    fun visit(view: View) {
        out += view
        if (view is ViewGroup) {
            for (i in 0 until view.childCount) visit(view.getChildAt(i))
        }
    }
    visit(this)
    return out
}

fun View.findByDescription(description: String): View? =
    walk().firstOrNull { it.contentDescription?.toString() == description }

fun View.findText(text: String): TextView? =
    walk().filterIsInstance<TextView>().firstOrNull { it.text?.toString() == text }

fun View.allTexts(): List<String> =
    walk().filterIsInstance<TextView>().map { it.text?.toString().orEmpty() }

/**
 * Key-centre fractions of [QwertyKeyboardView] with the default layout
 * (number row shown). Mirrors KeyboardLayout geometry: row weights
 * [0.72, 1, 1, 1, 1]; see KeyModel.kt. Centres are used so the
 * predicted-letter touch enlargement cannot steal the tap.
 */
object KeyGeometry {
    private const val TOTAL_ROW_WEIGHT = 4.72f

    private fun rowCenterY(rowIndex: Int): Float {
        val weights = listOf(0.72f, 1f, 1f, 1f, 1f)
        val top = weights.take(rowIndex).sum()
        return (top + weights[rowIndex] / 2f) / TOTAL_ROW_WEIGHT
    }

    /** (x, y) fractions for a lowercase letter / digit key. */
    fun charKey(ch: Char): Pair<Float, Float> {
        val qRow = "qwertyuiop"
        val aRow = "asdfghjkl"
        val zRow = "zxcvbnm"
        val digits = "1234567890"
        return when {
            ch in digits -> (digits.indexOf(ch) + 0.5f) / 10f to rowCenterY(0)
            ch in qRow -> (qRow.indexOf(ch) + 0.5f) / 10f to rowCenterY(1)
            // A-row is staggered: 92% usable width, centred, so it
            // starts at 4% of the view width (rebuildKeyBoxes).
            ch in aRow -> 0.04f + 0.92f * (aRow.indexOf(ch) + 0.5f) / 9f to rowCenterY(2)
            // Z-row weights: shift 1.5, seven letters, backspace 1.5.
            ch in zRow -> (1.5f + zRow.indexOf(ch) + 0.5f) / 10f to rowCenterY(3)
            else -> throw IllegalArgumentException("no key geometry for '$ch'")
        }
    }

    val SPACE: Pair<Float, Float> = (3.3f + 1.7f) / 9.2f to rowCenterY(4)
    val ENTER: Pair<Float, Float> = (7.7f + 0.75f) / 9.2f to rowCenterY(4)
    val BACKSPACE: Pair<Float, Float> = (8.5f + 0.75f) / 10f to rowCenterY(3)
    val SHIFT: Pair<Float, Float> = 0.75f / 10f to rowCenterY(3)
    // Bottom row weights 1.3+1+1+3.4+1+1.5=9.2; 符 is the second key.
    val SYMBOLS_TOGGLE: Pair<Float, Float> = 1.8f / 9.2f to rowCenterY(4)
    val KEYPAD_TOGGLE: Pair<Float, Float> = 0.65f / 9.2f to rowCenterY(4)
}

/** Dispatch a down+up tap at fractional coordinates of this view. */
fun View.tapFraction(fraction: Pair<Float, Float>) {
    val x = fraction.first * width
    val y = fraction.second * height
    val now = SystemClock.uptimeMillis()
    val down = MotionEvent.obtain(now, now, MotionEvent.ACTION_DOWN, x, y, 0)
    val up = MotionEvent.obtain(now, now + 10, MotionEvent.ACTION_UP, x, y, 0)
    try {
        dispatchTouchEvent(down)
        dispatchTouchEvent(up)
    } finally {
        down.recycle()
        up.recycle()
    }
}

fun editorInfo(
    inputType: Int = InputType.TYPE_CLASS_TEXT or
        InputType.TYPE_TEXT_VARIATION_NORMAL,
    imeOptions: Int = EditorInfo.IME_ACTION_NONE
): EditorInfo = EditorInfo().apply {
    this.inputType = inputType
    this.imeOptions = imeOptions
    packageName = "com.example.host"
}

/**
 * A created [KbInputMethodService] wired to a [FakeKeyboardEngine] and
 * [FakeInputConnection], with its input view built and laid out.
 * Call [close] in tearDown to reset the static engine factory.
 */
class ServiceHarness(
    val engine: FakeKeyboardEngine = FakeKeyboardEngine(),
    val ic: FakeInputConnection = FakeInputConnection()
) {
    private val controller: ServiceController<KbInputMethodService>
    val service: KbInputMethodService
    lateinit var root: View
        private set

    init {
        KbInputMethodService.engineFactoryForTest = { engine }
        controller = Robolectric.buildService(KbInputMethodService::class.java)
        service = controller.create().get()
        service.inputConnectionForTest = ic
    }

    /** Build + lay out the input view, then start input on [info]. */
    fun startInput(info: EditorInfo? = editorInfo()): View {
        root = service.onCreateInputView()
        layoutRoot()
        service.editorInfoForTest = info
        service.onStartInputView(info, false)
        layoutRoot()
        return root
    }

    fun layoutRoot() {
        if (!::root.isInitialized) return
        root.measure(
            View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(900, View.MeasureSpec.AT_MOST)
        )
        root.layout(0, 0, root.measuredWidth, root.measuredHeight)
    }

    val keyboard: QwertyKeyboardView
        get() = root.walk().filterIsInstance<QwertyKeyboardView>().single()

    val candidateBar: CandidateBarView
        get() = root.walk().filterIsInstance<CandidateBarView>().single()

    val drawer: UtilityDrawerView
        get() = root.walk().filterIsInstance<UtilityDrawerView>().single()

    /** Tap a letter/digit key on the keyboard canvas. */
    fun tapKey(ch: Char) {
        layoutRoot()
        keyboard.tapFraction(KeyGeometry.charKey(ch))
        layoutRoot()
    }

    fun tapKeys(text: String) = text.forEach { tapKey(it) }

    fun tapSpace() {
        layoutRoot()
        keyboard.tapFraction(KeyGeometry.SPACE)
        layoutRoot()
    }

    fun tapEnter() {
        layoutRoot()
        keyboard.tapFraction(KeyGeometry.ENTER)
        layoutRoot()
    }

    fun tapBackspace() {
        layoutRoot()
        keyboard.tapFraction(KeyGeometry.BACKSPACE)
        layoutRoot()
    }

    /** Click the view with this content description inside [scope]. */
    fun clickDescription(description: String, scope: View = root): Boolean {
        layoutRoot()
        val view = scope.findByDescription(description) ?: return false
        val clicked = view.performClick()
        layoutRoot()
        return clicked
    }

    private var closed = false

    /**
     * Destroy the service the way the system does (via the
     * controller), exactly once. Tests asserting destroy behaviour
     * call this instead of service.onDestroy() directly, so tearDown's
     * [close] does not destroy a second time — InputMethodService
     * .onDestroy throws on a second call.
     */
    fun destroyService() = close()

    fun close() {
        if (closed) return
        closed = true
        try {
            controller.destroy()
        } finally {
            KbInputMethodService.engineFactoryForTest = null
        }
    }
}
