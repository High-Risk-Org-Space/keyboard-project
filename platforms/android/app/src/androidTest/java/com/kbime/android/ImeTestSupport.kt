package com.kbime.android

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Point
import android.graphics.Rect
import android.os.Build
import android.os.SystemClock
import android.util.Log
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.By
import androidx.test.uiautomator.StaleObjectException
import androidx.test.uiautomator.UiDevice
import androidx.test.uiautomator.UiObject2
import androidx.test.uiautomator.Until
import java.io.ByteArrayOutputStream
import org.junit.After
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before

/**
 * Shared harness for emulator instrumentation tests: enables +
 * selects the IME via the shell `ime` commands (the same route as
 * `adb shell ime enable/set`), launches the test host activity,
 * resets the IME to a known first-run state (default settings,
 * ZH mode, no learning/snippets/stats, empty clipboard), and
 * drives the keyboard canvas by key-centre coordinates.
 *
 * The reset must NOT use `pm clear` / `am force-stop` on the IME
 * package: instrumentation runs inside the target app's process,
 * so either command kills the test runner itself (observed as
 * "Process … exited due to signal 9" at the first test). The
 * in-process reset hook
 * ([KbInputMethodService.resetForInstrumentationTest]) establishes
 * the same deterministic state without killing anything; the only
 * shell commands left are the non-destructive `ime enable/set/list`
 * (and a read-only `settings get` in one test).
 *
 * The keyboard is a custom-drawn view with no per-key accessibility
 * nodes, so taps are computed from the view bounds and the layout
 * geometry in KeyModel.kt (number row shown, default settings).
 * The keyboard view itself is one labelled accessibility node
 * (content description "Keyboard"); everything else the tests
 * select — candidate items, toolbar buttons, drawer tabs/actions —
 * is a real TextView with text and/or a content description.
 *
 * The keyboard node is located by that content description first
 * and by view class only as a fallback: on the emulator the IME
 * window and candidate-bar nodes were visible to UIAutomator while
 * a class selector for the custom canvas view matched nothing, so
 * the class name an accessibility node reports for a custom View
 * must not be load-bearing. Tap helpers always use the bounds of
 * whichever node matched, so the selector used cannot skew taps.
 */
abstract class ImeTestSupport {

    protected lateinit var device: UiDevice
    private var scenario: ActivityScenario<TestHostActivity>? = null

    @Before
    fun setUpIme() {
        device = UiDevice.getInstance(
            InstrumentationRegistry.getInstrumentation()
        )
        // A previous test (notably the fuzz test) may have left a
        // dialog, the IME picker, a share chooser, or the settings
        // activity in front; the old pm-clear reset nuked those
        // along with the process. Dismiss them with Back instead —
        // harmless on the launcher when nothing is open — and undo
        // any rotation a previous test left behind.
        runCatching { device.setOrientationNatural() }
        repeat(2) {
            device.pressBack()
            device.waitForIdle(1_000)
        }
        // Enable + select the IME exactly like `adb shell ime`.
        // These shell commands do not kill the app process; a fuzz
        // test may also have switched to another IME via the globe
        // key, so selection is re-established every test.
        shell("ime enable $IME_ID")
        shell("ime set $IME_ID")
        val listed = shell("ime list -s")
        assertTrue(
            "IME $IME_ID not listed by `ime list -s`: $listed",
            listed.contains(IME_ID)
        )
        scenario = ActivityScenario.launch(TestHostActivity::class.java)
        focusNormalField()
        waitForKeyboard()
        resetToFirstRunState()
        // The reset replaced the engine under the showing keyboard;
        // refocus so input restarts against the fresh engine, then
        // confirm the keyboard is up before the test body runs.
        focusNormalField()
        waitForKeyboard()
        device.waitForIdle(1_000)
    }

    /**
     * Deterministic first-run state without killing the process
     * (see class doc): default settings (number row shown, full
     * pinyin, no fuzzy, default height/page size), ZH mode, no
     * learning/snippets/stats, drawer closed on its first tab, and
     * an empty clipboard so a previous test's clip marker can
     * never leak into this one. The installed dictionary is kept.
     */
    private fun resetToFirstRunState() {
        val service = KbInputMethodService.instanceForTest
        assertNotNull(
            "IME service instance not available for reset " +
                "(keyboard was showing, so onCreate should have run)",
            service
        )
        // Main thread, serialised with IME lifecycle/input callbacks.
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            service!!.resetForInstrumentationTest()
        }
        // Clipboard is system-wide and survives any app reset, so
        // clear it explicitly from the focused host activity
        // (background clipboard access is restricted). Content is
        // only ever cleared here, never read.
        onHostActivity { activity ->
            val clipboard = activity.getSystemService(
                Context.CLIPBOARD_SERVICE
            ) as ClipboardManager
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                clipboard.clearPrimaryClip()
            } else {
                clipboard.setPrimaryClip(ClipData.newPlainText("", ""))
            }
        }
        device.waitForIdle(1_000)
    }

    @After
    fun tearDownIme() {
        runCatching { device.setOrientationNatural() }
        scenario?.close()
        scenario = null
    }

    /** Relaunch the host activity (fuzz recovery). */
    protected fun relaunchHost() {
        runCatching { scenario?.close() }
        scenario = ActivityScenario.launch(TestHostActivity::class.java)
        device.waitForIdle(2_000)
    }

    protected fun shell(command: String): String =
        device.executeShellCommand(command).trim()

    protected fun onHostActivity(block: (TestHostActivity) -> Unit) {
        scenario?.onActivity(block)
    }

    // --- finding UI ---------------------------------------------------

    /**
     * The keyboard view's accessibility node, by content
     * description first ("Keyboard", R.string.keyboard) and by
     * view class as fallback (see class doc for why the class
     * selector alone proved unreliable on the emulator). Either
     * match is the same view, so callers use its bounds the same
     * way regardless of which selector found it.
     */
    protected fun findKeyboardNode(): UiObject2? =
        imeObject(By.desc(KEYBOARD_DESC))
            ?: imeObject(By.clazz(KEYBOARD_CLASS))

    /**
     * Wait for the keyboard view's accessibility node and for its
     * bounds to settle (the IME show animation / rotation relayout
     * moves them; coordinate taps computed from mid-animation
     * bounds land on the wrong keys). A node with empty bounds
     * does not count: taps computed from it would land nowhere,
     * and "node present but zero-height/clipped" is a different
     * failure from "node missing" — the timeout message keeps
     * them apart and dumps the IME window's accessibility nodes,
     * so one CI failure is enough to tell which happened.
     */
    protected fun waitForKeyboard(timeoutMs: Long = 15_000): UiObject2 {
        val deadline = SystemClock.uptimeMillis() + timeoutMs
        var lastBounds: Rect? = null
        var foundPolls = 0
        var lastSeen: String? = null
        val seenBounds = linkedSetOf<String>()
        while (SystemClock.uptimeMillis() < deadline) {
            val keyboard = runCatching { findKeyboardNode() }.getOrNull()
            val bounds = keyboard?.let {
                runCatching { it.visibleBounds }.getOrNull()
            }
            if (keyboard != null) {
                foundPolls++
                lastSeen = describeNode(keyboard, bounds)
                if (seenBounds.size < 8) seenBounds += bounds.toString()
            }
            if (keyboard != null && bounds != null &&
                bounds.width() > 0 && bounds.height() > 0
            ) {
                if (bounds == lastBounds) return keyboard
                lastBounds = Rect(bounds)
            } else {
                lastBounds = null
            }
            Thread.sleep(150)
        }
        val message = "keyboard view did not appear with stable " +
            "non-empty bounds within ${timeoutMs}ms\n" +
            keyboardTimeoutDiagnostics(foundPolls, lastSeen, seenBounds)
        Log.e(TAG, message)
        throw AssertionError(message)
    }

    protected fun keyboardVisible(): Boolean {
        val bounds = runCatching {
            findKeyboardNode()?.visibleBounds
        }.getOrNull()
        return bounds != null && bounds.width() > 0 && bounds.height() > 0
    }

    /** One-line node summary for timeout diagnostics. */
    private fun describeNode(node: UiObject2, bounds: Rect?): String {
        fun field(block: () -> String?): String =
            runCatching(block).getOrNull()?.take(40) ?: "?"
        return "class=${field { node.className }} " +
            "desc='${field { node.contentDescription }}' " +
            "text='${field { node.text }}' " +
            "pkg=${field { node.applicationPackage }} " +
            "visibleBounds=$bounds"
    }

    /**
     * Everything needed to classify a keyboard-wait timeout from
     * the CI report alone: whether the rest of the IME window was
     * up (mode badge, drawer, engine error banner), whether each
     * keyboard selector matches anything and with what bounds,
     * what the wait loop saw while polling, and a compact list of
     * the IME package's accessibility nodes from a hierarchy dump
     * (class + description + text + bounds; text truncated, IME
     * package only, so no other app's content is captured).
     */
    private fun keyboardTimeoutDiagnostics(
        foundPolls: Int,
        lastSeen: String?,
        seenBounds: Set<String>
    ): String {
        fun present(selector: androidx.test.uiautomator.BySelector): String {
            val node = runCatching { imeObject(selector) }.getOrNull()
                ?: return "absent"
            val bounds = runCatching { node.visibleBounds }.getOrNull()
            return "present bounds=$bounds"
        }
        val lines = mutableListOf(
            "mode badge: " + present(By.desc("Switch Chinese/English")),
            "drawer close: " + present(By.desc("Close")),
            "engine error banner: " +
                present(By.textContains("Dictionary/engine unavailable")),
            "keyboard by desc '$KEYBOARD_DESC': " +
                present(By.desc(KEYBOARD_DESC)),
            "keyboard by class $KEYBOARD_CLASS: " +
                present(By.clazz(KEYBOARD_CLASS)),
            "display: ${device.displayWidth}x${device.displayHeight}",
            "wait loop: node found on $foundPolls poll(s), " +
                "bounds seen=${if (seenBounds.isEmpty()) "none" else seenBounds}, " +
                "last seen=${lastSeen ?: "never"}",
            "IME accessibility nodes (hierarchy dump):"
        )
        lines += imeHierarchySummary()
        return lines.joinToString("\n")
    }

    /**
     * Compact IME-package slice of `dumpWindowHierarchy`: one line
     * per node, capped so the failure stays readable in a CI
     * report. If the IME package has no nodes at all, the packages
     * that do appear are listed instead — that distinguishes "IME
     * window missing" from "keyboard node pruned from a window
     * that is otherwise up".
     */
    private fun imeHierarchySummary(): List<String> {
        val xml = try {
            val stream = ByteArrayOutputStream()
            device.dumpWindowHierarchy(stream)
            stream.toString("UTF-8")
        } catch (e: Exception) {
            return listOf("  <dumpWindowHierarchy failed: $e>")
        }
        val nodePattern = Regex("""<node\b[^>]*>""")
        val attrPattern = Regex("""([\w-]+)="([^"]*)"""")
        val nodes = nodePattern.findAll(xml).map { match ->
            attrPattern.findAll(match.value)
                .associate { it.groupValues[1] to it.groupValues[2] }
        }.toList()
        val imeNodes = nodes.filter { it["package"] == IME_PACKAGE }
        if (imeNodes.isEmpty()) {
            val packages = nodes.mapNotNull { it["package"] }
                .distinct().take(10)
            return listOf(
                "  <no $IME_PACKAGE nodes among ${nodes.size} dumped; " +
                    "packages present: $packages>"
            )
        }
        val lines = imeNodes.take(80).map { attrs ->
            "  ${attrs["class"]} desc='${attrs["content-desc"]?.take(40)}' " +
                "text='${attrs["text"]?.take(40)}' " +
                "bounds=${attrs["bounds"]} " +
                "clickable=${attrs["clickable"]} enabled=${attrs["enabled"]}"
        }.toMutableList()
        if (imeNodes.size > 80) {
            lines += "  … and ${imeNodes.size - 80} more IME node(s)"
        }
        return lines
    }

    /**
     * First IME-package node matching [selector], or null.
     *
     * Stale-tolerant: the candidate bar rebuilds its item views on
     * every update and the IME window relayouts while typing, so a
     * node returned by findObjects can be destroyed before its
     * properties are read — reading applicationPackage then throws
     * StaleObjectException (the failure mode behind three emulator
     * tests in run 49458891957). A stale node is simply not a
     * match; polling callers re-find the replacement node.
     */
    protected fun imeObject(selector: androidx.test.uiautomator.BySelector): UiObject2? {
        val nodes = try {
            device.findObjects(selector)
        } catch (_: StaleObjectException) {
            return null
        }
        return nodes.firstOrNull { node ->
            try {
                node.applicationPackage == IME_PACKAGE
            } catch (_: StaleObjectException) {
                false
            }
        }
    }

    protected fun waitImeObject(
        selector: androidx.test.uiautomator.BySelector,
        timeoutMs: Long = 10_000
    ): UiObject2 {
        val deadline = SystemClock.uptimeMillis() + timeoutMs
        while (SystemClock.uptimeMillis() < deadline) {
            imeObject(selector)?.let { return it }
            Thread.sleep(200)
        }
        throw AssertionError(
            "IME object not found within ${timeoutMs}ms: $selector\n" +
                imeHierarchySummary().joinToString("\n")
        )
    }

    /**
     * Wait for an IME node and click it, re-finding on staleness.
     * The node can die between the find and the click's internal
     * refresh (candidate items are recreated on every bar update),
     * so a bare `waitImeObject(...).click()` races the re-render;
     * retry the whole find+click until the deadline instead.
     */
    protected fun clickImeObject(
        selector: androidx.test.uiautomator.BySelector,
        timeoutMs: Long = 10_000
    ) {
        val deadline = SystemClock.uptimeMillis() + timeoutMs
        var staleClicks = 0
        while (SystemClock.uptimeMillis() < deadline) {
            val node = imeObject(selector)
            if (node == null) {
                Thread.sleep(200)
                continue
            }
            try {
                node.click()
                return
            } catch (_: StaleObjectException) {
                staleClicks++
                Thread.sleep(200)
            }
        }
        throw AssertionError(
            "IME object not clickable within ${timeoutMs}ms " +
                "($staleClicks stale click(s)): $selector\n" +
                imeHierarchySummary().joinToString("\n")
        )
    }

    /** Best-effort click for fuzz steps: absent/stale is not a failure. */
    protected fun tryClickImeObject(
        selector: androidx.test.uiautomator.BySelector
    ): Boolean {
        val node = imeObject(selector) ?: return false
        return try {
            node.click()
            true
        } catch (_: StaleObjectException) {
            false
        }
    }

    /**
     * Click a host field, re-finding on staleness: rotation
     * recreates the host activity (and its fields) under the node
     * a plain wait+click would be holding.
     */
    private fun focusField(description: String, label: String) {
        val deadline = SystemClock.uptimeMillis() + 10_000
        var everFound = false
        var staleClicks = 0
        while (SystemClock.uptimeMillis() < deadline) {
            val field = device.wait(
                Until.findObject(By.desc(description)),
                2_000
            )
            if (field == null) continue
            everFound = true
            try {
                field.click()
                device.waitForIdle(2_000)
                return
            } catch (_: StaleObjectException) {
                staleClicks++
                Thread.sleep(200)
            }
        }
        // Distinguish "node never in the tree" (field covered, e.g.
        // by a fullscreen IME window in landscape) from repeated
        // stale clicks, and dump the tree: the bare "not clickable"
        // message hid that distinction in run 49460865094.
        throw AssertionError(
            "$label field not clickable within 10000ms " +
                "(everFound=$everFound, staleClicks=$staleClicks, " +
                "display=${device.displayWidth}x${device.displayHeight})\n" +
                imeHierarchySummary().joinToString("\n")
        )
    }

    protected fun focusNormalField() =
        focusField(TestHostActivity.DESC_NORMAL, "normal")

    protected fun focusPasswordField() {
        focusField(TestHostActivity.DESC_PASSWORD, "password")
        waitForKeyboard()
    }

    protected fun normalFieldText(): String {
        var text = ""
        onHostActivity { text = it.normalField.text.toString() }
        return text
    }

    protected fun passwordFieldLength(): Int {
        var length = -1
        onHostActivity { length = it.passwordField.text.length }
        return length
    }

    // --- key taps -------------------------------------------------------

    /**
     * Stable keyboard bounds, re-waiting if the node goes stale
     * between waitForKeyboard returning it and the bounds read
     * (the bar above it re-renders while typing).
     */
    private fun stableKeyboardBounds(): Rect {
        repeat(5) {
            try {
                return waitForKeyboard().visibleBounds
            } catch (_: StaleObjectException) {
                Thread.sleep(200)
            }
        }
        throw AssertionError("keyboard node kept going stale reading bounds")
    }

    private fun tapKeyboardFraction(fx: Float, fy: Float) {
        val bounds = stableKeyboardBounds()
        val x = bounds.left + (fx * bounds.width()).toInt()
        val y = bounds.top + (fy * bounds.height()).toInt()
        device.click(x, y)
        device.waitForIdle(1_000)
    }

    /** Row centre Y fractions; row weights [0.72, 1, 1, 1, 1]. */
    private fun rowCenterY(rowIndex: Int): Float {
        val weights = listOf(0.72f, 1f, 1f, 1f, 1f)
        val top = weights.take(rowIndex).sum()
        return (top + weights[rowIndex] / 2f) / 4.72f
    }

    protected fun tapKey(ch: Char) {
        val qRow = "qwertyuiop"
        val aRow = "asdfghjkl"
        val zRow = "zxcvbnm"
        val digits = "1234567890"
        val (fx, fy) = when {
            ch in digits -> (digits.indexOf(ch) + 0.5f) / 10f to rowCenterY(0)
            ch in qRow -> (qRow.indexOf(ch) + 0.5f) / 10f to rowCenterY(1)
            // A-row is staggered: 92% usable width, centred, so it
            // starts at 4% of the view width (rebuildKeyBoxes).
            // Omitting the offset still landed inside the cell but
            // near its edge, where a predicted neighbour's enlarged
            // touch target could steal the tap.
            ch in aRow -> 0.04f + 0.92f * (aRow.indexOf(ch) + 0.5f) / 9f to rowCenterY(2)
            // Z-row weights: shift 1.5, seven letters, backspace 1.5.
            ch in zRow -> (1.5f + zRow.indexOf(ch) + 0.5f) / 10f to rowCenterY(3)
            else -> throw IllegalArgumentException("no key for '$ch'")
        }
        tapKeyboardFraction(fx, fy)
    }

    protected fun tapKeys(text: String) = text.forEach { tapKey(it) }

    protected fun tapSpace() =
        tapKeyboardFraction((3.3f + 1.7f) / 9.2f, rowCenterY(4))

    protected fun tapEnter() =
        tapKeyboardFraction((7.7f + 0.75f) / 9.2f, rowCenterY(4))

    protected fun tapBackspace() =
        tapKeyboardFraction((8.5f + 0.75f) / 10f, rowCenterY(3))

    /** Centre of the keyboard canvas (for fuzz taps). */
    protected fun keyboardCenter(): Point {
        val bounds = stableKeyboardBounds()
        return Point(bounds.centerX(), bounds.centerY())
    }

    companion object {
        private const val TAG = "ImeTestSupport"
        const val IME_PACKAGE = "com.kbime.android"
        const val IME_ID = "com.kbime.android/.KbInputMethodService"

        /** R.string.keyboard; the primary keyboard selector. */
        const val KEYBOARD_DESC = "Keyboard"

        /** Fallback keyboard selector (see class doc). */
        const val KEYBOARD_CLASS =
            "com.kbime.android.ui.QwertyKeyboardView"
    }
}
