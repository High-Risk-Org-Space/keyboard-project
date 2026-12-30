package com.kbime.android.voice

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import com.kbime.android.model.InputMode

/**
 * Hold-to-talk voice typing (spec §2): stationary spacebar hold
 * starts recognition, release stops and inserts the transcript.
 *
 * On-device only by default: uses the on-device recognizer where
 * the platform offers one (API 31+). The system recognizer may
 * stream audio to its provider, so it is used only when the user
 * opted in ([allowSystemRecognizer], default off in settings).
 * No recognizer / no permission -> [onUnavailable], the keyboard
 * keeps working.
 */
class VoiceInputController(
    private val context: Context,
    private val onTranscript: (String) -> Unit,
    private val onPartial: (String) -> Unit,
    private val onUnavailable: (Reason) -> Unit,
    private val allowSystemRecognizer: () -> Boolean = { false }
) {
    enum class Reason { NO_PERMISSION, NO_RECOGNIZER, ERROR }

    private var recognizer: SpeechRecognizer? = null
    private var listening = false
    private var stopRequested = false
    private var lastPartial: String = ""

    fun hasPermission(): Boolean =
        context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED

    fun start(mode: InputMode) {
        if (!hasPermission()) {
            onUnavailable(Reason.NO_PERMISSION)
            return
        }
        if (!SpeechRecognizer.isRecognitionAvailable(context) ||
            (!onDeviceAvailable() && !allowSystemRecognizer())
        ) {
            onUnavailable(Reason.NO_RECOGNIZER)
            return
        }
        stopRequested = false
        lastPartial = ""
        val rec = createRecognizer()
        recognizer = rec
        rec.setRecognitionListener(object : RecognitionListener {
            override fun onResults(results: Bundle?) {
                val text = results
                    ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?.firstOrNull().orEmpty()
                finish(text.ifBlank { lastPartial })
            }

            override fun onPartialResults(partialResults: Bundle?) {
                val text = partialResults
                    ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?.firstOrNull().orEmpty()
                if (text.isNotBlank()) {
                    lastPartial = text
                    onPartial(text)
                }
            }

            override fun onError(error: Int) {
                // No-match / speech-timeout after release: keep any
                // partial transcript rather than dropping dictation.
                if (lastPartial.isNotBlank() &&
                    (error == SpeechRecognizer.ERROR_NO_MATCH ||
                        error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT)
                ) {
                    finish(lastPartial)
                } else {
                    cleanup()
                    onUnavailable(Reason.ERROR)
                }
            }

            override fun onReadyForSpeech(params: Bundle?) {}
            override fun onBeginningOfSpeech() {}
            override fun onRmsChanged(rmsdB: Float) {}
            override fun onBufferReceived(buffer: ByteArray?) {}
            override fun onEndOfSpeech() {}
            override fun onEvent(eventType: Int, params: Bundle?) {}
        })
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(
                RecognizerIntent.EXTRA_LANGUAGE_MODEL,
                RecognizerIntent.LANGUAGE_MODEL_FREE_FORM
            )
            putExtra(
                RecognizerIntent.EXTRA_LANGUAGE,
                if (mode == InputMode.ZH) "zh-CN" else "en-AU"
            )
            putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
            putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
            putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1)
        }
        listening = true
        try {
            rec.startListening(intent)
        } catch (_: Throwable) {
            cleanup()
            onUnavailable(Reason.ERROR)
        }
    }

    /** Release: stop listening; the final result inserts. */
    fun stop() {
        if (!listening) return
        stopRequested = true
        try {
            recognizer?.stopListening()
        } catch (_: Throwable) {
            finish(lastPartial)
        }
    }

    fun cancel() {
        try {
            recognizer?.cancel()
        } catch (_: Throwable) {
            // Already gone.
        }
        cleanup()
    }

    private fun onDeviceAvailable(): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            SpeechRecognizer.isOnDeviceRecognitionAvailable(context)

    private fun createRecognizer(): SpeechRecognizer =
        if (onDeviceAvailable()) {
            SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
        } else {
            SpeechRecognizer.createSpeechRecognizer(context)
        }

    private fun finish(text: String) {
        cleanup()
        if (text.isNotBlank()) onTranscript(text)
    }

    private fun cleanup() {
        listening = false
        try {
            recognizer?.destroy()
        } catch (_: Throwable) {
            // Already gone.
        }
        recognizer = null
    }
}
