//! Built-in emoji / symbol / kaomoji catalog, plus optional CLDR keyword TSV loading.

use std::path::Path;

use crate::types::{EmojiCategory, EmojiEntry};

/// Built-in emoji, symbol, and kaomoji catalog (augmented at runtime if `emoji_cldr.tsv` is present).
pub fn builtin_catalog() -> Vec<EmojiEntry> {
    let raw: &[(&str, EmojiCategory, &str, &[&str])] = &[
        // Emoji (EN + ZH/Pinyin keywords)
        (
            "😀",
            EmojiCategory::Emoji,
            "grinning face 笑脸",
            &["smile", "happy", "xiao", "kaixin", "开心", "笑"],
        ),
        (
            "😂",
            EmojiCategory::Emoji,
            "face with tears of joy 笑哭",
            &["laugh", "lol", "haha", "daxiao", "xiaoku", "笑哭", "大笑"],
        ),
        (
            "😊",
            EmojiCategory::Emoji,
            "smiling face 微笑",
            &["blush", "happy", "weixiao", "微笑", "开心"],
        ),
        (
            "😍",
            EmojiCategory::Emoji,
            "heart eyes 花痴",
            &["love", "like", "xihuan", "喜欢", "花痴"],
        ),
        (
            "🤔",
            EmojiCategory::Emoji,
            "thinking face 思考",
            &["think", "hmm", "sikao", "思考", "想"],
        ),
        (
            "😎",
            EmojiCategory::Emoji,
            "smiling face with sunglasses 墨镜",
            &["cool", "ku", "酷"],
        ),
        (
            "😭",
            EmojiCategory::Emoji,
            "loudly crying face 大哭",
            &["cry", "sad", "ku", "nanguo", "大哭", "难过"],
        ),
        (
            "😅",
            EmojiCategory::Emoji,
            "grinning face with sweat 汗",
            &["sweat", "awkward", "ganga", "尴尬"],
        ),
        (
            "👍",
            EmojiCategory::Emoji,
            "thumbs up 点赞",
            &["ok", "good", "zan", "bang", "点赞", "赞", "棒"],
        ),
        (
            "👎",
            EmojiCategory::Emoji,
            "thumbs down 踩",
            &["bad", "cai", "差评"],
        ),
        (
            "👏",
            EmojiCategory::Emoji,
            "clapping hands 鼓掌",
            &["clap", "guzhang", "鼓掌"],
        ),
        (
            "🙏",
            EmojiCategory::Emoji,
            "folded hands 感谢",
            &["please", "thanks", "xiexie", "baituo", "谢谢", "拜托"],
        ),
        (
            "❤️",
            EmojiCategory::Emoji,
            "red heart 爱心",
            &["heart", "love", "xin", "ai", "爱心", "喜欢", "爱"],
        ),
        (
            "🔥",
            EmojiCategory::Emoji,
            "fire 火",
            &["fire", "hot", "huo", "火"],
        ),
        (
            "✨",
            EmojiCategory::Emoji,
            "sparkles 闪亮",
            &["sparkle", "star", "shining", "闪亮"],
        ),
        (
            "🎉",
            EmojiCategory::Emoji,
            "party popper 庆祝",
            &["party", "congrats", "qingzhu", "庆祝", "恭喜"],
        ),
        (
            "🚀",
            EmojiCategory::Emoji,
            "rocket 火箭",
            &["rocket", "fast", "huojian", "火箭"],
        ),
        (
            "💻",
            EmojiCategory::Emoji,
            "laptop 电脑",
            &["code", "computer", "diannao", "电脑", "代码"],
        ),
        (
            "☕",
            EmojiCategory::Emoji,
            "hot beverage 咖啡",
            &["coffee", "tea", "kafei", "咖啡"],
        ),
        (
            "🌞",
            EmojiCategory::Emoji,
            "sun with face 太阳",
            &["sun", "morning", "taiyang", "太阳", "早安"],
        ),
        (
            "🌙",
            EmojiCategory::Emoji,
            "crescent moon 月亮",
            &["moon", "night", "yueliang", "月亮", "晚安"],
        ),
        (
            "⚡",
            EmojiCategory::Emoji,
            "high voltage 闪电",
            &["lightning", "fast", "shandian", "闪电"],
        ),
        (
            "✅",
            EmojiCategory::Emoji,
            "check mark 完成",
            &["check", "done", "yes", "dui", "完成", "对"],
        ),
        (
            "❌",
            EmojiCategory::Emoji,
            "cross mark 错误",
            &["cross", "no", "wrong", "cuo", "错误", "错"],
        ),
        (
            "💪",
            EmojiCategory::Emoji,
            "flexed biceps 加油",
            &["strong", "jiayou", "加油"],
        ),
        (
            "🤝",
            EmojiCategory::Emoji,
            "handshake 握手",
            &["deal", "woshou", "合作", "握手"],
        ),
        (
            "🎁",
            EmojiCategory::Emoji,
            "wrapped gift 礼物",
            &["gift", "liwu", "礼物"],
        ),
        (
            "🎂",
            EmojiCategory::Emoji,
            "birthday cake 蛋糕",
            &["birthday", "cake", "shengri", "生日", "蛋糕"],
        ),
        // Symbols
        (
            "→",
            EmojiCategory::Symbol,
            "right arrow",
            &["arrow", "right", "jiantou", "箭头"],
        ),
        (
            "←",
            EmojiCategory::Symbol,
            "left arrow",
            &["arrow", "left", "jiantou"],
        ),
        (
            "↑",
            EmojiCategory::Symbol,
            "up arrow",
            &["arrow", "up", "jiantou"],
        ),
        (
            "↓",
            EmojiCategory::Symbol,
            "down arrow",
            &["arrow", "down", "jiantou"],
        ),
        (
            "•",
            EmojiCategory::Symbol,
            "bullet",
            &["bullet", "dot", "dian"],
        ),
        ("—", EmojiCategory::Symbol, "em dash", &["dash", "pozhehao"]),
        (
            "…",
            EmojiCategory::Symbol,
            "ellipsis",
            &["ellipsis", "shenglvehao"],
        ),
        (
            "°",
            EmojiCategory::Symbol,
            "degree",
            &["degree", "du", "temp"],
        ),
        (
            "±",
            EmojiCategory::Symbol,
            "plus-minus",
            &["math", "plusminus"],
        ),
        (
            "×",
            EmojiCategory::Symbol,
            "multiplication",
            &["math", "times", "cheng"],
        ),
        (
            "÷",
            EmojiCategory::Symbol,
            "division",
            &["math", "divide", "chu"],
        ),
        (
            "≈",
            EmojiCategory::Symbol,
            "approximately equal",
            &["math", "approx"],
        ),
        (
            "≠",
            EmojiCategory::Symbol,
            "not equal",
            &["math", "notequal"],
        ),
        (
            "≤",
            EmojiCategory::Symbol,
            "less than or equal",
            &["math", "le"],
        ),
        (
            "≥",
            EmojiCategory::Symbol,
            "greater than or equal",
            &["math", "ge"],
        ),
        (
            "¥",
            EmojiCategory::Symbol,
            "yen / yuan",
            &["rmb", "yuan", "money", "qian"],
        ),
        ("€", EmojiCategory::Symbol, "euro", &["euro", "money"]),
        (
            "©",
            EmojiCategory::Symbol,
            "copyright",
            &["copyright", "banquan"],
        ),
        (
            "™",
            EmojiCategory::Symbol,
            "trademark",
            &["tm", "trademark"],
        ),
        ("★", EmojiCategory::Symbol, "black star", &["star", "xing"]),
        // Kaomoji
        (
            "(◕‿◕)",
            EmojiCategory::Kaomoji,
            "happy kaomoji",
            &["happy", "cute", "kaixin", "开心"],
        ),
        (
            "¯\\_(ツ)_/¯",
            EmojiCategory::Kaomoji,
            "shrug",
            &["shrug", "dunno", "wunai", "无奈"],
        ),
        (
            "(╯°□°)╯︵ ┻━┻",
            EmojiCategory::Kaomoji,
            "table flip",
            &["angry", "tableflip", "shengqi", "生气"],
        ),
        (
            "(づ｡◕‿‿◕｡)づ",
            EmojiCategory::Kaomoji,
            "hug",
            &["hug", "baobao", "抱抱"],
        ),
        (
            "(；一_一)",
            EmojiCategory::Kaomoji,
            "unimpressed",
            &["sweat", "wuyu", "无语"],
        ),
        (
            "(｡•́︿•̀｡)",
            EmojiCategory::Kaomoji,
            "sad kaomoji",
            &["sad", "weiqu", "委屈"],
        ),
        (
            "(ง •̀_•́)ง",
            EmojiCategory::Kaomoji,
            "fighting",
            &["fight", "jiayou", "加油"],
        ),
        (
            "(*^▽^*)",
            EmojiCategory::Kaomoji,
            "cheerful",
            &["happy", "gaoxing", "高兴"],
        ),
    ];

    let mut catalog: Vec<EmojiEntry> = raw
        .iter()
        .map(|(val, cat, label, kws)| EmojiEntry {
            value: (*val).to_string(),
            category: *cat,
            keywords: kws.iter().map(|s| (*s).to_string()).collect(),
            label: (*label).to_string(),
        })
        .collect();

    // Load optional Unicode CLDR bilingual table if present on disk
    for candidate_path in ["data/raw/emoji_cldr.tsv", "../data/raw/emoji_cldr.tsv"] {
        let p = Path::new(candidate_path);
        if p.is_file() {
            if let Ok(text) = std::fs::read_to_string(p) {
                merge_cldr_tsv(&mut catalog, &text);
            }
            break;
        }
    }

    catalog
}

/// Merge CLDR TSV rows (`glyph<TAB>zh_label<TAB>en_label<TAB>kw1|kw2|...`) into `catalog`.
/// Blank lines, `#` comments, short rows and glyphs already present are skipped.
fn merge_cldr_tsv(catalog: &mut Vec<EmojiEntry>, text: &str) {
    let mut seen: std::collections::HashSet<String> =
        catalog.iter().map(|e| e.value.clone()).collect();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.splitn(4, '\t');
        let (Some(glyph), Some(zh_lbl), Some(en_lbl), Some(kws)) =
            (cols.next(), cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        if !seen.insert(glyph.to_string()) {
            continue;
        }
        let label = if zh_lbl.is_empty() {
            en_lbl.to_string()
        } else if en_lbl.is_empty() {
            zh_lbl.to_string()
        } else {
            format!("{en_lbl} {zh_lbl}")
        };
        let mut keywords: Vec<String> = kws
            .split('|')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        if !zh_lbl.is_empty() {
            keywords.push(zh_lbl.to_string());
        }
        catalog.push(EmojiEntry {
            value: glyph.to_string(),
            category: EmojiCategory::Emoji,
            keywords,
            label,
        });
    }
}

/// Find the best matching emoji for a Chinese word (e.g. `开心` -> `😀`, `笑哭` -> `😂`).
pub fn find_emoji_for_word<'a>(catalog: &'a [EmojiEntry], word: &str) -> Option<&'a EmojiEntry> {
    if word.is_empty() || word.chars().count() > 4 {
        return None;
    }
    catalog
        .iter()
        .find(|e| e.category == EmojiCategory::Emoji && e.keywords.iter().any(|k| k == word))
}

/// Case-insensitive substring search over label, keywords and glyph; an empty query matches everything.
/// `category` restricts results to a single category.
pub fn search_catalog(
    catalog: &[EmojiEntry],
    query: &str,
    category: Option<EmojiCategory>,
) -> Vec<EmojiEntry> {
    let q = query.trim().to_ascii_lowercase();
    catalog
        .iter()
        .filter(|e| category.is_none_or(|c| e.category == c))
        .filter(|e| {
            if q.is_empty() {
                return true;
            }
            e.label.to_ascii_lowercase().contains(&q)
                || e.keywords
                    .iter()
                    .any(|k| k.to_ascii_lowercase().contains(&q))
                || e.value.contains(&q)
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // These tests assert only built-in guarantees (an optional on-disk CLDR
    // table may add entries, never remove built-ins), so they pass regardless
    // of the current working directory.

    #[test]
    fn builtin_catalog_has_all_categories() {
        let cat = builtin_catalog();
        for c in [
            EmojiCategory::Emoji,
            EmojiCategory::Symbol,
            EmojiCategory::Kaomoji,
        ] {
            assert!(cat.iter().any(|e| e.category == c), "{c:?}");
        }
        assert!(cat.iter().all(|e| !e.value.is_empty()));
    }

    #[test]
    fn search_matches_keywords_and_filters_category() {
        let cat = builtin_catalog();
        assert!(search_catalog(&cat, "happy", None)
            .iter()
            .any(|e| e.value == "😀"));
        assert!(!search_catalog(&cat, "shrug", Some(EmojiCategory::Kaomoji)).is_empty());
        assert!(search_catalog(&cat, "shrug", Some(EmojiCategory::Symbol)).is_empty());
        // Case-insensitive and trimmed; empty query lists the whole category.
        assert!(!search_catalog(&cat, "  HAPPY ", None).is_empty());
        let all_kao = search_catalog(&cat, "", Some(EmojiCategory::Kaomoji));
        assert!(all_kao.iter().all(|e| e.category == EmojiCategory::Kaomoji));
        assert!(search_catalog(&cat, "qqqqzzzz-no-such-thing", None).is_empty());
    }

    #[test]
    fn find_emoji_for_word_rules() {
        let cat = builtin_catalog();
        assert_eq!(
            find_emoji_for_word(&cat, "开心").map(|e| e.value.as_str()),
            Some("😀")
        );
        assert!(find_emoji_for_word(&cat, "").is_none());
        // Words longer than four characters are never matched.
        assert!(find_emoji_for_word(&cat, "开心开心开").is_none());
        assert!(find_emoji_for_word(&cat, "不存在的词").is_none());
    }

    #[test]
    fn search_matches_glyph_and_empty_query_lists_all() {
        let cat = builtin_catalog();
        assert!(search_catalog(&cat, "😀", None)
            .iter()
            .any(|e| e.value == "😀"));
        assert_eq!(search_catalog(&cat, "   ", None).len(), cat.len());
    }

    #[test]
    fn find_emoji_for_word_only_returns_emoji_category() {
        let cat = builtin_catalog();
        for e in &cat {
            for k in &e.keywords {
                if let Some(hit) = find_emoji_for_word(&cat, k) {
                    assert_eq!(hit.category, EmojiCategory::Emoji, "{k}");
                }
            }
        }
    }

    #[test]
    fn builtin_catalog_entries_have_keywords_and_unique_values() {
        let cat = builtin_catalog();
        assert!(cat.iter().all(|e| !e.keywords.is_empty()));
        let mut seen = std::collections::HashSet::new();
        for e in &cat {
            // Values may legitimately repeat across categories only if keyed
            // differently; within the built-in set the (category, value) pair is unique.
            assert!(
                seen.insert((e.category, e.value.clone())),
                "dup {}",
                e.value
            );
        }
    }

    #[test]
    fn merge_cldr_tsv_parses_rows_and_skips_bad_ones() {
        let mut cat = vec![EmojiEntry {
            value: "😀".into(),
            category: EmojiCategory::Emoji,
            keywords: vec!["x".into()],
            label: "old".into(),
        }];
        let tsv = "# comment\n\n😀\t笑\tgrin\ta|b\n🦄\t独角兽\tunicorn\tmagic||horse\n🐉\t\tdragon\tfire\n🐲\t龙\t\t\nshort\tline\n🦄\tdup\tdup\tdup\n";
        merge_cldr_tsv(&mut cat, tsv);
        assert_eq!(cat.len(), 4); // existing + 🦄 + 🐉 + 🐲
        assert_eq!(cat[0].label, "old"); // existing glyph not overridden
        let uni = &cat[1];
        assert_eq!(uni.value, "🦄");
        assert_eq!(uni.label, "unicorn 独角兽");
        assert_eq!(uni.keywords, vec!["magic", "horse", "独角兽"]);
        assert_eq!(cat[2].label, "dragon");
        assert_eq!(cat[2].keywords, vec!["fire"]);
        assert_eq!(cat[3].label, "龙");
        assert_eq!(cat[3].keywords, vec!["龙"]);
    }

    #[test]
    fn search_is_case_insensitive_trims_and_misses_cleanly() {
        let cat = builtin_catalog();
        let all = search_catalog(&cat, "", None);
        assert_eq!(all.len(), cat.len());
        assert_eq!(search_catalog(&cat, "   ", None).len(), cat.len());
        assert!(search_catalog(&cat, "zzzz-no-such-emoji-zzzz", None).is_empty());
        // Surrounding whitespace and letter case do not change the result.
        let a = search_catalog(&cat, "smile", None);
        let b = search_catalog(&cat, "  SMILE ", None);
        assert_eq!(a, b);
    }

    #[test]
    fn find_emoji_for_word_rejects_empty_and_long_words() {
        let cat = builtin_catalog();
        assert!(find_emoji_for_word(&cat, "").is_none());
        assert!(find_emoji_for_word(&cat, "这是一个很长的词").is_none());
        assert!(find_emoji_for_word(&cat, "zzzz").is_none());
    }
}
