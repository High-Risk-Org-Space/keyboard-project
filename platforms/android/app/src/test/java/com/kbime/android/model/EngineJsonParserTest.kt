package com.kbime.android.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class EngineJsonParserTest {

    @Test
    fun parsesValidEngineOutputJson() {
        val json = """
            {
              "consumed": true,
              "commitText": null,
              "preeditText": "zhong'guo",
              "preeditCursor": 9,
              "mode": 0,
              "highlightedIndex": 0,
              "candidates": [
                {"text": "中国", "reading": "zhong guo", "comment": null, "score": 12.5, "kind": 0},
                {"text": "忠告", "reading": "zhong gao", "comment": "n.", "score": 8.1, "kind": 0}
              ]
            }
        """.trimIndent()

        val out = EngineJsonParser.parseOutput(json)
        assertTrue(out.consumed)
        assertNull(out.commitText)
        assertEquals("zhong'guo", out.preeditText)
        assertEquals(9, out.preeditCursor)
        assertEquals(InputMode.ZH, out.mode)
        assertEquals(2, out.candidates.size)
        assertEquals("中国", out.candidates[0].text)
        assertEquals("n.", out.candidates[1].comment)
    }

    @Test
    fun parsesEmojiAndSnippetLists() {
        val emojiJson = """[{"glyph":"😀","name":"grinning","category":"emoji"}]"""
        val emojis = EngineJsonParser.parseEmojiList(emojiJson)
        assertEquals(1, emojis.size)
        assertEquals("😀", emojis[0].glyph)

        val snippetJson =
            """[{"id":42,"trigger":"addr","label":"Address","text":"hello","pinned":true},""" +
                """{"id":43,"trigger":null,"label":"Sign-off","text":"bye","pinned":false}]"""
        val snippets = EngineJsonParser.parseSnippetList(snippetJson)
        assertEquals(2, snippets.size)
        assertEquals(42L, snippets[0].id)
        assertEquals("addr", snippets[0].trigger)
        assertTrue(snippets[0].pinned)
        assertNull(snippets[1].trigger)
    }

    @Test
    fun handlesEmptyOrInvalidJsonGracefully() {
        val out = EngineJsonParser.parseOutput("{invalid", InputMode.EN)
        assertFalse(out.consumed)
        assertEquals(InputMode.EN, out.mode)
        assertTrue(out.candidates.isEmpty())
    }
}
