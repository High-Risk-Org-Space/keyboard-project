"""Unit tests for tools/generate_notices.py and scripts/dict-inputs.tsv.

Run with: python3 -m unittest discover -s tools/tests
"""

import pathlib
import re
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))

import generate_notices as gn  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent


class ParseAttribution(unittest.TestCase):
    def test_parses_real_registry(self):
        text = (ROOT / "ASSETS_ATTRIBUTION.md").read_text(encoding="utf-8")
        code_deps, assets = gn.parse_attribution(text)
        ids = {a["id"] for a in assets}
        for expected in ("jieba-dict", "rime-ice", "pinyin-pro-data", "THUOCL"):
            self.assertIn(expected, ids)
        self.assertTrue(code_deps)

    def test_render_gpl_and_clean(self):
        with_gpl = gn.render(ROOT, include_gpl=True)
        self.assertIn("rime-ice", with_gpl)
        self.assertIn("GPL-3.0", with_gpl)
        clean = gn.render(ROOT, include_gpl=False)
        self.assertIn("GPL layer excluded", clean)
        self.assertNotIn("* rime-ice", clean)


class DictInputPins(unittest.TestCase):
    def test_every_pin_is_exact_revision_with_hash(self):
        pins = ROOT / "scripts" / "dict-inputs.tsv"
        rows = [
            line.split("\t")
            for line in pins.read_text(encoding="utf-8").splitlines()
            if line and not line.startswith("#")
        ]
        self.assertGreaterEqual(len(rows), 20)
        names = set()
        for name, condition, dest, url, revision, sha256, _note in rows:
            self.assertNotIn(name, names)
            names.add(name)
            self.assertIn(condition, ("always", "gpl", "onnx"))
            # Revision embedded in URL: never a moving branch.
            self.assertIn(revision, url)
            self.assertRegex(revision, r"^[0-9a-f]{40}$")
            self.assertRegex(sha256, r"^[0-9a-f]{64}$")
            self.assertNotRegex(
                url, r"/(main|master|HEAD)/", f"moving branch in {name}: {url}"
            )
            self.assertTrue(dest.startswith("data/"))

    def test_build_dict_has_no_unpinned_urls(self):
        script = (ROOT / "scripts" / "build-dict.sh").read_text(encoding="utf-8")
        urls = re.findall(r"https?://\S+", script)
        self.assertEqual(urls, [], f"URLs belong in dict-inputs.tsv: {urls}")


if __name__ == "__main__":
    unittest.main()
