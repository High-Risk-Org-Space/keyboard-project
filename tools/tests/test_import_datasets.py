"""Unit tests for the pure helpers in tools/import_datasets.py.

Run with: python3 -m unittest discover -s tools/tests
"""

import pathlib
import random
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))

import import_datasets as m  # noqa: E402


class NormalizePinyin(unittest.TestCase):
    def test_strips_tones_and_lowercases(self):
        self.assertEqual(m.normalize_pinyin("Zhōng guó"), "zhong guo")

    def test_u_umlaut_becomes_v(self):
        self.assertEqual(m.normalize_pinyin("nǚ"), "nv")
        self.assertEqual(m.normalize_pinyin("lüè"), "lve")

    def test_collapses_whitespace(self):
        self.assertEqual(m.normalize_pinyin("  ni   hao "), "ni hao")

    def test_rejects_empty_and_non_pinyin(self):
        self.assertIsNone(m.normalize_pinyin(""))
        self.assertIsNone(m.normalize_pinyin("   "))
        self.assertIsNone(m.normalize_pinyin("ni3 hao"))
        self.assertIsNone(m.normalize_pinyin("你好"))


class HanziRegex(unittest.TestCase):
    def test_matches_only_pure_hanzi(self):
        self.assertTrue(m.HANZI_RE.match("中国"))
        self.assertFalse(m.HANZI_RE.match("中a"))
        self.assertFalse(m.HANZI_RE.match(""))


class FuzzyTypo(unittest.TestCase):
    def test_first_eligible_syllable_is_always_changed(self):
        out, kind = m.make_fuzzy_typo(["zhong", "guo"], random.Random(1))
        self.assertEqual(kind, "fuzzy")
        self.assertTrue(out.startswith("zong"))

    def test_ing_eng_ang_drop_final_g(self):
        self.assertEqual(m.make_fuzzy_typo(["ming"], random.Random(0)), ("min", "fuzzy"))
        self.assertEqual(m.make_fuzzy_typo(["feng"], random.Random(0)), ("fen", "fuzzy"))
        self.assertEqual(m.make_fuzzy_typo(["tang"], random.Random(0)), ("tan", "fuzzy"))

    def test_unaffected_input_is_clean(self):
        self.assertEqual(m.make_fuzzy_typo(["ni", "hao"], random.Random(0)), ("nihao", "clean"))

    def test_deterministic_for_same_seed(self):
        a = m.make_fuzzy_typo(["shang", "hai", "chang"], random.Random(7))
        b = m.make_fuzzy_typo(["shang", "hai", "chang"], random.Random(7))
        self.assertEqual(a, b)


class DictionaryLayers(unittest.TestCase):
    def test_rime_ice_layer_missing_sources_returns_empty(self):
        import tempfile
        orig = m.EXT
        try:
            m.EXT = pathlib.Path(tempfile.mkdtemp())
            self.assertEqual(m.rime_ice_layer(), {})
            self.assertEqual(m.jieba_layer({}), {})
        finally:
            m.EXT = orig

    def test_rime_ice_layer_parses_header_comments_and_prunes(self):
        import tempfile
        orig = m.EXT
        try:
            tmp = pathlib.Path(tempfile.mkdtemp())
            (tmp / "rime-ice").mkdir()
            header = "---\nname: x\n...\n# comment\n"
            (tmp / "rime-ice" / "8105.dict.yaml").write_text(
                header + "的\tde\t76938354\n行\txing\t1000\n行\thang\t2000\n", encoding="utf-8")
            (tmp / "rime-ice" / "base.dict.yaml").write_text(
                header + "你好\tni hao\t100000\n# 死条目\tsi tiao mu\t99999\n低频词\tdi pin ci\t10\n",
                encoding="utf-8")
            m.EXT = tmp
            layer = m.rime_ice_layer()
            self.assertIn(("的", "de"), layer)
            self.assertIn(("行", "xing"), layer)   # polyphone readings kept
            self.assertIn(("行", "hang"), layer)
            self.assertIn(("你好", "ni hao"), layer)
            self.assertNotIn(("死条目", "si tiao mu"), layer)  # commented out
            self.assertNotIn(("低频词", "di pin ci"), layer)   # below prune threshold
        finally:
            m.EXT = orig


if __name__ == "__main__":
    unittest.main()


class LargeEvalHelpers(unittest.TestCase):
    def test_sample_is_deterministic_stride(self):
        rows = list(range(100))
        self.assertEqual(m._sample(rows, 10), [0, 10, 20, 30, 40, 50, 60, 70, 80, 90])
        self.assertEqual(m._sample(rows[:5], 10), rows[:5])

    def test_holdout_mods(self):
        self.assertEqual(m.DUYU_HOLDOUT_MOD, 20)
        self.assertEqual(m.CSL_HOLDOUT_MOD, 10)

    def test_char_pinyin_requires_known_chars(self):
        w2p = {"中": ("zhong", 1.0), "国": ("guo", 1.0)}
        self.assertEqual(m._char_pinyin("中国", w2p), ["zhong", "guo"])
        self.assertIsNone(m._char_pinyin("中x", w2p))
