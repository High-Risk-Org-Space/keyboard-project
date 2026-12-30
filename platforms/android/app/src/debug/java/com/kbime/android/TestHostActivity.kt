package com.kbime.android

import android.app.Activity
import android.os.Bundle
import android.text.InputType
import android.view.ViewGroup
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView

/**
 * Minimal host app for instrumentation tests: a normal text field and
 * a password field the real IME can be driven against on the
 * emulator. Debug builds only (src/debug), never release: it must live in the
 * target app process for ActivityScenario, unlike androidTest code.
 */
class TestHostActivity : Activity() {

    lateinit var normalField: EditText
        private set
    lateinit var passwordField: EditText
        private set

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        normalField = EditText(this).apply {
            // Stable id, like a real app's field: without one the
            // framework does not save/restore the text when rotation
            // recreates this activity, and the rotation test would
            // blame the IME for the host losing its own text. The
            // password field deliberately gets no id, so its content
            // is never written into saved instance state.
            id = ID_NORMAL_FIELD
            hint = HINT_NORMAL
            contentDescription = DESC_NORMAL
            inputType = InputType.TYPE_CLASS_TEXT or
                InputType.TYPE_TEXT_VARIATION_NORMAL
            setSingleLine(false)
            minLines = 3
        }
        passwordField = EditText(this).apply {
            hint = HINT_PASSWORD
            contentDescription = DESC_PASSWORD
            inputType = InputType.TYPE_CLASS_TEXT or
                InputType.TYPE_TEXT_VARIATION_PASSWORD
            setSingleLine(true)
        }
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(TextView(this@TestHostActivity).apply {
                text = TITLE
            })
            addView(
                normalField,
                LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT
                )
            )
            addView(
                passwordField,
                LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT
                )
            )
        }
        setContentView(root)
        normalField.requestFocus()
    }

    companion object {
        const val ID_NORMAL_FIELD = 0x6b620001
        const val TITLE = "kb-ime-test-host"
        const val HINT_NORMAL = "normal-field"
        const val HINT_PASSWORD = "password-field"
        const val DESC_NORMAL = "normal-field"
        const val DESC_PASSWORD = "password-field"
    }
}
