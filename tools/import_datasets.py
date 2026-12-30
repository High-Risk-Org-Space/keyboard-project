#!/usr/bin/env python3
"""Import ZH/EN lexicons and the Apache-2.0 ChineseHP long-sentence eval set.

Dictionary layers (see ASSETS_ATTRIBUTION.md):
- Clean layer (permissive only): jieba dict.txt frequencies (MIT) as primary
  weights, pinyin readings + THUOCL/starter overlay from the legacy merge as
  fill. Written to zh_clean.tsv. Clean weights are retrained from these
  permissive sources only; they are never copied/transformed from GPL data.
- GPL layer (separable): rime-ice 8105 + base dictionaries (GPL-3.0),
  provenance-tagged in zh_gpl_rime_ice.tsv, merged as coverage fill only.
  Set KB_INCLUDE_GPL=0 (scripts/build-dict.sh --clean) to exclude it;
  trimming the GPL data later is exactly that rebuild.
Tuning constants below were chosen against aggregate kb-sim --eval scores
(ChineseHP 301 cases), never against per-entry GPL weights.
"""

import gzip
import json
import math
import os
import pathlib
import random
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
EXT = ROOT / "data" / "raw" / "external"
RAW = ROOT / "data" / "raw"
EVAL = ROOT / "data" / "eval"

TONE_MAP = str.maketrans({
    "ā": "a", "á": "a", "ǎ": "a", "à": "a",
    "ē": "e", "é": "e", "ě": "e", "è": "e",
    "ī": "i", "í": "i", "ǐ": "i", "ì": "i",
    "ō": "o", "ó": "o", "ǒ": "o", "ò": "o",
    "ū": "u", "ú": "u", "ǔ": "u", "ù": "u",
    "ǖ": "v", "ǘ": "v", "ǚ": "v", "ǜ": "v", "ü": "v",
    "ń": "n", "ň": "n", "ǹ": "n",
    "ḿ": "m",
})

HANZI_RE = re.compile(r"^[\u4e00-\u9fff]+$")
ASCII_SYL_RE = re.compile(r"^[a-z]+$")


def normalize_pinyin(py: str) -> str | None:
    parts = py.strip().lower().translate(TONE_MAP).split()
    if not parts:
        return None
    for p in parts:
        if not ASCII_SYL_RE.match(p):
            return None
    return " ".join(parts)


# Layer tuning constants (aggregate-eval tuned; see module docstring).
JIEBA_A, JIEBA_B = 1.75, 1.0        # clean score = A + B*log10(freq+1)
JIEBA_MIN_SCORE = 2.2               # prune jieba long tail for size
LEGACY_FILL_CAP = 4.5               # legacy-merge fill entries capped here
RIME_A, RIME_B = -0.5, 1.15         # GPL score = A + B*log10(weight+1)
RIME_BASE_MIN_WEIGHT = 2000          # prune rime-ice base long tail for size

# Held-out eval slices: excluded from bigram training so the large eval
# measures generalisation, not memorisation of those exact sentences.
# (Dictionary entries/weights still come from lexicons, so individual
# words in eval sentences are in-vocabulary by design.)
DUYU_HOLDOUT_MOD = 20    # every 20th Duyu row
CSL_HOLDOUT_MOD = 10     # every 10th CSL row
GPL_FILL_CAP = 2.5                  # GPL fill entries capped here


def write_tsv(path: pathlib.Path, entries: dict[tuple[str, str], float], header: str) -> None:
    with path.open("w", encoding="utf-8") as f:
        f.write(f"# {header}\n")
        for (w, py), s in sorted(entries.items(), key=lambda kv: (-kv[1], kv[0][0])):
            f.write(f"{w}\t{py}\t{s:.3f}\n")


def jieba_layer(legacy: dict[tuple[str, str], float]) -> dict[tuple[str, str], float]:
    """Clean primary weights from jieba dict.txt (MIT).

    jieba has frequencies but no pinyin; readings come from the legacy
    permissive merge (pinyin-pro word readings, else per-character readings).
    """
    src = EXT / "jieba_dict.txt"
    if not src.exists():
        return {}
    word_py: dict[str, tuple[str, float]] = {}
    char_py: dict[str, tuple[str, float]] = {}
    for (w, py), s in legacy.items():
        if w not in word_py or s > word_py[w][1]:
            word_py[w] = (py, s)
        if len(w) == 1 and (w not in char_py or s > char_py[w][1]):
            char_py[w] = (py, s)
    out: dict[tuple[str, str], float] = {}
    for line in src.read_text(encoding="utf-8", errors="ignore").splitlines():
        cols = line.split()
        if len(cols) < 2:
            continue
        w = cols[0]
        if not HANZI_RE.match(w) or not (1 <= len(w) <= 6):
            continue
        try:
            freq = int(cols[1])
        except ValueError:
            continue
        score = round(JIEBA_A + JIEBA_B * math.log10(freq + 1), 3)
        if score < JIEBA_MIN_SCORE:
            continue
        if w in word_py:
            py = word_py[w][0]
        elif all(ch in char_py for ch in w):
            py = " ".join(char_py[ch][0] for ch in w)
        else:
            continue
        if len(py.split()) != len(w):
            continue
        key = (w, py)
        out[key] = max(out.get(key, 0.0), score)
    print(f"jieba clean primary: {len(out)} entries")
    return out


def rime_ice_layer() -> dict[tuple[str, str], float]:
    """GPL-3.0 rime-ice 8105 + base dictionaries as a separable layer.

    ext/tencent/sogou layers are deliberately skipped (flat weights /
    murky provenance). Entries are keyed (word, pinyin) so polyphone
    readings survive. This layer is only ever merged as capped fill;
    clean weights never derive from it.
    """
    out: dict[tuple[str, str], float] = {}
    for name, min_weight in (("8105", 0), ("base", RIME_BASE_MIN_WEIGHT)):
        src = EXT / "rime-ice" / f"{name}.dict.yaml"
        if not src.exists():
            return {}
        started = False
        for line in src.read_text(encoding="utf-8", errors="ignore").splitlines():
            if not started:
                if line.strip() == "...":
                    started = True
                continue
            if not line or line.startswith("#"):
                continue
            cols = line.split("\t")
            if len(cols) < 3:
                continue
            w, py = cols[0].strip(), cols[1].strip()
            try:
                weight = float(cols[2])
            except ValueError:
                continue
            if weight < min_weight or len(w) > 8 or not HANZI_RE.match(w):
                continue
            if len(py.split()) != len(w):
                continue
            score = round(RIME_A + RIME_B * math.log10(weight + 1), 3)
            key = (w, py)
            out[key] = max(out.get(key, 0.0), score)
    return out


def import_zh() -> dict[str, tuple[str, float]]:
    src = EXT / "pinyin_pro_complete.json"
    with src.open("r", encoding="utf-8") as f:
        raw_data = json.load(f)

    singles: list[tuple[str, str, float]] = []
    multis: list[tuple[str, str, float]] = []

    for word, info in raw_data.items():
        if not HANZI_RE.match(word) or len(word) > 6:
            continue
        if not isinstance(info, list) or len(info) < 2:
            continue
        py_raw, prob = info[0], info[1]
        if not isinstance(py_raw, str) or not isinstance(prob, (int, float)) or prob <= 0:
            continue
        py = normalize_pinyin(py_raw)
        if not py or len(py.split()) != len(word):
            continue
        score = round(max(1.0, math.log10(prob) + 15.0), 3)
        if len(word) == 1:
            singles.append((word, py, score))
        else:
            multis.append((word, py, score))

    multis.sort(key=lambda x: x[2], reverse=True)
    kept = singles + multis[:80_000]

    merged: dict[tuple[str, str], float] = {}
    for w, py, s in kept:
        key = (w, py)
        if key not in merged or s > merged[key]:
            merged[key] = s

    # Overlay THUOCL domain lexicons (MIT)
    thuocl_dir = EXT / "thuocl"
    if thuocl_dir.exists():
        # Build char -> best pinyin lookup for fallback
        char_py: dict[str, str] = {}
        for w, py, _ in singles:
            if w not in char_py:
                char_py[w] = py
        thuocl_added = 0
        for p in sorted(thuocl_dir.glob("THUOCL_*.txt")):
            is_literary_or_names = p.name in ("THUOCL_poem.txt", "THUOCL_lishimingren.txt")
            for line in p.read_text(encoding="utf-8", errors="ignore").splitlines():
                cols = line.strip().split()
                if len(cols) < 2:
                    continue
                w = cols[0].strip()
                if not HANZI_RE.match(w) or not (2 <= len(w) <= 6):
                    continue
                try:
                    cnt = int(cols[1])
                except ValueError:
                    continue
                if cnt <= 0:
                    continue
                if is_literary_or_names:
                    # Keep rare poetry/historical names below everyday words so they don't hijack common homophones
                    score = round(min(5.2, max(2.0, 1.5 + math.log10(cnt))), 3)
                else:
                    score = round(min(9.2, max(4.5, 4.0 + math.log10(cnt))), 3)
                # Prefer exact pinyin from raw_data if available
                py = None
                if w in raw_data and isinstance(raw_data[w], list) and raw_data[w]:
                    py = normalize_pinyin(str(raw_data[w][0]))
                if not py and all(ch in char_py for ch in w):
                    py = " ".join(char_py[ch] for ch in w)
                if py and len(py.split()) == len(w):
                    key = (w, py)
                    if key not in merged:
                        thuocl_added += 1
                    merged[key] = max(merged.get(key, 0.0), score)
        print(f"THUOCL domain overlay: +{thuocl_added} new terms")

    # Overlay curated conversational starter entries
    starter = RAW / "zh_starter.tsv"
    if starter.exists():
        for line in starter.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            cols = line.split("\t")
            if len(cols) >= 3:
                w, py, s = cols[0], cols[1], float(cols[2])
                key = (w, py)
                merged[key] = max(merged.get(key, 0.0), s)

    # --- Clean layer: jieba (MIT) frequencies primary, legacy merge as fill ---
    clean = jieba_layer(merged)
    if clean:
        for key, s in merged.items():
            if key not in clean:
                clean[key] = min(s, LEGACY_FILL_CAP)
    else:
        clean = dict(merged)
    # In-house curated chat-register lexicon overlays at full weight:
    # conversational phrases formal corpora under-weight.
    chat = RAW / "zh_chat.tsv"
    if chat.exists():
        for line in chat.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            cols = line.split("\t")
            if len(cols) >= 3:
                key = (cols[0], cols[1])
                clean[key] = max(clean.get(key, 0.0), float(cols[2]))
    write_tsv(RAW / "zh_clean.tsv", clean,
              "Clean layer: jieba dict.txt (MIT) primary weights + pinyin-pro/THUOCL/starter fill")
    print(f"ZH clean layer: {len(clean)} entries -> {RAW / 'zh_clean.tsv'}")

    # --- GPL layer: rime-ice (GPL-3.0), separable coverage fill ---
    final = dict(clean)
    if os.environ.get("KB_INCLUDE_GPL", "1") != "0":
        gpl = rime_ice_layer()
        if gpl:
            write_tsv(RAW / "zh_gpl_rime_ice.tsv", gpl,
                      "GPL LAYER: rime-ice 8105+base (GPL-3.0, https://github.com/iDvel/rime-ice); "
                      "separable, exclude with KB_INCLUDE_GPL=0")
            added = 0
            for key, s in gpl.items():
                if key not in final:
                    final[key] = min(s, GPL_FILL_CAP)
                    added += 1
            print(f"ZH GPL rime-ice layer: {len(gpl)} entries, +{added} fill -> final")
        else:
            print("ZH GPL rime-ice layer: source files missing, skipped")
    else:
        print("ZH GPL rime-ice layer: excluded (KB_INCLUDE_GPL=0)")

    out = RAW / "zh_merged.tsv"
    write_tsv(out, final, "Final ZH lexicon: clean layer + optional GPL rime-ice fill (word\\tpinyin\\tfreq)")
    print(f"ZH merged: {len(final)} entries -> {out}")
    # Build word -> pinyin map for eval generation
    word_to_py: dict[str, tuple[str, float]] = {}
    for (w, py), s in merged.items():
        if w not in word_to_py or s > word_to_py[w][1]:
            word_to_py[w] = (py, s)
    return word_to_py


def import_en() -> None:
    src = EXT / "en_freq.txt.gz"
    merged: dict[str, float] = {}
    with gzip.open(src, "rt", encoding="utf-8") as f:
        for idx, line in enumerate(f):
            if idx >= 25_000:
                break
            parts = line.strip().split()
            if len(parts) != 2:
                continue
            word, cnt = parts[0], int(parts[1])
            if not word.isalpha() or cnt <= 0:
                continue
            score = round(max(1.5, math.log10(cnt)), 3)
            merged[word] = score

    starter = RAW / "en_starter.tsv"
    if starter.exists():
        for line in starter.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            cols = line.split("\t")
            if len(cols) >= 2:
                w, s = cols[0], float(cols[1])
                merged[w] = max(merged.get(w, 0.0), s)

    out = RAW / "en_merged.tsv"
    with out.open("w", encoding="utf-8") as f:
        f.write("# Merged MIT BartMassey/wordlists + curated en_starter.tsv (word\\tfreq)\n")
        for w, s in sorted(merged.items(), key=lambda kv: (-kv[1], kv[0])):
            f.write(f"{w}\t{s:.3f}\n")
    print(f"EN merged: {len(merged)} entries -> {out}")


def make_fuzzy_typo(py_syllables: list[str], rng: random.Random) -> tuple[str, str]:
    """Create a realistic fuzzy/sloppy Pinyin variant (zh->z, sh->s, ing->in, etc.)."""
    out = []
    changed = False
    for syl in py_syllables:
        s = syl
        if not changed or rng.random() < 0.35:
            if s.startswith("zh"):
                s = "z" + s[2:]
                changed = True
            elif s.startswith("ch"):
                s = "c" + s[2:]
                changed = True
            elif s.startswith("sh"):
                s = "s" + s[2:]
                changed = True
            elif s.endswith("ing"):
                s = s[:-1]
                changed = True
            elif s.endswith("eng"):
                s = s[:-1]
                changed = True
            elif s.endswith("ang"):
                s = s[:-1]
                changed = True
        out.append(s)
    return "".join(out), ("fuzzy" if changed else "clean")


def build_eval(word_to_py: dict[str, tuple[str, float]]) -> None:
    EVAL.mkdir(parents=True, exist_ok=True)
    src = EXT / "chinesehp_aishell1_test.txt"
    rng = random.Random(42)
    rows: list[tuple[str, str, str]] = []

    for line in src.read_text(encoding="utf-8").splitlines():
        parts = line.strip().split(maxsplit=1)
        if len(parts) != 2:
            continue
        sent = parts[1].replace(" ", "")
        if not (8 <= len(sent) <= 22) or not HANZI_RE.match(sent):
            continue
        syls: list[str] = []
        ok = True
        for ch in sent:
            if ch in word_to_py:
                syls.append(word_to_py[ch][0])
            else:
                ok = False
                break
        if not ok:
            continue
        full_py = "".join(syls)
        rows.append(("clean_long", full_py, sent))
        fuzzy_py, kind = make_fuzzy_typo(syls, rng)
        if kind == "fuzzy":
            rows.append(("fuzzy_long", fuzzy_py, sent))
        if len(rows) >= 300:
            break

    out = EVAL / "chinesehp_eval.tsv"
    with out.open("w", encoding="utf-8") as f:
        f.write("# Evaluation set derived from Apache-2.0 ChineseHP aishell-1 test (kind\\tpinyin\\texpected)\n")
        for kind, py, sent in rows:
            f.write(f"{kind}\t{py}\t{sent}\n")
    print(f"Eval set: {len(rows)} cases -> {out}")


def _char_pinyin(sent: str, word_to_py: dict[str, tuple[str, float]]) -> list[str] | None:
    syls = []
    for ch in sent:
        if ch not in word_to_py:
            return None
        syls.append(word_to_py[ch][0])
    return syls


def _sample(rows: list, cap: int) -> list:
    """Deterministic stride sample of at most `cap` rows."""
    if len(rows) <= cap:
        return rows
    step = len(rows) / cap
    return [rows[int(i * step)] for i in range(cap)]


def build_eval_large(word_to_py: dict[str, tuple[str, float]]) -> None:
    """Large held-out eval (thousands of cases) -> data/eval/large_eval.tsv.

    Sources, all permissive and already in the pipeline:
    - ChineseHP aishell-1 *test* split (Apache-2.0): never used for
      bigram training (train split is), sentences already in the
      301-case chinesehp_eval.tsv are excluded.
    - Duyu/Pinyin-Hanzi (Apache-2.0) held-out slice (every
      DUYU_HOLDOUT_MOD-th row, excluded from bigram training).
      Short rows (mostly names/phrases) tagged duyu_short.
    - CSL (Apache-2.0) held-out slice (every CSL_HOLDOUT_MOD-th row,
      excluded from bigram training): formal/technical register.
    Overlap caveat: dictionary lexicons contain the individual words,
    so this measures sentence decoding/ranking generalisation, not
    unknown-word handling.
    """
    EVAL.mkdir(parents=True, exist_ok=True)
    rng = random.Random(1234)
    rows: list[tuple[str, str, str]] = []

    def add_fuzzy(kind: str, syls: list[str], sent: str) -> None:
        fuzzy_py, fk = make_fuzzy_typo(syls, rng)
        if fk == "fuzzy":
            rows.append((kind, fuzzy_py, sent))

    # --- ChineseHP test split ---
    existing: set[str] = set()
    hp_eval = EVAL / "chinesehp_eval.tsv"
    if hp_eval.exists():
        for line in hp_eval.read_text(encoding="utf-8").splitlines():
            cols = line.split("\t")
            if len(cols) == 3:
                existing.add(cols[2])
    hp_rows: list[tuple[list[str], str]] = []
    src = EXT / "chinesehp_aishell1_test.txt"
    if src.exists():
        seen: set[str] = set()
        for line in src.read_text(encoding="utf-8").splitlines():
            parts = line.strip().split(maxsplit=1)
            if len(parts) != 2:
                continue
            sent = parts[1].replace(" ", "")
            if not (6 <= len(sent) <= 22) or not HANZI_RE.match(sent):
                continue
            if sent in existing or sent in seen:
                continue
            syls = _char_pinyin(sent, word_to_py)
            if syls is None:
                continue
            seen.add(sent)
            hp_rows.append((syls, sent))
    for i, (syls, sent) in enumerate(_sample(hp_rows, 2500)):
        rows.append(("clean_hp", "".join(syls), sent))
        if i % 3 == 0:
            add_fuzzy("fuzzy_hp", syls, sent)

    # --- Duyu held-out slice ---
    duyu_path = EXT / "duyu_pinyin2hanzi_200k.csv"
    chat_rows: list[tuple[list[str], str]] = []
    gen_rows: list[tuple[list[str], str]] = []
    if duyu_path.exists():
        seen = set()
        for idx, line in enumerate(
            duyu_path.read_text(encoding="utf-8", errors="ignore").splitlines()
        ):
            if idx % DUYU_HOLDOUT_MOD != 0:
                continue
            comma = line.find(",")
            if comma <= 0:
                continue
            sent = line[:comma].strip()
            if not (4 <= len(sent) <= 18) or not HANZI_RE.match(sent) or sent in seen:
                continue
            syls = []
            for tok in line[comma + 1:].strip().split():
                syl = re.sub(r"[0-9]", "", tok.lower())
                if not ASCII_SYL_RE.match(syl):
                    syls = []
                    break
                syls.append(syl)
            if len(syls) != len(sent):
                continue
            seen.add(sent)
            (chat_rows if len(sent) <= 8 else gen_rows).append((syls, sent))
    for i, (syls, sent) in enumerate(_sample(chat_rows, 1200)):
        rows.append(("clean_duyu_short", "".join(syls), sent))
        if i % 4 == 0:
            add_fuzzy("fuzzy_duyu_short", syls, sent)
    for i, (syls, sent) in enumerate(_sample(gen_rows, 1500)):
        rows.append(("clean_duyu", "".join(syls), sent))
        if i % 4 == 0:
            add_fuzzy("fuzzy_duyu", syls, sent)

    # --- CSL held-out slice ---
    csl_path = EXT / "csl_2k.jsonl"
    csl_rows: list[tuple[list[str], str]] = []
    if csl_path.exists():
        seen = set()
        for idx, line in enumerate(csl_path.read_text(encoding="utf-8").splitlines()):
            if idx % CSL_HOLDOUT_MOD != 0 or not line.strip():
                continue
            obj = json.loads(line)
            for text in (obj.get("title", ""), obj.get("abstract", "")):
                for seg in re.split(r"[^\u4e00-\u9fff]+", text):
                    if not (8 <= len(seg) <= 22) or seg in seen:
                        continue
                    syls = _char_pinyin(seg, word_to_py)
                    if syls is None:
                        continue
                    seen.add(seg)
                    csl_rows.append((syls, seg))
    for syls, sent in _sample(csl_rows, 400):
        rows.append(("clean_csl", "".join(syls), sent))


    # --- Generated chat-register templates (in-house frames ---
    # Combinatorial everyday sentences; not drawn from any training
    # corpus. Individual words are in-vocabulary; the combinations
    # are held out. Explicit pinyin per segment avoids polyphone
    # errors in the expected reading.
    seg = {
        "今天": "jintian", "明天": "mingtian", "昨天": "zuotian",
        "现在": "xianzai", "等会": "denghui", "晚上": "wanshang",
        "早上": "zaoshang", "我": "wo", "你": "ni", "他": "ta",
        "她": "ta", "我们": "women", "你们": "nimen",
        "想": "xiang", "要": "yao", "去": "qu", "在": "zai",
        "吃饭": "chifan", "睡觉": "shuijiao", "上班": "shangban",
        "上学": "shangxue", "打游戏": "dayouxi", "看电影": "kandianying",
        "买东西": "maidongxi", "回家": "huijia", "出门": "chumen",
        "运动": "yundong", "了": "le", "呢": "ne", "吧": "ba",
        "吗": "ma", "啊": "a", "没": "mei", "有": "you",
        "有点": "youdian", "累": "lei", "饿": "e", "渴": "ke",
        "困": "kun", "忙": "mang", "开心": "kaixin", "难过": "nanguo",
        "一起": "yiqi", "先": "xian", "再": "zai", "还": "hai",
        "已经": "yijing", "快": "kuai", "真的": "zhende",
        "怎么办": "zenmeban", "为什么": "weishenme", "哪里": "nali",
        "什么时候": "shenmeshihou", "多少钱": "duoshaoqian",
        "没问题": "meiwenti", "谢谢": "xiexie", "对不起": "duibuqi",
        "没关系": "meiguanxi", "好的": "haode", "行": "xing",
        "可以": "keyi", "知道": "zhidao", "觉得": "juede",
        "喜欢": "xihuan", "讨厌": "taoyan", "害怕": "haipa",
    }
    times = ["今天", "明天", "昨天", "现在", "等会", "晚上", "早上"]
    # 她 excluded: identical pinyin to 他, indistinguishable.
    subjects = ["我", "你", "他", "我们", "你们"]
    acts = ["吃饭", "睡觉", "上班", "上学", "打游戏", "看电影",
            "买东西", "回家", "出门", "运动"]
    particles = ["了", "呢", "吧", "吗", "啊"]
    adjs = ["累", "饿", "渴", "困", "忙", "开心", "难过"]
    frames: list[list[str]] = []
    for t in times:
        for subj in subjects:
            for act in acts:
                frames.append([t, subj, "想", act])
                frames.append([t, subj, act, "了"])
                frames.append([subj, t, act, "吗"])
    for subj in subjects:
        for act in acts:
            frames.append([subj, "一起", act, "吧"])
            frames.append([subj, "已经", act, "了"])
            frames.append([subj, act, "了", "没"])
            frames.append(["为什么", subj, "没", act])
            frames.append([subj, "什么时候", act])
    for subj in subjects:
        for adj in adjs:
            frames.append([subj, "有点", adj])
            frames.append([subj, "真的", "有点", adj, "啊"])
            frames.append([subj, "觉得", adj, "吗"])
    for subj in subjects:
        for verb in ["喜欢", "讨厌", "害怕", "知道"]:
            for act in acts:
                frames.append([subj, verb, act])
    gen_rows: list[tuple[str, str]] = []
    seen_gen: set[str] = set()
    for parts in frames:
        sent = "".join(parts)
        if sent in seen_gen:
            continue
        seen_gen.add(sent)
        gen_rows.append(("".join(seg[x] for x in parts), sent))
    for py, sent in _sample(gen_rows, 800):
        rows.append(("clean_genchat", py, sent))

    out = EVAL / "large_eval.tsv"
    with out.open("w", encoding="utf-8") as f:
        f.write(
            "# Large held-out eval (kind\\tpinyin\\texpected). Sources: "
            "ChineseHP aishell-1 test (Apache-2.0, excl. 301-case set), "
            "Duyu/Pinyin-Hanzi held-out slice (Apache-2.0), CSL held-out "
            "slice (Apache-2.0). Held-out rows excluded from bigram "
            "training; dictionary words themselves are in-vocabulary.\n"
        )
        for kind, py, sent in rows:
            f.write(f"{kind}\t{py}\t{sent}\n")
    print(f"Large eval set: {len(rows)} cases -> {out}")


def build_bigrams(word_to_py: dict[str, tuple[str, float]]) -> None:
    """Segment ChineseHP (120k), Duyu/Pinyin-Hanzi (200k), and CSL (2k abstracts) for bigrams."""
    from collections import Counter

    vocab = {w: s for w, (_, s) in word_to_py.items()}
    bigram_counts: Counter[tuple[str, str]] = Counter()

    def segment_and_count(text: str) -> None:
        # Split on non-Hanzi boundaries so punctuation breaks bigrams cleanly
        for seg in re.split(r"[^\u4e00-\u9fff]+", text):
            n = len(seg)
            if n < 2:
                continue
            dp_score = [-1e9] * (n + 1)
            dp_prev = [0] * (n + 1)
            dp_score[0] = 0.0
            for i in range(n):
                if dp_score[i] < -1e8:
                    continue
                for l in range(1, min(6, n - i) + 1):
                    sub = seg[i : i + l]
                    w_score = vocab.get(sub)
                    if w_score is None:
                        if l == 1:
                            w_score = 1.0
                        else:
                            continue
                    cand = dp_score[i] + w_score + (l - 1) * 12.0
                    if cand > dp_score[i + l]:
                        dp_score[i + l] = cand
                        dp_prev[i + l] = i
            tokens: list[str] = []
            idx = n
            while idx > 0:
                prev = dp_prev[idx]
                tokens.append(seg[prev:idx])
                idx = prev
            tokens.reverse()
            for a, b in zip(tokens, tokens[1:]):
                bigram_counts[(a, b)] += 1

    train_path = EXT / "chinesehp_aishell1_train.txt"
    if train_path.exists():
        for line in train_path.read_text(encoding="utf-8").splitlines():
            parts = line.strip().split(maxsplit=1)
            if len(parts) == 2:
                segment_and_count(parts[1].replace(" ", ""))

    duyu_path = EXT / "duyu_pinyin2hanzi_200k.csv"
    if duyu_path.exists():
        for idx, line in enumerate(
            duyu_path.read_text(encoding="utf-8", errors="ignore").splitlines()
        ):
            if idx % DUYU_HOLDOUT_MOD == 0:
                continue  # held out for large eval
            comma = line.find(",")
            if comma > 0:
                segment_and_count(line[:comma])

    csl_path = EXT / "csl_2k.jsonl"
    if csl_path.exists():
        for idx, line in enumerate(csl_path.read_text(encoding="utf-8").splitlines()):
            if idx % CSL_HOLDOUT_MOD == 0:
                continue  # held out for large eval
            if not line.strip():
                continue
            obj = json.loads(line)
            segment_and_count(obj.get("title", ""))
            segment_and_count(obj.get("abstract", ""))

    merged_bg: dict[tuple[str, str], float] = {}
    for (a, b), cnt in bigram_counts.most_common(400_000):
        if cnt < 1:
            break
        merged_bg[(a, b)] = round(min(4.8, 0.8 + math.log10(cnt)), 3)

    # Curated English next-word bigrams share the bigram table;
    # keys are ASCII so they never collide with ZH pairs.
    en_bg = RAW / "en_bigrams.tsv"
    if en_bg.exists():
        for line in en_bg.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            cols = line.split("\t")
            if len(cols) >= 3:
                merged_bg[(cols[0], cols[1])] = max(
                    merged_bg.get((cols[0], cols[1]), 0.0), float(cols[2]))
    starter_bg = RAW / "zh_bigrams.tsv"
    if starter_bg.exists():
        for line in starter_bg.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            cols = line.split("\t")
            if len(cols) >= 3:
                a, b, s = cols[0], cols[1], float(cols[2])
                merged_bg[(a, b)] = max(merged_bg.get((a, b), 0.0), s)

    out = RAW / "zh_bigrams_merged.tsv"
    with out.open("w", encoding="utf-8") as f:
        f.write("# Merged ChineseHP + Duyu/Pinyin-Hanzi + CSL bigrams + curated zh_bigrams.tsv\n")
        for (a, b), s in sorted(merged_bg.items(), key=lambda kv: (-kv[1], kv[0])):
            f.write(f"{a}\t{b}\t{s:.3f}\n")
    print(f"Bigrams merged: {len(merged_bg)} pairs -> {out}")


def build_emoji_cldr() -> None:
    """Export bilingual EN/ZH emoji keywords from Unicode CLDR (Unicode-3.0)."""
    zh_path = EXT / "cldr_zh_annotations.json"
    en_path = EXT / "cldr_en_annotations.json"
    if not (zh_path.exists() and en_path.exists()):
        return
    zh_ann = json.loads(zh_path.read_text(encoding="utf-8")).get("annotations", {}).get("annotations", {})
    en_ann = json.loads(en_path.read_text(encoding="utf-8")).get("annotations", {}).get("annotations", {})
    out = RAW / "emoji_cldr.tsv"
    count = 0
    with out.open("w", encoding="utf-8") as f:
        f.write("# Unicode CLDR bilingual emoji keywords (glyph\\tzh_label\\ten_label\\tkeywords)\n")
        for glyph, z in zh_ann.items():
            zh_tts = z.get("tts", [])
            zh_kw = z.get("default", [])
            e = en_ann.get(glyph, {})
            en_tts = e.get("tts", [])
            en_kw = e.get("default", [])
            if not zh_tts and not en_tts:
                continue
            label_zh = zh_tts[0] if zh_tts else ""
            label_en = en_tts[0] if en_tts else ""
            kws = "|".join(dict.fromkeys([*zh_kw, *en_kw]))
            f.write(f"{glyph}\t{label_zh}\t{label_en}\t{kws}\n")
            count += 1
    print(f"Emoji CLDR: {count} entries -> {out}")


if __name__ == "__main__":
    w2p = import_zh()
    import_en()
    build_bigrams(w2p)
    build_eval(w2p)
    build_eval_large(w2p)
    build_emoji_cldr()
