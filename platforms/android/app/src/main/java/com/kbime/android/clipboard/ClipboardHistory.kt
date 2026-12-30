package com.kbime.android.clipboard

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Clipboard history (2026-12-29 spec §1): history is wanted, with
 * NO automatic sensitive-content determination — the user judges,
 * deletes, pins or clears. Security is containment: entries live
 * encrypted in app-private storage, are never transmitted, and
 * other apps only get the text when the user pastes it. Incognito
 * and sensitive fields pause recording (user-chosen privacy, not
 * content classification).
 */
data class ClipboardEntry(
    val id: Long,
    val text: String,
    val pinned: Boolean,
    val createdAtMs: Long,
    /**
     * The copying app flagged this clip EXTRA_IS_SENSITIVE
     * (user decision 2026-12-30): still stored, but the drawer
     * masks it until the user taps to reveal. This is the source
     * app's flag, not keyboard content classification.
     */
    val sensitiveFlagged: Boolean = false
)

/** Pure history rules: dedupe, cap, 1-hour auto-clear of unpinned. */
object ClipboardHistoryPolicy {
    const val MAX_ENTRIES = 100
    const val AUTO_CLEAR_MS = 60L * 60L * 1000L

    fun add(
        entries: List<ClipboardEntry>,
        text: String,
        nowMs: Long,
        nextId: Long,
        sensitiveFlagged: Boolean = false
    ): List<ClipboardEntry> {
        if (text.isEmpty()) return entries
        val existing = entries.firstOrNull { it.text == text }
        val entry = ClipboardEntry(
            id = existing?.id ?: nextId,
            text = text,
            pinned = existing?.pinned ?: false,
            createdAtMs = nowMs,
            // A flagged copy masks the entry even if an earlier
            // unflagged copy of the same text exists.
            sensitiveFlagged = sensitiveFlagged ||
                (existing?.sensitiveFlagged ?: false)
        )
        val rest = entries.filter { it.text != text }
        // Pinned entries are never evicted by the cap.
        val merged = listOf(entry) + rest
        val pinned = merged.filter { it.pinned }
        val unpinned = merged.filter { !it.pinned }
            .take((MAX_ENTRIES - pinned.size).coerceAtLeast(0))
        return (pinned + unpinned).sortedByDescending { it.createdAtMs }
    }

    fun prune(
        entries: List<ClipboardEntry>,
        nowMs: Long,
        autoClearEnabled: Boolean
    ): List<ClipboardEntry> {
        if (!autoClearEnabled) return entries
        return entries.filter {
            it.pinned || nowMs - it.createdAtMs < AUTO_CLEAR_MS
        }
    }

    fun setPinned(
        entries: List<ClipboardEntry>,
        id: Long,
        pinned: Boolean
    ): List<ClipboardEntry> =
        entries.map { if (it.id == id) it.copy(pinned = pinned) else it }

    fun edit(
        entries: List<ClipboardEntry>,
        id: Long,
        text: String
    ): List<ClipboardEntry> =
        entries.map { if (it.id == id) it.copy(text = text) else it }

    fun remove(entries: List<ClipboardEntry>, id: Long): List<ClipboardEntry> =
        entries.filter { it.id != id }

    fun clearUnpinned(entries: List<ClipboardEntry>): List<ClipboardEntry> =
        entries.filter { it.pinned }
}

/**
 * Encrypted app-private persistence. AES-GCM with an Android
 * Keystore key; the file never contains plaintext. If the keystore
 * is unavailable the store fails closed to in-memory only — history
 * is never written unencrypted.
 */
class ClipboardHistoryStore(
    private val file: File,
    private val encrypt: (ByteArray) -> ByteArray? = KeystoreCipher::encrypt,
    private val decrypt: (ByteArray) -> ByteArray? = KeystoreCipher::decrypt
) {
    constructor(context: Context) : this(
        File(context.filesDir, "clipboard_history.enc")
    )

    fun load(): List<ClipboardEntry> {
        val bytes = try {
            if (file.exists()) file.readBytes() else return emptyList()
        } catch (_: Throwable) {
            return emptyList()
        }
        val plain = decrypt(bytes) ?: return emptyList()
        return try {
            val arr = JSONArray(String(plain, Charsets.UTF_8))
            (0 until arr.length()).map { i ->
                val obj = arr.getJSONObject(i)
                ClipboardEntry(
                    id = obj.getLong("id"),
                    text = obj.getString("text"),
                    pinned = obj.getBoolean("pinned"),
                    createdAtMs = obj.getLong("createdAtMs"),
                    sensitiveFlagged = obj.optBoolean("sensitiveFlagged", false)
                )
            }
        } catch (_: Throwable) {
            emptyList()
        }
    }

    /** Returns false when encryption is unavailable (fail closed). */
    fun save(entries: List<ClipboardEntry>): Boolean {
        val arr = JSONArray()
        entries.forEach { entry ->
            arr.put(JSONObject().apply {
                put("id", entry.id)
                put("text", entry.text)
                put("pinned", entry.pinned)
                put("createdAtMs", entry.createdAtMs)
                put("sensitiveFlagged", entry.sensitiveFlagged)
            })
        }
        val encrypted = encrypt(arr.toString().toByteArray(Charsets.UTF_8))
            ?: return false
        return try {
            val tmp = File(file.parentFile, file.name + ".tmp")
            tmp.writeBytes(encrypted)
            tmp.renameTo(file)
            true
        } catch (_: Throwable) {
            false
        }
    }
}

/** AES-GCM via Android Keystore; IV prepended to the ciphertext. */
object KeystoreCipher {
    private const val ALIAS = "kb_clipboard_history"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val IV_BYTES = 12

    private fun key(): SecretKey? = try {
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keyStore.getEntry(ALIAS, null) as? KeyStore.SecretKeyEntry)?.secretKey
            ?: KeyGenerator.getInstance(
                KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore"
            ).apply {
                init(
                    KeyGenParameterSpec.Builder(
                        ALIAS,
                        KeyProperties.PURPOSE_ENCRYPT or
                            KeyProperties.PURPOSE_DECRYPT
                    )
                        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                        .build()
                )
            }.generateKey()
    } catch (_: Throwable) {
        null
    }

    fun encrypt(plain: ByteArray): ByteArray? = try {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key() ?: return null)
        cipher.iv + cipher.doFinal(plain)
    } catch (_: Throwable) {
        null
    }

    fun decrypt(data: ByteArray): ByteArray? = try {
        if (data.size <= IV_BYTES) return null
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(
            Cipher.DECRYPT_MODE, key() ?: return null,
            GCMParameterSpec(128, data.copyOfRange(0, IV_BYTES))
        )
        cipher.doFinal(data.copyOfRange(IV_BYTES, data.size))
    } catch (_: Throwable) {
        null
    }
}
