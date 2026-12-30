package com.kbime.android.ui

/**
 * Quick Action Bar configuration (spec §8, screens C01/C09):
 * 5 customisable slots + fixed More as the 6th item. More is
 * always present and not removable.
 */
enum class ToolbarAction(val glyph: String, val label: String) {
    CLIP("📋", "Clip"),
    SNIP("✂", "Snip"),
    OCR("🔍", "OCR"),
    AUTO("✓", "Auto"),
    ONE_HAND("📱", "1-Hand"),
    EMOJI("☺", "Emoji"),
    CURSOR("✥", "Cursor"),
    INCOGNITO("🕶", "Incognito"),
    FLOATING("⧉", "Float"),
    SETTINGS("⚙", "Settings"),
    RESIZE("↕", "Resize")
}

object ToolbarConfig {
    const val SLOT_COUNT = 5

    val DEFAULT_SLOTS: List<ToolbarAction> = listOf(
        ToolbarAction.CLIP,
        ToolbarAction.SNIP,
        ToolbarAction.OCR,
        ToolbarAction.AUTO,
        ToolbarAction.ONE_HAND
    )

    /** Parse stored slot names; unknown/short lists fall back per-slot. */
    fun parse(stored: String?): List<ToolbarAction> {
        if (stored.isNullOrBlank()) return DEFAULT_SLOTS
        val names = stored.split(",").map { it.trim() }
        return (0 until SLOT_COUNT).map { i ->
            names.getOrNull(i)
                ?.let { name -> ToolbarAction.values().firstOrNull { it.name == name } }
                ?: DEFAULT_SLOTS[i]
        }
    }

    fun serialize(slots: List<ToolbarAction>): String =
        (0 until SLOT_COUNT).joinToString(",") { i ->
            (slots.getOrNull(i) ?: DEFAULT_SLOTS[i]).name
        }

    /** Cycle a slot to the next action (customiser tap). */
    fun cycle(slots: List<ToolbarAction>, index: Int): List<ToolbarAction> {
        val current = slots.getOrNull(index) ?: return slots
        val all = ToolbarAction.values()
        val next = all[(all.indexOf(current) + 1) % all.size]
        return slots.mapIndexed { i, action -> if (i == index) next else action }
    }
}
