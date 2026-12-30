//! Pinyin syllable tables, segmentation (including Jianpin and typo variants), and fuzzy expansion.

use std::collections::HashSet;

use crate::types::FuzzyConfig;

/// All standard Mandarin Pinyin syllables (without tone marks; `ü` is represented as `v`).
pub const VALID_SYLLABLES: &[&str] = &[
    "a", "ai", "an", "ang", "ao", "ba", "bai", "ban", "bang", "bao", "bei", "ben", "beng", "bi",
    "bian", "biao", "bie", "bin", "bing", "bo", "bu", "ca", "cai", "can", "cang", "cao", "ce",
    "cen", "ceng", "cha", "chai", "chan", "chang", "chao", "che", "chen", "cheng", "chi", "chong",
    "chou", "chu", "chua", "chuai", "chuan", "chuang", "chui", "chun", "chuo", "ci", "cong", "cou",
    "cu", "cuan", "cui", "cun", "cuo", "da", "dai", "dan", "dang", "dao", "de", "dei", "den",
    "deng", "di", "dia", "dian", "diao", "die", "ding", "diu", "dong", "dou", "du", "duan", "dui",
    "dun", "duo", "e", "ei", "en", "eng", "er", "fa", "fan", "fang", "fei", "fen", "feng", "fiao",
    "fo", "fou", "fu", "ga", "gai", "gan", "gang", "gao", "ge", "gei", "gen", "geng", "gong",
    "gou", "gu", "gua", "guai", "guan", "guang", "gui", "gun", "guo", "ha", "hai", "han", "hang",
    "hao", "he", "hei", "hen", "heng", "hm", "hng", "hong", "hou", "hu", "hua", "huai", "huan",
    "huang", "hui", "hun", "huo", "ji", "jia", "jian", "jiang", "jiao", "jie", "jin", "jing",
    "jiong", "jiu", "ju", "juan", "jue", "jun", "ka", "kai", "kan", "kang", "kao", "ke", "kei",
    "ken", "keng", "kong", "kou", "ku", "kua", "kuai", "kuan", "kuang", "kui", "kun", "kuo", "la",
    "lai", "lan", "lang", "lao", "le", "lei", "leng", "li", "lia", "lian", "liang", "liao", "lie",
    "lin", "ling", "liu", "lo", "long", "lou", "lu", "luan", "lue", "lun", "luo", "lv", "lve", "m",
    "ma", "mai", "man", "mang", "mao", "me", "mei", "men", "meng", "mi", "mian", "miao", "mie",
    "min", "ming", "miu", "mo", "mou", "mu", "n", "na", "nai", "nan", "nang", "nao", "ne", "nei",
    "nen", "neng", "ng", "ni", "nian", "niang", "niao", "nie", "nin", "ning", "niu", "nong", "nou",
    "nu", "nuan", "nue", "nun", "nuo", "nv", "nve", "o", "ou", "pa", "pai", "pan", "pang", "pao",
    "pei", "pen", "peng", "pi", "pian", "piao", "pie", "pin", "ping", "po", "pou", "pu", "qi",
    "qia", "qian", "qiang", "qiao", "qie", "qin", "qing", "qiong", "qiu", "qu", "quan", "que",
    "qun", "ran", "rang", "rao", "re", "ren", "reng", "ri", "rong", "rou", "ru", "rua", "ruan",
    "rui", "run", "ruo", "sa", "sai", "san", "sang", "sao", "se", "sen", "seng", "sha", "shai",
    "shan", "shang", "shao", "she", "shei", "shen", "sheng", "shi", "shou", "shu", "shua", "shuai",
    "shuan", "shuang", "shui", "shun", "shuo", "si", "song", "sou", "su", "suan", "sui", "sun",
    "suo", "ta", "tai", "tan", "tang", "tao", "te", "tei", "teng", "ti", "tian", "tiao", "tie",
    "ting", "tong", "tou", "tu", "tuan", "tui", "tun", "tuo", "wa", "wai", "wan", "wang", "wei",
    "wen", "weng", "wo", "wu", "xi", "xia", "xian", "xiang", "xiao", "xie", "xin", "xing", "xiong",
    "xiu", "xu", "xuan", "xue", "xun", "ya", "yan", "yang", "yao", "ye", "yi", "yin", "ying", "yo",
    "yong", "you", "yu", "yuan", "yue", "yun", "za", "zai", "zan", "zang", "zao", "ze", "zei",
    "zen", "zeng", "zha", "zhai", "zhan", "zhang", "zhao", "zhe", "zhei", "zhen", "zheng", "zhi",
    "zhong", "zhou", "zhu", "zhua", "zhuai", "zhuan", "zhuang", "zhui", "zhun", "zhuo", "zi",
    "zong", "zou", "zu", "zuan", "zui", "zun", "zuo",
];

/// Valid Pinyin initials (including `zh`, `ch`, `sh`).
pub const VALID_INITIALS: &[&str] = &[
    "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h", "j", "q", "x", "zh", "ch", "sh", "r",
    "z", "c", "s", "y", "w",
];

/// Returns true if `s` is a valid full Pinyin syllable.
pub fn is_valid_syllable(s: &str) -> bool {
    VALID_SYLLABLES.binary_search(&s).is_ok()
}

/// Returns true if `s` is a valid Pinyin initial (for Jianpin).
pub fn is_valid_initial(s: &str) -> bool {
    VALID_INITIALS.contains(&s)
}

/// A segmented Pinyin token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyllableSpan {
    /// Syllable text (lowercase ASCII).
    pub text: String,
    /// Start offset in the raw input.
    pub start: usize,
    /// End offset (exclusive) in the raw input.
    pub end: usize,
    /// The token is an initials-only (jianpin) abbreviation.
    pub is_jianpin: bool,
}

/// Segment an ASCII Pinyin string (may contain `'` separators) into the best
/// sequence of syllable spans, plus a formatted preedit string (e.g. `"zhong'guo"`).
pub fn segment_pinyin(raw: &str, enable_jianpin: bool) -> (Vec<SyllableSpan>, String) {
    let lower = raw.to_ascii_lowercase();
    let mut all_spans = Vec::new();
    let mut preedit_parts = Vec::new();
    let mut offset = 0usize;

    for part in lower.split('\'') {
        if !part.is_empty() {
            let segs = segment_contiguous(part, offset, enable_jianpin);
            for seg in &segs {
                preedit_parts.push(seg.text.clone());
            }
            all_spans.extend(segs);
        }
        offset += part.len() + 1; // account for '\''
    }

    let preedit = preedit_parts.join("'");
    (all_spans, preedit)
}

/// Generate the primary segmentation plus boundary-shifted variants for
/// ambiguous `n`/`g`/`r` + vowel sequences (e.g. `man'e` -> `ma'ne`,
/// `fang'an` -> `fan'gan`). Capped at `max_variants` (at least 1).
pub fn segment_pinyin_variants(
    raw: &str,
    enable_jianpin: bool,
    max_variants: usize,
) -> Vec<(Vec<SyllableSpan>, String)> {
    let primary = segment_pinyin(raw, enable_jianpin);
    let mut variants = vec![primary.clone()];
    let limit = max_variants.max(1);
    if primary.0.len() < 2 || limit == 1 {
        return variants;
    }

    // Erhua: trailing "r" after a full syllable (yihuir -> yi hui er).
    if variants.len() < limit {
        let spans0 = &primary.0;
        if let Some(last) = spans0.last() {
            if last.is_jianpin && last.text == "r" && spans0.len() >= 2 {
                let mut alt = spans0.clone();
                let n = alt.len();
                alt[n - 1] = SyllableSpan {
                    text: "er".to_string(),
                    start: last.start,
                    end: last.end,
                    is_jianpin: false,
                };
                let preedit = alt.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join("'");
                variants.push((alt, preedit));
            }
        }
    }

    let spans = &primary.0;
    for i in 0..spans.len().saturating_sub(1) {
        if variants.len() >= limit {
            break;
        }
        let a = &spans[i];
        let b = &spans[i + 1];
        // Only shift contiguous spans (not separated by an explicit `'`)
        if a.end != b.start || a.is_jianpin || b.is_jianpin || a.text.len() < 2 {
            continue;
        }
        let last_ch = a.text.as_bytes()[a.text.len() - 1];
        if matches!(last_ch, b'n' | b'g' | b'r') {
            let new_a = &a.text[..a.text.len() - 1];
            let new_b = format!("{}{}", last_ch as char, b.text);
            if is_valid_syllable(new_a) && is_valid_syllable(&new_b) {
                let mut alt = spans.clone();
                alt[i] = SyllableSpan {
                    text: new_a.to_string(),
                    start: a.start,
                    end: a.end - 1,
                    is_jianpin: false,
                };
                alt[i + 1] = SyllableSpan {
                    text: new_b,
                    start: b.start - 1,
                    end: b.end,
                    is_jianpin: false,
                };
                let preedit = alt
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<Vec<_>>()
                    .join("'");
                variants.push((alt, preedit));
            }
        }
    }

    // K-best alternative segmentations (kanwangle -> kan'wan'le vs
    // kan'wang'le): the dictionary, not syllable length, should decide.
    // Enumerate full-syllable segmentations with a node cap, cheapest
    // first by (token count, -sum of squared lengths).
    let lower = raw.to_ascii_lowercase();
    if variants.len() < limit && !lower.contains('\'') && lower.len() <= 28
        && lower.bytes().all(|b| b.is_ascii_lowercase())
    {
        let bytes = lower.as_bytes();
        let n = bytes.len();
        let mut found: Vec<(usize, isize, Vec<SyllableSpan>)> = Vec::new();
        let mut stack: Vec<(usize, Vec<SyllableSpan>)> = vec![(0, Vec::new())];
        let mut nodes = 0usize;
        while let Some((pos, spans)) = stack.pop() {
            nodes += 1;
            if nodes > 4000 || found.len() >= 64 {
                break;
            }
            if pos == n {
                if spans.len() >= 2 {
                    let neg_sq: isize = spans.iter()
                        .map(|sp| -((sp.end - sp.start) as isize).pow(2)).sum();
                    found.push((spans.len(), neg_sq, spans));
                }
                continue;
            }
            for len in 1..=(n - pos).min(6) {
                let sub = &lower[pos..pos + len];
                // No single-vowel syllables mid-word: they produce
                // garbage segmentations that outscore real words.
                if is_valid_syllable(sub) && (len >= 2 || pos + len == n) {
                    let mut next = spans.clone();
                    next.push(SyllableSpan {
                        text: sub.to_string(),
                        start: pos,
                        end: pos + len,
                        is_jianpin: false,
                    });
                    stack.push((pos + len, next));
                }
            }
        }
        let primary_tokens = primary.0.len();
        found.retain(|(tokens, _, _)| *tokens == primary_tokens);
        found.sort_by_key(|(tokens, neg_sq, _)| (*tokens, *neg_sq));
        for (_, _, spans) in found {
            if variants.len() >= limit {
                break;
            }
            if variants.iter().any(|(v, _)| *v == spans) {
                continue;
            }
            let preedit = spans.iter().map(|x| x.text.as_str()).collect::<Vec<_>>().join("'");
            variants.push((spans, preedit));
        }
    }

    variants
}

fn qwerty_neighbors(c: u8) -> &'static [u8] {
    match c {
        b'q' => b"wa",
        b'w' => b"qase",
        b'e' => b"wsdr",
        b'r' => b"edft",
        b't' => b"rfgy",
        b'y' => b"tghu",
        b'u' => b"yhji",
        b'i' => b"ujko",
        b'o' => b"iklp",
        b'p' => b"ol",
        b'a' => b"qwsz",
        b's' => b"qawedxz",
        b'd' => b"wersfxc",
        b'f' => b"ertdgcv",
        b'g' => b"rtyfhvb",
        b'h' => b"tyugjbn",
        b'j' => b"yuihknm",
        b'k' => b"uiojlm",
        b'l' => b"iopk",
        b'z' => b"asx",
        b'x' => b"zsdc",
        b'c' => b"xdfv",
        b'v' => b"cfgb",
        b'b' => b"vghn",
        b'n' => b"bhjm",
        b'm' => b"njk",
        _ => b"",
    }
}

/// Generate lightweight Pinyin typo-correction candidates for `raw` when exact
/// segmentation fails to produce a full sentence:
/// 1. Adjacent-character transpositions (e.g. `zhognguo` -> `zhongguo`, `nhiao` -> `nihao`)
/// 2. Missing-`g` nasal expansion (`in`->`ing`, `en`->`eng`, `an`->`ang`)
/// 3. 1-edit QWERTY neighbor substitution on invalid sequences
///
/// Returns `(corrected_raw, penalty)` pairs, capped at `max_corrections`.
pub fn generate_typo_corrections(raw: &str, max_corrections: usize) -> Vec<(String, f64)> {
    let lower = raw.to_ascii_lowercase();
    if lower.len() < 2 || !lower.bytes().all(|b| b.is_ascii_lowercase()) {
        return Vec::new();
    }

    let (orig_spans, _) = segment_pinyin(&lower, true);
    let orig_jianpin = orig_spans.iter().filter(|s| s.is_jianpin).count();
    let mut out: Vec<(String, f64)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(lower.clone());

    let bytes = lower.as_bytes();

    // 1. Adjacent transpositions
    for i in 0..bytes.len().saturating_sub(1) {
        if bytes[i] == bytes[i + 1] {
            continue;
        }
        let mut buf = bytes.to_vec();
        buf.swap(i, i + 1);
        let cand = String::from_utf8(buf).unwrap();
        if !seen.insert(cand.clone()) {
            continue;
        }
        let (sp, _) = segment_pinyin(&cand, true);
        let jp = sp.iter().filter(|s| s.is_jianpin).count();
        if jp < orig_jianpin || (jp == 0 && !sp.is_empty()) {
            out.push((cand, 2.2));
            if out.len() >= max_corrections {
                return out;
            }
        }
    }

    // 2. Missing-`g` nasal expansion (`in`->`ing`, `en`->`eng`, `an`->`ang`)
    for i in 0..bytes.len().saturating_sub(1) {
        if bytes[i + 1] == b'n' && matches!(bytes[i], b'i' | b'e' | b'a') {
            if i + 2 < bytes.len() && bytes[i + 2] == b'g' {
                continue;
            }
            let mut cand = String::with_capacity(lower.len() + 1);
            cand.push_str(&lower[..i + 2]);
            cand.push('g');
            cand.push_str(&lower[i + 2..]);
            if seen.insert(cand.clone()) {
                out.push((cand, 1.8));
                if out.len() >= max_corrections {
                    return out;
                }
            }
        }
    }

    // 3. 1-edit QWERTY neighbor substitution (only if still under cap)
    if orig_jianpin > 0 {
        for i in 0..bytes.len() {
            for &nb in qwerty_neighbors(bytes[i]) {
                let mut buf = bytes.to_vec();
                buf[i] = nb;
                let cand = String::from_utf8(buf).unwrap();
                if !seen.insert(cand.clone()) {
                    continue;
                }
                let (sp, _) = segment_pinyin(&cand, true);
                let jp = sp.iter().filter(|s| s.is_jianpin).count();
                if jp == 0 && sp.len() <= orig_spans.len() {
                    out.push((cand, 2.8));
                    if out.len() >= max_corrections {
                        return out;
                    }
                }
            }
        }
    }

    out
}

/// Dynamic-programming segmentation of a contiguous lowercase ASCII string
/// (no apostrophes). Prefers full syllables over Jianpin initials, and fewer
/// total tokens (greedy-longest tie-break).
fn segment_contiguous(s: &str, base_offset: usize, enable_jianpin: bool) -> Vec<SyllableSpan> {
    let n = s.len();
    if n == 0 {
        return Vec::new();
    }

    // Best cost to reach position i: (jianpin_count, token_count, neg_sum_len_sq)
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    struct Cost(usize, usize, isize);

    let mut dp: Vec<Option<(Cost, usize, bool)>> = vec![None; n + 1];
    dp[0] = Some((Cost(0, 0, 0), 0, false));

    for i in 0..n {
        let Some((cur_cost, _, _)) = dp[i] else {
            continue;
        };
        let max_len = (n - i).min(6);
        // Try full syllables (longest first)
        for len in (1..=max_len).rev() {
            let Some(sub) = s.get(i..i + len) else {
                continue; // not a char boundary (non-ASCII input)
            };
            if is_valid_syllable(sub) {
                let next_cost = Cost(
                    cur_cost.0,
                    cur_cost.1 + 1,
                    cur_cost.2 - (len as isize * len as isize),
                );
                let replace = match dp[i + len] {
                    None => true,
                    Some((existing, _, _)) => next_cost < existing,
                };
                if replace {
                    dp[i + len] = Some((next_cost, i, false));
                }
            }
        }

        // Try Jianpin initials (zh/ch/sh or single char)
        if enable_jianpin {
            for len in [2usize, 1usize] {
                if i + len <= n {
                    let sub = s.get(i..i + len).unwrap_or("");
                    if is_valid_initial(sub) {
                        let next_cost =
                            Cost(cur_cost.0 + 1, cur_cost.1 + 1, cur_cost.2 - (len as isize));
                        let replace = match dp[i + len] {
                            None => true,
                            Some((existing, _, _)) => next_cost < existing,
                        };
                        if replace {
                            dp[i + len] = Some((next_cost, i, true));
                        }
                    }
                }
            }
        }
    }

    // If full DP didn't reach n (e.g. contains 'v' alone or non-pinyin letter),
    // fall back to greedy prefix + raw tail.
    if dp[n].is_none() {
        let mut fallback = Vec::new();
        let mut i = 0;
        while i < n {
            let mut matched = false;
            for len in (1..=(n - i).min(6)).rev() {
                let Some(sub) = s.get(i..i + len) else {
                    continue;
                };
                if is_valid_syllable(sub) {
                    fallback.push(SyllableSpan {
                        text: sub.to_string(),
                        start: base_offset + i,
                        end: base_offset + i + len,
                        is_jianpin: false,
                    });
                    i += len;
                    matched = true;
                    break;
                }
            }
            if !matched {
                // Advance by one whole char so multi-byte input never splits.
                let ch_len = s[i..].chars().next().map_or(1, char::len_utf8);
                fallback.push(SyllableSpan {
                    text: s[i..i + ch_len].to_string(),
                    start: base_offset + i,
                    end: base_offset + i + ch_len,
                    is_jianpin: true,
                });
                i += ch_len;
            }
        }
        return fallback;
    }

    // Reconstruct path
    let mut spans = Vec::new();
    let mut cur = n;
    while cur > 0 {
        let (_, prev, is_jp) = dp[cur].unwrap();
        spans.push(SyllableSpan {
            text: s[prev..cur].to_string(),
            start: base_offset + prev,
            end: base_offset + cur,
            is_jianpin: is_jp,
        });
        cur = prev;
    }
    spans.reverse();
    spans
}

/// Extract the initial of a syllable (e.g. `"zhong"` -> `"zh"`, `"ai"` -> `"a"`).
pub fn syllable_initial(syl: &str) -> &str {
    if syl.starts_with("zh") || syl.starts_with("ch") || syl.starts_with("sh") {
        &syl[..2]
    } else if let Some(c) = syl.chars().next() {
        // Slice by the first char's UTF-8 length so non-ASCII input cannot panic.
        &syl[..c.len_utf8()]
    } else {
        ""
    }
}

/// Expand a single full syllable according to [`FuzzyConfig`].
/// Returns `(variant, penalty)` where `0.0` is exact match.
pub fn expand_fuzzy_syllable(syl: &str, fuzzy: &FuzzyConfig) -> Vec<(String, f64)> {
    let mut out = vec![(syl.to_string(), 0.0)];
    if !fuzzy.any_enabled() {
        return out;
    }

    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(syl.to_string());

    // Initial variants
    let mut initial_variants = vec![syl.to_string()];
    let swap_prefix = |s: &str, a: &str, b: &str| -> Option<String> {
        if let Some(rest) = s.strip_prefix(a) {
            Some(format!("{b}{rest}"))
        } else {
            s.strip_prefix(b).map(|rest| format!("{a}{rest}"))
        }
    };

    if fuzzy.zh_z {
        if let Some(v) = swap_prefix(syl, "zh", "z") {
            initial_variants.push(v);
        }
    }
    if fuzzy.ch_c {
        if let Some(v) = swap_prefix(syl, "ch", "c") {
            initial_variants.push(v);
        }
    }
    if fuzzy.sh_s {
        if let Some(v) = swap_prefix(syl, "sh", "s") {
            initial_variants.push(v);
        }
    }
    if fuzzy.n_l {
        if let Some(v) = swap_prefix(syl, "n", "l") {
            initial_variants.push(v);
        }
    }
    if fuzzy.f_h {
        if let Some(v) = swap_prefix(syl, "f", "h") {
            initial_variants.push(v);
        }
    }
    if fuzzy.r_l {
        if let Some(v) = swap_prefix(syl, "r", "l") {
            initial_variants.push(v);
        }
    }

    // Final variants applied to each initial variant
    let swap_suffix = |s: &str, a: &str, b: &str| -> Option<String> {
        if let Some(stem) = s.strip_suffix(a) {
            if !stem.is_empty() {
                return Some(format!("{stem}{b}"));
            }
        } else if let Some(stem) = s.strip_suffix(b) {
            if !stem.is_empty() {
                return Some(format!("{stem}{a}"));
            }
        }
        None
    };

    let mut all_variants = initial_variants.clone();
    for v in &initial_variants {
        if fuzzy.in_ing {
            if let Some(s) = swap_suffix(v, "ing", "in") {
                all_variants.push(s);
            }
        }
        if fuzzy.en_eng {
            if let Some(s) = swap_suffix(v, "eng", "en") {
                all_variants.push(s);
            }
        }
        if fuzzy.ian_iang {
            if let Some(s) = swap_suffix(v, "iang", "ian") {
                all_variants.push(s);
            }
        }
        if fuzzy.uan_uang {
            if let Some(s) = swap_suffix(v, "uang", "uan") {
                all_variants.push(s);
            }
        }
        if fuzzy.an_ang {
            // Avoid double-matching ian/iang or uan/uang if already handled,
            // but simple suffix swap is fine since we validate against VALID_SYLLABLES.
            if let Some(s) = swap_suffix(v, "ang", "an") {
                all_variants.push(s);
            }
        }
    }

    for v in all_variants {
        if is_valid_syllable(&v) && seen.insert(v.clone()) {
            out.push((v, 0.35));
        }
    }
    out
}

/// Expand a Jianpin initial (e.g. `"z"` with `zh_z` fuzzy -> `["z", "zh"]`).
pub fn expand_fuzzy_initial(init: &str, fuzzy: &FuzzyConfig) -> Vec<(String, f64)> {
    let mut out = vec![(init.to_string(), 0.0)];
    let mut add = |s: &str| {
        if s != init && !out.iter().any(|(x, _)| x == s) {
            out.push((s.to_string(), 0.25));
        }
    };
    if fuzzy.zh_z {
        if init == "z" {
            add("zh");
        } else if init == "zh" {
            add("z");
        }
    }
    if fuzzy.ch_c {
        if init == "c" {
            add("ch");
        } else if init == "ch" {
            add("c");
        }
    }
    if fuzzy.sh_s {
        if init == "s" {
            add("sh");
        } else if init == "sh" {
            add("s");
        }
    }
    if fuzzy.n_l {
        if init == "n" {
            add("l");
        } else if init == "l" {
            add("n");
        }
    }
    if fuzzy.f_h {
        if init == "f" {
            add("h");
        } else if init == "h" {
            add("f");
        }
    }
    if fuzzy.r_l {
        if init == "r" {
            add("l");
        } else if init == "l" {
            add("r");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(spans: &[SyllableSpan]) -> Vec<&str> {
        spans.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn segments_plain_and_apostrophe_input() {
        let (spans, preedit) = segment_pinyin("zhongguo", false);
        assert_eq!(texts(&spans), ["zhong", "guo"]);
        assert_eq!(preedit, "zhong'guo");
        assert!(spans.iter().all(|s| !s.is_jianpin));

        let (spans, preedit) = segment_pinyin("xi'an", false);
        assert_eq!(texts(&spans), ["xi", "an"]);
        assert_eq!(preedit, "xi'an");
        // Offsets account for the explicit separator.
        assert_eq!((spans[1].start, spans[1].end), (3, 5));
    }

    #[test]
    fn segmentation_is_case_insensitive_and_handles_empty() {
        let (spans, _) = segment_pinyin("NiHao", false);
        assert_eq!(texts(&spans), ["ni", "hao"]);
        let (spans, preedit) = segment_pinyin("", true);
        assert!(spans.is_empty());
        assert!(preedit.is_empty());
    }

    #[test]
    fn jianpin_flag_follows_enable_switch() {
        let (spans, _) = segment_pinyin("zg", true);
        assert!(!spans.is_empty());
        assert!(spans.iter().all(|s| s.is_jianpin));
        // Fully valid syllables are never jianpin, enabled or not.
        for enabled in [true, false] {
            let (spans, _) = segment_pinyin("nihao", enabled);
            assert!(spans.iter().all(|s| !s.is_jianpin), "enabled={enabled}");
        }
    }

    #[test]
    fn variants_primary_first_and_capped() {
        let one = segment_pinyin_variants("fangan", false, 1);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0], segment_pinyin("fangan", false));
        // Zero is treated as one.
        assert_eq!(segment_pinyin_variants("fangan", false, 0).len(), 1);

        let many = segment_pinyin_variants("fangan", false, 8);
        assert_eq!(many[0], segment_pinyin("fangan", false));
        assert!(many.len() <= 8);
        let preedits: Vec<&str> = many.iter().map(|v| v.1.as_str()).collect();
        assert!(preedits.contains(&"fan'gan"), "{preedits:?}");
        // Single-syllable input has no alternatives.
        assert_eq!(segment_pinyin_variants("ni", false, 8).len(), 1);
    }

    #[test]
    fn typo_corrections_transposition_and_missing_g() {
        let c = generate_typo_corrections("zhognguo", 8);
        assert!(c.iter().any(|(s, _)| s == "zhongguo"), "{c:?}");
        let c = generate_typo_corrections("qinkuang", 8);
        assert!(c.iter().any(|(s, _)| s == "qingkuang"), "{c:?}");
    }

    #[test]
    fn typo_corrections_penalties_positive_unique_and_limited() {
        for raw in ["zhognguo", "qinkuang", "nhiao", "xinqing"] {
            let all = generate_typo_corrections(raw, 100);
            assert!(!all.is_empty(), "{raw}");
            assert!(all.iter().all(|(_, p)| *p > 0.0), "{raw}: {all:?}");
            assert!(all.iter().all(|(s, _)| s != raw), "{raw}: {all:?}");
            let mut seen = HashSet::new();
            assert!(all.iter().all(|(s, _)| seen.insert(s.clone())), "{raw}");
            for limit in [1, 2] {
                assert!(generate_typo_corrections(raw, limit).len() <= limit);
            }
        }
    }

    #[test]
    fn typo_corrections_reject_unsuitable_input() {
        assert!(generate_typo_corrections("", 8).is_empty());
        assert!(generate_typo_corrections("a", 8).is_empty());
        assert!(generate_typo_corrections("ni3hao", 8).is_empty());
        assert!(generate_typo_corrections("ni hao", 8).is_empty());
    }

    #[test]
    fn syllable_table_is_sorted_and_unique_for_binary_search() {
        assert!(VALID_SYLLABLES.windows(2).all(|w| w[0] < w[1]));
        for s in VALID_SYLLABLES {
            assert!(is_valid_syllable(s), "{s}");
        }
        assert!(!is_valid_syllable("xyz") && !is_valid_syllable(""));
    }

    #[test]
    fn valid_initials_and_syllable_initial() {
        assert!(is_valid_initial("zh") && is_valid_initial("b"));
        assert!(!is_valid_initial("qq"));
        assert_eq!(syllable_initial("zhong"), "zh");
        assert_eq!(syllable_initial("ai"), "a");
        assert_eq!(syllable_initial(""), "");
        // Non-ASCII input must not panic on a char boundary.
        assert_eq!(syllable_initial("中guo"), "中");
    }

    #[test]
    fn fuzzy_expansion_exact_first_and_only_valid_syllables() {
        let none = expand_fuzzy_syllable("zhong", &FuzzyConfig::none());
        assert_eq!(none, vec![("zhong".to_string(), 0.0)]);
        let all = expand_fuzzy_syllable("zhong", &FuzzyConfig::all());
        assert_eq!(all[0], ("zhong".to_string(), 0.0));
        assert!(all.iter().any(|(v, p)| v == "zong" && *p > 0.0));
        assert!(all.iter().all(|(v, _)| is_valid_syllable(v)));
    }

    #[test]
    fn fuzzy_syllable_expansion_per_flag() {
        let only = |f: fn(&mut FuzzyConfig)| {
            let mut c = FuzzyConfig::none();
            f(&mut c);
            c
        };
        let variants = |syl: &str, c: &FuzzyConfig| -> Vec<String> {
            expand_fuzzy_syllable(syl, c)
                .into_iter()
                .map(|(v, _)| v)
                .collect()
        };
        type Case = (
            &'static str,
            fn(&mut FuzzyConfig),
            &'static str,
            &'static str,
        );
        let cases: [Case; 11] = [
            ("zhi", |c| c.zh_z = true, "zhi", "zi"),
            ("ci", |c| c.ch_c = true, "ci", "chi"),
            ("shi", |c| c.sh_s = true, "shi", "si"),
            ("na", |c| c.n_l = true, "na", "la"),
            ("fu", |c| c.f_h = true, "fu", "hu"),
            ("ri", |c| c.r_l = true, "ri", "li"),
            ("xin", |c| c.in_ing = true, "xin", "xing"),
            ("zhen", |c| c.en_eng = true, "zhen", "zheng"),
            ("fan", |c| c.an_ang = true, "fan", "fang"),
            ("xian", |c| c.ian_iang = true, "xian", "xiang"),
            ("zhuan", |c| c.uan_uang = true, "zhuan", "zhuang"),
        ];
        for (syl, set, first, other) in cases {
            let v = variants(syl, &only(set));
            assert_eq!(v[0], syl);
            assert!(v.contains(&other.to_string()), "{syl} -> {other}: {v:?}");
            assert!(v.contains(&first.to_string()));
            // Fuzzy variants carry a positive penalty; exact match stays 0.
            let full = expand_fuzzy_syllable(syl, &only(set));
            assert_eq!(full[0].1, 0.0);
            assert!(full[1..].iter().all(|(_, p)| *p > 0.0));
        }
        // A disabled flag does not leak into other pairs.
        let v = variants("zhi", &only(|c| c.n_l = true));
        assert_eq!(v, vec!["zhi".to_string()]);
    }

    #[test]
    fn fuzzy_initial_expansion_covers_every_pair_both_ways() {
        let pairs = [
            ("zh", "z"),
            ("ch", "c"),
            ("sh", "s"),
            ("n", "l"),
            ("f", "h"),
            ("r", "l"),
        ];
        let all = FuzzyConfig::all();
        for (a, b) in pairs {
            let ea: Vec<_> = expand_fuzzy_initial(a, &all)
                .into_iter()
                .map(|(v, _)| v)
                .collect();
            let eb: Vec<_> = expand_fuzzy_initial(b, &all)
                .into_iter()
                .map(|(v, _)| v)
                .collect();
            assert!(ea.contains(&b.to_string()), "{a}->{b}");
            assert!(eb.contains(&a.to_string()), "{b}->{a}");
        }
        // No flags: only the exact initial.
        assert_eq!(expand_fuzzy_initial("zh", &FuzzyConfig::none()).len(), 1);
        // No duplicates even when several pairs touch the same initial ("l").
        let l = expand_fuzzy_initial("l", &all);
        let mut names: Vec<_> = l.iter().map(|(v, _)| v.clone()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), l.len());
    }

    #[test]
    fn fuzzy_initial_expansion() {
        let cfg = FuzzyConfig {
            zh_z: true,
            ..FuzzyConfig::none()
        };
        let z = expand_fuzzy_initial("z", &cfg);
        assert_eq!(z[0].0, "z");
        assert!(z.iter().any(|(v, _)| v == "zh"));
        assert_eq!(expand_fuzzy_initial("b", &cfg).len(), 1);
    }

    #[test]
    fn pinyin_helpers_tolerate_non_ascii_and_odd_input() {
        let odd = [
            "",
            "'",
            "''",
            "'a'",
            "é",
            "zhōng",
            "中国",
            "ni😀hao",
            "a\u{0}b",
            "ZHONG'Guo",
            "vvvv",
            "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
        ];
        let all = FuzzyConfig::all();
        for s in odd {
            for jp in [false, true] {
                let _ = segment_pinyin(s, jp);
                let _ = segment_pinyin_variants(s, jp, 4);
            }
            let _ = generate_typo_corrections(s, 5);
            let _ = syllable_initial(s);
            let _ = expand_fuzzy_syllable(s, &all);
            let _ = expand_fuzzy_initial(s, &all);
            let _ = is_valid_syllable(s);
            let _ = is_valid_initial(s);
        }
    }

    #[test]
    fn non_ascii_char_becomes_single_raw_span() {
        let (spans, preedit) = segment_pinyin("niéhao", true);
        assert_eq!(preedit, "ni'é'hao");
        let é = spans.iter().find(|s| s.text == "é").unwrap();
        assert_eq!(é.end - é.start, 2);
    }
}
