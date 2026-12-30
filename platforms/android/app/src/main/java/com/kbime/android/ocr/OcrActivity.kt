package com.kbime.android.ocr

import android.app.Activity
import android.content.Intent
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Bundle
import android.provider.MediaStore
import android.view.Gravity
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.graphics.Bitmap
import com.googlecode.tesseract.android.TessBaseAPI
import java.io.File
import com.kbime.android.R
import com.kbime.android.ui.KeyboardTheme

/**
 * OCR flow (screen C27): pick or photograph text, recognise
 * on-device with Tesseract (chi_sim + eng traineddata, decision
 * 2026-12-30; Apache-2.0, no telemetry), tap recognised text to
 * insert it. No image or text leaves the device; no CAMERA
 * permission is needed because capture goes through the system
 * camera/photo-picker intents.
 */
class OcrActivity : Activity() {

    private lateinit var resultsContainer: LinearLayout
    private lateinit var statusView: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        title = getString(R.string.ocr_title)
        val pad = KeyboardTheme.dpToPx(this, 20f).toInt()
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(KeyboardTheme.BG_COLOR)
            setPadding(pad, pad, pad, pad)
        }
        statusView = TextView(this).apply {
            text = getString(R.string.ocr_note)
            textSize = 15f
            setTextColor(KeyboardTheme.TEXT_SECONDARY_COLOR)
        }
        root.addView(statusView)
        val buttons = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
        }
        buttons.addView(Button(this).apply {
            text = getString(R.string.ocr_take_photo)
            setOnClickListener {
                startActivityForResult(
                    Intent(MediaStore.ACTION_IMAGE_CAPTURE), REQUEST_CAMERA
                )
            }
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        buttons.addView(Button(this).apply {
            text = getString(R.string.ocr_pick_image)
            setOnClickListener {
                val intent = Intent(Intent.ACTION_GET_CONTENT).apply {
                    type = "image/*"
                }
                startActivityForResult(intent, REQUEST_PICK)
            }
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        buttons.addView(Button(this).apply {
            text = getString(R.string.ocr_cancel)
            setOnClickListener { finish() }
        }, LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f))
        root.addView(buttons)
        resultsContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
        }
        root.addView(ScrollView(this).apply { addView(resultsContainer) })
        setContentView(root)
    }

    @Deprecated("Activity result API kept simple for the IME helper")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (resultCode != RESULT_OK || data == null) return
        when (requestCode) {
            REQUEST_PICK -> data.data?.let { recognize(it) }
            REQUEST_CAMERA -> {
                @Suppress("DEPRECATION")
                val bitmap = data.extras?.get("data") as? Bitmap
                if (bitmap != null) {
                    recognize(bitmap)
                }
            }
        }
    }

    private fun recognize(uri: Uri) {
        val bitmap = try {
            contentResolver.openInputStream(uri)?.use {
                BitmapFactory.decodeStream(it)
            }
        } catch (_: Throwable) {
            null
        }
        if (bitmap == null) {
            statusView.text = getString(R.string.ocr_failed)
            return
        }
        recognize(bitmap)
    }

    private fun recognize(bitmap: Bitmap) {
        statusView.text = getString(R.string.ocr_recognizing)
        // Tesseract is CPU-bound native work; keep it off the UI
        // thread and post results back.
        Thread {
            val text = try {
                runTesseract(bitmap)
            } catch (_: Throwable) {
                null
            }
            runOnUiThread {
                if (text == null) {
                    statusView.text = getString(R.string.ocr_failed)
                } else {
                    showResults(shapeCandidates(text), text.trim())
                }
            }
        }.start()
    }

    /**
     * Copy the pinned traineddata assets into app-private storage
     * (Tesseract needs real files), then recognise chi_sim+eng.
     * Returns null on any failure; nothing leaves the device.
     */
    private fun runTesseract(bitmap: Bitmap): String? {
        val tessDir = File(filesDir, "tessdata")
        tessDir.mkdirs()
        for (lang in listOf("chi_sim", "eng")) {
            val dest = File(tessDir, "$lang.traineddata")
            if (!dest.isFile || dest.length() == 0L) {
                assets.open("tessdata/$lang.traineddata").use { input ->
                    dest.outputStream().use { input.copyTo(it) }
                }
            }
        }
        val api = TessBaseAPI()
        try {
            if (!api.init(filesDir.absolutePath, "chi_sim+eng")) {
                return null
            }
            api.setImage(bitmap)
            return api.utF8Text
        } finally {
            api.recycle()
        }
    }

    private fun showResults(blocks: List<String>, fullText: String) {
        resultsContainer.removeAllViews()
        if (blocks.isEmpty() || fullText.isBlank()) {
            statusView.text = getString(R.string.ocr_no_text)
            return
        }
        statusView.text = getString(R.string.ocr_tap_to_insert)
        // Full text first, then individual blocks as candidates.
        val candidates = (listOf(fullText) + blocks).distinct()
        candidates.forEach { text ->
            val pad = KeyboardTheme.dpToPx(this, 12f).toInt()
            resultsContainer.addView(TextView(this).apply {
                this.text = text
                textSize = 16f
                setTextColor(KeyboardTheme.TEXT_PRIMARY_COLOR)
                setPadding(pad, pad, pad, pad)
                setOnClickListener {
                    onTextChosen?.invoke(text)
                    finish()
                }
            })
        }
    }

    companion object {
        /**
         * Candidate shaping for recognised text: full text first,
         * then individual non-blank lines, de-duplicated. Pure, so
         * it is unit-testable without the native engine.
         */
        fun shapeCandidates(text: String): List<String> {
            val full = text.trim()
            if (full.isEmpty()) return emptyList()
            val lines = full.lines()
                .map { it.trim() }
                .filter { it.isNotEmpty() }
            return (listOf(full) + lines).distinct()
        }

        private const val REQUEST_CAMERA = 1
        private const val REQUEST_PICK = 2

        /**
         * Set by the IME service before launching; cleared after
         * use. In-process only, never persisted.
         */
        var onTextChosen: ((String) -> Unit)? = null
    }
}
