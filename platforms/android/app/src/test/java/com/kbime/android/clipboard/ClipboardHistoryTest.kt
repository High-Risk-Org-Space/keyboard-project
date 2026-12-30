package com.kbime.android.clipboard

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

/** Clipboard history rules + encrypted store (spec §1). */
class ClipboardHistoryTest {

    private val hour = ClipboardHistoryPolicy.AUTO_CLEAR_MS

    @Test
    fun addDedupesAndMovesToFront() {
        var entries = emptyList<ClipboardEntry>()
        entries = ClipboardHistoryPolicy.add(entries, "alpha", 1000, 1)
        entries = ClipboardHistoryPolicy.add(entries, "beta", 2000, 2)
        entries = ClipboardHistoryPolicy.add(entries, "alpha", 3000, 3)
        assertEquals(2, entries.size)
        assertEquals("alpha", entries.first().text)
        assertEquals(3000, entries.first().createdAtMs)
    }

    @Test
    fun unpinnedAutoClearAfterOneHourPinnedPersist() {
        var entries = emptyList<ClipboardEntry>()
        entries = ClipboardHistoryPolicy.add(entries, "old", 0, 1)
        entries = ClipboardHistoryPolicy.add(entries, "keep", 0, 2)
        entries = ClipboardHistoryPolicy.setPinned(entries, 2, true)
        entries = ClipboardHistoryPolicy.add(entries, "fresh", hour, 3)
        val pruned = ClipboardHistoryPolicy.prune(entries, hour, true)
        assertEquals(setOf("keep", "fresh"), pruned.map { it.text }.toSet())
        // Toggle off: nothing auto-clears.
        val kept = ClipboardHistoryPolicy.prune(entries, hour * 10, false)
        assertEquals(3, kept.size)
    }

    @Test
    fun pinEditDeleteClearUnpinned() {
        var entries = emptyList<ClipboardEntry>()
        entries = ClipboardHistoryPolicy.add(entries, "a", 1, 1)
        entries = ClipboardHistoryPolicy.add(entries, "b", 2, 2)
        entries = ClipboardHistoryPolicy.setPinned(entries, 1, true)
        entries = ClipboardHistoryPolicy.edit(entries, 2, "b-edited")
        assertEquals("b-edited", entries.first { it.id == 2L }.text)
        entries = ClipboardHistoryPolicy.clearUnpinned(entries)
        assertEquals(listOf("a"), entries.map { it.text })
        entries = ClipboardHistoryPolicy.remove(entries, 1)
        assertTrue(entries.isEmpty())
    }

    @Test
    fun capNeverEvictsPinned() {
        var entries = emptyList<ClipboardEntry>()
        entries = ClipboardHistoryPolicy.add(entries, "pinned", 0, 1)
        entries = ClipboardHistoryPolicy.setPinned(entries, 1, true)
        for (i in 2..150) {
            entries = ClipboardHistoryPolicy.add(entries, "item$i", i.toLong(), i.toLong())
        }
        assertEquals(ClipboardHistoryPolicy.MAX_ENTRIES, entries.size)
        assertTrue(entries.any { it.text == "pinned" && it.pinned })
    }

    @Test
    fun storeRoundTripsAndFileIsNotPlaintext() {
        val dir = Files.createTempDirectory("clip-test").toFile()
        val file = File(dir, "history.enc")
        // Fake cipher: byte flip, enough to prove no plaintext at rest.
        val flip: (ByteArray) -> ByteArray? = { data ->
            ByteArray(data.size) { i -> (data[i].toInt() xor 0x5A).toByte() }
        }
        val store = ClipboardHistoryStore(file, flip, flip)
        val entries = listOf(
            ClipboardEntry(1, "secret-marker-text", true, 1234),
            ClipboardEntry(2, "second", false, 5678)
        )
        assertTrue(store.save(entries))
        assertFalse(file.readText().contains("secret-marker-text"))
        assertEquals(entries, store.load())
    }

    @Test
    fun sensitiveFlagPersistsAndMasksByPolicy() {
        var entries = emptyList<ClipboardEntry>()
        entries = ClipboardHistoryPolicy.add(entries, "plain", 1, 1)
        entries = ClipboardHistoryPolicy.add(
            entries, "flagged", 2, 2, sensitiveFlagged = true
        )
        assertFalse(entries.first { it.text == "plain" }.sensitiveFlagged)
        assertTrue(entries.first { it.text == "flagged" }.sensitiveFlagged)
        // Re-copying the same text unflagged does not unmask it.
        entries = ClipboardHistoryPolicy.add(entries, "flagged", 3, 3)
        assertTrue(entries.first { it.text == "flagged" }.sensitiveFlagged)
        // Flag round-trips through the encrypted store.
        val dir = Files.createTempDirectory("clip-test3").toFile()
        val flip: (ByteArray) -> ByteArray? = { data ->
            ByteArray(data.size) { i -> (data[i].toInt() xor 0x5A).toByte() }
        }
        val store = ClipboardHistoryStore(File(dir, "history.enc"), flip, flip)
        assertTrue(store.save(entries))
        assertEquals(entries, store.load())
    }

    @Test
    fun storeFailsClosedWithoutEncryption() {
        val dir = Files.createTempDirectory("clip-test2").toFile()
        val file = File(dir, "history.enc")
        val store = ClipboardHistoryStore(file, { null }, { null })
        assertFalse(store.save(listOf(ClipboardEntry(1, "x", false, 1))))
        assertFalse(file.exists())
        assertTrue(store.load().isEmpty())
    }
}
