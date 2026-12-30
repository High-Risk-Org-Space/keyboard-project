//! Beam-Viterbi candidate decoder over the dictionary, user history, and English completions.

use std::collections::HashSet;

use crate::dict::Dictionary;
use crate::learning::UserHistory;
use crate::pinyin::{
    expand_fuzzy_initial, expand_fuzzy_syllable, generate_typo_corrections, segment_pinyin,
    segment_pinyin_variants, SyllableSpan,
};
use crate::types::{Candidate, CandidateSource, EngineConfig, Reranker};

#[derive(Clone)]
struct SpanItem {
    word: String,
    reading: String,
    score: f64,
    source: CandidateSource,
}

#[derive(Clone)]
struct BeamState {
    text: String,
    reading: String,
    last_word: String,
    score: f64,
    source: CandidateSource,
}

/// Decode segmented Pinyin spans + raw ASCII into ranked candidates.
// The argument list mirrors the engine's per-keystroke state; a context struct
// would add churn without clarity, so the lint is allowed here.
#[allow(clippy::too_many_arguments)]
pub fn decode_candidates(
    raw_input: &str,
    preedit: &str,
    spans: &[SyllableSpan],
    dict: &Dictionary,
    user: &UserHistory,
    prev_context: &str,
    config: &EngineConfig,
    reranker: Option<&dyn Reranker>,
) -> Vec<Candidate> {
    let mut results: Vec<Candidate> = Vec::new();
    let mut seen_text: HashSet<String> = HashSet::new();

    let prev_word = extract_last_word(prev_context);

    if !spans.is_empty() {
        let mut had_full_decode = false;
        let seg_variants = segment_pinyin_variants(raw_input, config.enable_jianpin, 8);
        for (var_idx, (var_spans, _)) in seg_variants.iter().enumerate() {
            if var_spans.is_empty() {
                continue;
            }
            // Use the primary spans slice for idx 0 in case caller supplied custom spans.
            let active_spans: &[SyllableSpan] = if var_idx == 0 { spans } else { var_spans };
            let n = active_spans.len();
            // 1. Collect span items for (i, j) with 1 <= j - i <= 4
            let mut span_items: Vec<Vec<Vec<SpanItem>>> = vec![vec![Vec::new(); n + 1]; n];
            for i in 0..n {
                let max_j = (i + 4).min(n);
                for j in (i + 1)..=max_j {
                    span_items[i][j] = lookup_span(&active_spans[i..j], dict, user, config);
                }
            }

            // 2. Beam Viterbi DP from 0..=n
            const BEAM_WIDTH: usize = 16;
            let mut beam: Vec<Vec<BeamState>> = vec![Vec::new(); n + 1];
            beam[0].push(BeamState {
                text: String::new(),
                reading: String::new(),
                last_word: prev_word.clone(),
                score: 0.0,
                source: CandidateSource::Dictionary,
            });

            for i in 0..n {
                if beam[i].is_empty() {
                    continue;
                }
                let prev_states = beam[i].clone();
                let max_j = (i + 4).min(n);
                for j in (i + 1)..=max_j {
                    if span_items[i][j].is_empty() {
                        continue;
                    }
                    for state in &prev_states {
                        for item in &span_items[i][j] {
                            let span_len = (j - i) as f64;
                            // Reward multi-syllable words over splitting into single characters
                            // (equivalent to a log-probability word-transition penalty).
                            let word_len_bonus = (span_len - 1.0) * config.tuning.word_len_bonus;
                            let bg = if state.last_word.is_empty() {
                                0.0
                            } else {
                                dict.bigram_score(&state.last_word, &item.word) as f64
                                    * config.tuning.bigram_scale
                                    + user.bigram_boost(&state.last_word, &item.word)
                            };
                            // Sentence-final particles （吗/吧/呢/啊/啦/嘛/了） are
                            // how chat sentences end; formal corpora under-rank
                            // them against homophone nouns （把/码/勒）.
                            let particle_bonus = if j == n && i > 0
                                && matches!(item.word.as_str(), "吗" | "吧" | "呢" | "啊" | "啦" | "嘛" | "了")
                            { config.tuning.particle_bonus } else { 0.0 };
                            let next_reading = if state.reading.is_empty() {
                                item.reading.clone()
                            } else {
                                format!("{} {}", state.reading, item.reading)
                            };
                            let next_source = if state.text.is_empty() {
                                item.source
                            } else {
                                CandidateSource::Dictionary
                            };
                            beam[j].push(BeamState {
                                text: format!("{}{}", state.text, item.word),
                                reading: next_reading,
                                last_word: item.word.clone(),
                                score: state.score + item.score + word_len_bonus + bg + particle_bonus,
                                source: next_source,
                            });
                        }
                    }
                    // Prune beam[j]
                    beam[j].sort_by(|a, b| {
                        b.score
                            .partial_cmp(&a.score)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                    let mut seen_beam = HashSet::new();
                    beam[j].retain(|s| seen_beam.insert(s.text.clone()));
                    beam[j].truncate(BEAM_WIDTH);
                }
            }

            // Emit full-sentence Viterbi results
            if !beam[n].is_empty() {
                had_full_decode = true;
            }
            for state in &beam[n] {
                if seen_text.insert(state.text.clone()) {
                    results.push(Candidate {
                        text: state.text.clone(),
                        reading: state.reading.clone(),
                        annotation: None,
                        score: state.score + 5.0 - (var_idx as f64) * config.tuning.variant_penalty, // full-sentence bonus, variant penalty
                        source: state.source,
                        consumed: active_spans[n - 1].end,
                    });
                }
            }

            // If primary segmentation didn't reach n (e.g. incomplete trailing syllable),
            // emit longest partial Viterbi sentence prefixes (e.g. "今天在干" for "jintianzaiganm").
            if var_idx == 0 {
                for j in (1..n).rev() {
                    if !beam[j].is_empty() {
                        for state in beam[j].iter().take(3) {
                            if seen_text.insert(state.text.clone()) {
                                results.push(Candidate {
                                    text: state.text.clone(),
                                    reading: state.reading.clone(),
                                    annotation: None,
                                    score: state.score - (n - j) as f64 * 0.25,
                                    source: state.source,
                                    consumed: active_spans[j - 1].end,
                                });
                            }
                        }
                        break;
                    }
                }
            }

            // 4. Emit prefix-span candidates (longest prefix down to 1) on primary only
            if var_idx == 0 {
                for j in (1..n).rev() {
                    for item in span_items[0][j].iter().take(5) {
                        if seen_text.insert(item.word.clone()) {
                            results.push(Candidate {
                                text: item.word.clone(),
                                reading: item.reading.clone(),
                                annotation: None,
                                score: item.score - (n - j) as f64 * 0.5,
                                source: item.source,
                                consumed: active_spans[j - 1].end,
                            });
                        }
                    }
                }
            }
        }

        // 3. Typo-correction fallback when primary segmentation produced no full-sentence decode
        if !had_full_decode && raw_input.len() >= 3 {
            for (corrected, penalty) in generate_typo_corrections(raw_input, 4) {
                let (corr_spans, _) = segment_pinyin(&corrected, config.enable_jianpin);
                if corr_spans.is_empty() {
                    continue;
                }
                let cn = corr_spans.len();
                let mut c_items: Vec<Vec<Vec<SpanItem>>> = vec![vec![Vec::new(); cn + 1]; cn];
                for i in 0..cn {
                    let max_j = (i + 4).min(cn);
                    for j in (i + 1)..=max_j {
                        c_items[i][j] = lookup_span(&corr_spans[i..j], dict, user, config);
                    }
                }
                const BEAM_WIDTH: usize = 6;
                let mut c_beam: Vec<Vec<BeamState>> = vec![Vec::new(); cn + 1];
                c_beam[0].push(BeamState {
                    text: String::new(),
                    reading: String::new(),
                    last_word: prev_word.clone(),
                    score: 0.0,
                    source: CandidateSource::Dictionary,
                });
                for i in 0..cn {
                    if c_beam[i].is_empty() {
                        continue;
                    }
                    let prev_states = c_beam[i].clone();
                    let max_j = (i + 4).min(cn);
                    for j in (i + 1)..=max_j {
                        if c_items[i][j].is_empty() {
                            continue;
                        }
                        let word_len_bonus = ((j - i) as f64 - 1.0) * config.tuning.word_len_bonus;
                        for state in &prev_states {
                            for item in &c_items[i][j] {
                                let bg = if state.last_word.is_empty() {
                                    0.0
                                } else {
                                    dict.bigram_score(&state.last_word, &item.word) as f64
                                    * config.tuning.bigram_scale
                                    + user.bigram_boost(&state.last_word, &item.word)
                                };
                                let next_reading = if state.reading.is_empty() {
                                    item.reading.clone()
                                } else {
                                    format!("{} {}", state.reading, item.reading)
                                };
                                c_beam[j].push(BeamState {
                                    text: format!("{}{}", state.text, item.word),
                                    reading: next_reading,
                                    last_word: item.word.clone(),
                                    score: state.score + item.score + word_len_bonus + bg,
                                    source: CandidateSource::Dictionary,
                                });
                            }
                        }
                        c_beam[j].sort_by(|a, b| {
                            b.score
                                .partial_cmp(&a.score)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        });
                        let mut seen_b = HashSet::new();
                        c_beam[j].retain(|s| seen_b.insert(s.text.clone()));
                        c_beam[j].truncate(BEAM_WIDTH);
                    }
                }
                for state in c_beam[cn].iter().take(2) {
                    if seen_text.insert(state.text.clone()) {
                        results.push(Candidate {
                            text: state.text.clone(),
                            reading: state.reading.clone(),
                            annotation: Some("typo".to_string()),
                            score: state.score + 4.0 - penalty,
                            source: state.source,
                            consumed: raw_input.len(),
                        });
                    }
                }
            }
        }

        // 4. Also emit direct Jianpin matches on raw_input if applicable
        if config.enable_jianpin && raw_input.chars().all(|c| c.is_ascii_alphabetic()) {
            let lower = raw_input.to_ascii_lowercase();
            for e in dict.lookup_jianpin(&lower).into_iter().take(6) {
                if seen_text.insert(e.word.clone()) {
                    let boost = user.unigram_boost(&e.pinyin, &e.word);
                    results.push(Candidate {
                        text: e.word.clone(),
                        reading: e.pinyin.clone(),
                        annotation: None,
                        score: e.freq as f64 + boost + 1.0,
                        source: if boost > 0.0 {
                            CandidateSource::UserHistory
                        } else {
                            CandidateSource::Dictionary
                        },
                        consumed: raw_input.len(),
                    });
                }
            }
        }
    }

    // 5. Inline English detection & completion
    if config.enable_en_inline && !raw_input.is_empty() {
        let is_ascii_word = raw_input
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if is_ascii_word {
            let has_upper_or_digit = raw_input
                .chars()
                .any(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
            // Mixed bilingual input: English candidates must actually
            // surface in ZH mode. An exact English word ranks second
            // (Chinese stays primary for homophone pinyin like "you");
            // completions surface when the input is not clean pinyin,
            // otherwise after the top Chinese candidates.
            let lower = raw_input.to_ascii_lowercase();
            let en_matches = dict.lookup_en_prefix(raw_input, 6);
            let exact_en = en_matches.iter().any(|(w, _)| w.eq_ignore_ascii_case(&lower));
            let clean_pinyin = !spans.is_empty() && spans.iter().all(|sp| !sp.is_jianpin);
            let top_score = results.iter().map(|c| c.score).fold(f64::MIN, f64::max);
            for (i, (word, freq)) in en_matches.into_iter().enumerate() {
                if seen_text.insert(word.to_string()) {
                    let score = if has_upper_or_digit || results.is_empty() {
                        freq as f64 + 8.0
                    } else if exact_en && word.eq_ignore_ascii_case(&lower) {
                        top_score - 0.5
                    } else if exact_en || !clean_pinyin {
                        top_score - 1.0 - (i as f64 * 0.1)
                    } else {
                        // Clean pinyin: completions still visible in the
                        // dropdown, below the top Chinese candidates.
                        top_score - 6.0 - (i as f64 * 0.1)
                    };
                    results.push(Candidate {
                        text: word.to_string(),
                        reading: raw_input.to_string(),
                        annotation: Some("EN".to_string()),
                        score,
                        source: CandidateSource::EnglishInline,
                        consumed: raw_input.len(),
                    });
                }
            }
        }
    }

    // 5b. Learned raw terms (reading == the typed ASCII, learned only after
    // a repeat scrub-clean commit) surface as user-history candidates.
    if !raw_input.is_empty() {
        for (w, u_score) in user.lookup_unigrams(&raw_input.to_ascii_lowercase()) {
            if seen_text.insert(w.to_string()) {
                results.push(Candidate {
                    text: w.to_string(),
                    reading: raw_input.to_string(),
                    annotation: Some("learned".to_string()),
                    score: 20.0 + u_score,
                    source: CandidateSource::UserHistory,
                    consumed: raw_input.len(),
                });
            }
        }
    }

    // Sort candidates by score descending
    results.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // 6. Optional neural/ONNX reranker hook
    if let Some(rr) = reranker {
        rr.rerank(prev_context, preedit, &mut results);
    }

    // 7. Raw ASCII fallback at the end if not already present
    if !raw_input.is_empty() && seen_text.insert(raw_input.to_string()) {
        results.push(Candidate {
            text: raw_input.to_string(),
            reading: raw_input.to_string(),
            annotation: Some("ASCII".to_string()),
            score: -100.0,
            source: CandidateSource::RawAscii,
            consumed: raw_input.len(),
        });
    }

    results.truncate(config.max_candidates);
    results
}

fn lookup_span(
    spans: &[SyllableSpan],
    dict: &Dictionary,
    user: &UserHistory,
    config: &EngineConfig,
) -> Vec<SpanItem> {
    let mut items: Vec<SpanItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let all_full = spans.iter().all(|s| !s.is_jianpin);
    if all_full {
        // Build fuzzy combinations (capped at 16)
        let mut keys: Vec<(String, f64)> = vec![(String::new(), 0.0)];
        for (idx, sp) in spans.iter().enumerate() {
            let variants = expand_fuzzy_syllable(&sp.text, &config.fuzzy);
            let mut next_keys = Vec::new();
            for (prefix, p_pen) in &keys {
                for (var, v_pen) in &variants {
                    let combined = if idx == 0 {
                        var.clone()
                    } else {
                        format!("{prefix} {var}")
                    };
                    next_keys.push((combined, p_pen + v_pen));
                    if next_keys.len() >= 16 {
                        break;
                    }
                }
                if next_keys.len() >= 16 {
                    break;
                }
            }
            keys = next_keys;
        }

        for (key, penalty) in keys {
            // User history first
            for (w, u_score) in user.lookup_unigrams(&key) {
                if seen.insert(w.to_string()) {
                    items.push(SpanItem {
                        word: w.to_string(),
                        reading: key.clone(),
                        score: u_score - penalty,
                        source: CandidateSource::UserHistory,
                    });
                }
            }
            // Dictionary exact
            for e in dict.lookup_exact(&key).into_iter().take(10) {
                let u_boost = user.unigram_boost(&key, &e.word);
                if seen.insert(e.word.clone()) {
                    items.push(SpanItem {
                        word: e.word.clone(),
                        reading: e.pinyin.clone(),
                        score: e.freq as f64 + u_boost - penalty,
                        source: if u_boost > 0.0 {
                            CandidateSource::UserHistory
                        } else {
                            CandidateSource::Dictionary
                        },
                    });
                }
            }
        }
    } else if config.enable_jianpin {
        // Jianpin span lookup
        let mut keys: Vec<(String, f64)> = vec![(String::new(), 0.0)];
        for sp in spans {
            let init = if sp.is_jianpin {
                sp.text.clone()
            } else {
                crate::pinyin::syllable_initial(&sp.text).to_string()
            };
            let variants = expand_fuzzy_initial(&init, &config.fuzzy);
            let mut next_keys = Vec::new();
            for (prefix, p_pen) in &keys {
                for (var, v_pen) in &variants {
                    next_keys.push((format!("{prefix}{var}"), p_pen + v_pen));
                    if next_keys.len() >= 8 {
                        break;
                    }
                }
                if next_keys.len() >= 8 {
                    break;
                }
            }
            keys = next_keys;
        }

        let target_syls = spans.len();
        for (jp_key, penalty) in keys {
            for e in dict.lookup_jianpin(&jp_key).into_iter().take(12) {
                let syl_count = e.pinyin.split(' ').count();
                if syl_count == target_syls && seen.insert(e.word.clone()) {
                    let u_boost = user.unigram_boost(&e.pinyin, &e.word);
                    items.push(SpanItem {
                        word: e.word.clone(),
                        reading: e.pinyin.clone(),
                        score: e.freq as f64 + u_boost - penalty - 0.8,
                        source: CandidateSource::Dictionary,
                    });
                }
            }
        }
    }

    items.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    items.truncate(12);
    items
}

pub(crate) fn extract_last_word(context: &str) -> String {
    let trimmed = context.trim_end();
    if trimmed.is_empty() {
        return String::new();
    }
    // Take the last 1-2 CJK characters or last ASCII word as context
    let last_char = trimmed.chars().next_back().unwrap();
    if last_char.is_ascii_alphanumeric() {
        trimmed
            .split(|c: char| !c.is_ascii_alphanumeric())
            .next_back()
            .unwrap_or("")
            .to_string()
    } else {
        // Last up to 2 non-ASCII chars
        let chars: Vec<char> = trimmed.chars().rev().take(2).collect();
        chars.into_iter().rev().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict() -> Dictionary {
        let mut d = Dictionary::new();
        d.insert_zh("你好", "ni hao", 10.0);
        d.insert_zh("你", "ni", 8.0);
        d.insert_zh("好", "hao", 8.0);
        d.finalize();
        d
    }

    fn run(raw: &str, config: &EngineConfig) -> Vec<Candidate> {
        let (spans, preedit) = segment_pinyin(raw, config.enable_jianpin);
        decode_candidates(
            raw,
            &preedit,
            &spans,
            &dict(),
            &UserHistory::new(),
            "",
            config,
            None,
        )
    }

    #[test]
    pub(crate) fn extract_last_word_cases() {
        assert_eq!(extract_last_word(""), "");
        assert_eq!(extract_last_word("   "), "");
        assert_eq!(extract_last_word("hello world"), "world");
        assert_eq!(extract_last_word("你好世界"), "世界");
        assert_eq!(extract_last_word("好"), "好");
        assert_eq!(extract_last_word("hi 你好  "), "你好");
    }

    #[test]
    fn decodes_full_phrase() {
        let out = run("nihao", &EngineConfig::default());
        assert!(out.iter().any(|c| c.text == "你好"));
    }

    #[test]
    fn respects_max_candidates() {
        let cfg = EngineConfig {
            max_candidates: 1,
            ..EngineConfig::default()
        };
        assert!(run("nihao", &cfg).len() <= 1);
    }

    #[test]
    fn empty_input_yields_no_dictionary_candidates() {
        let out = decode_candidates(
            "",
            "",
            &[],
            &dict(),
            &UserHistory::new(),
            "",
            &EngineConfig::default(),
            None,
        );
        assert!(out.iter().all(|c| c.source != CandidateSource::Dictionary));
    }

    #[test]
    fn candidates_are_unique_by_text_and_source() {
        let out = run("nihao", &EngineConfig::default());
        let mut seen = HashSet::new();
        for c in &out {
            assert!(
                seen.insert((c.text.clone(), c.source)),
                "duplicate {}",
                c.text
            );
        }
    }

    fn decode_with(
        raw: &str,
        d: &Dictionary,
        user: &UserHistory,
        context: &str,
        config: &EngineConfig,
    ) -> Vec<Candidate> {
        let (spans, preedit) = segment_pinyin(raw, config.enable_jianpin);
        decode_candidates(raw, &preedit, &spans, d, user, context, config, None)
    }

    fn homophones() -> Dictionary {
        let mut d = Dictionary::new();
        d.insert_zh("是", "shi", 9.0);
        d.insert_zh("事", "shi", 8.0);
        d.insert_zh("时", "shi", 7.0);
        d.finalize();
        d
    }

    #[test]
    fn higher_frequency_homophone_ranks_first() {
        let out = decode_with(
            "shi",
            &homophones(),
            &UserHistory::new(),
            "",
            &EngineConfig::default(),
        );
        assert_eq!(out[0].text, "是");
    }

    #[test]
    fn user_history_promotes_chosen_homophone() {
        let mut user = UserHistory::new();
        // Enough selections that the learned score exceeds the frequency gap
        // to the top dictionary entry.
        for _ in 0..20 {
            user.record("shi", "时", None);
        }
        let out = decode_with("shi", &homophones(), &user, "", &EngineConfig::default());
        assert_eq!(out[0].text, "时");
        // All homophones remain available.
        for w in ["是", "事", "时"] {
            assert!(out.iter().any(|c| c.text == w), "{w} missing");
        }
    }

    #[test]
    fn bigram_context_promotes_following_word() {
        let mut d = homophones();
        d.insert_zh("我", "wo", 9.0);
        d.insert_bigram("我", "事", 5.0);
        d.finalize();
        let with_ctx = decode_with(
            "shi",
            &d,
            &UserHistory::new(),
            "我",
            &EngineConfig::default(),
        );
        assert_eq!(with_ctx[0].text, "事");
        let without = decode_with("shi", &d, &UserHistory::new(), "", &EngineConfig::default());
        assert_eq!(without[0].text, "是");
    }

    #[test]
    fn jianpin_matches_only_when_enabled() {
        let on = decode_with(
            "nh",
            &dict(),
            &UserHistory::new(),
            "",
            &EngineConfig::default(),
        );
        assert!(on.iter().any(|c| c.text == "你好"));
        let cfg = EngineConfig {
            enable_jianpin: false,
            ..EngineConfig::default()
        };
        let off = decode_with("nh", &dict(), &UserHistory::new(), "", &cfg);
        assert!(!off.iter().any(|c| c.text == "你好"));
    }

    #[test]
    fn fuzzy_zh_z_matches_only_when_enabled() {
        let mut d = Dictionary::new();
        d.insert_zh("中", "zhong", 9.0);
        d.finalize();
        let off = decode_with(
            "zong",
            &d,
            &UserHistory::new(),
            "",
            &EngineConfig::default(),
        );
        assert!(!off.iter().any(|c| c.text == "中"));
        let cfg = EngineConfig {
            fuzzy: crate::types::FuzzyConfig {
                zh_z: true,
                ..crate::types::FuzzyConfig::none()
            },
            ..EngineConfig::default()
        };
        let on = decode_with("zong", &d, &UserHistory::new(), "", &cfg);
        assert!(on.iter().any(|c| c.text == "中"));
    }

    #[test]
    fn composes_phrase_from_single_character_entries() {
        let mut d = Dictionary::new();
        d.insert_zh("你", "ni", 8.0);
        d.insert_zh("好", "hao", 8.0);
        d.finalize();
        let out = decode_with(
            "nihao",
            &d,
            &UserHistory::new(),
            "",
            &EngineConfig::default(),
        );
        assert!(out.iter().any(|c| c.text == "你好"), "{:?}", out.len());
    }

    #[test]
    fn unknown_syllables_produce_no_dictionary_candidates() {
        let out = decode_with(
            "xyzzy",
            &dict(),
            &UserHistory::new(),
            "",
            &EngineConfig::default(),
        );
        assert!(out.iter().all(|c| c.source != CandidateSource::Dictionary));
    }

    fn en_dict() -> Dictionary {
        let mut d = dict();
        d.insert_en("hello", 9.0);
        d.insert_en("help", 8.0);
        d.finalize();
        d
    }

    #[test]
    fn english_inline_is_offered_only_when_enabled() {
        let d = en_dict();
        let on = EngineConfig {
            enable_en_inline: true,
            ..EngineConfig::default()
        };
        let off = EngineConfig {
            enable_en_inline: false,
            ..EngineConfig::default()
        };
        let out = decode_with("hel", &d, &UserHistory::new(), "", &on);
        let en: Vec<_> = out
            .iter()
            .filter(|c| c.source == CandidateSource::EnglishInline)
            .map(|c| c.text.as_str())
            .collect();
        assert!(en.contains(&"hello") && en.contains(&"help"), "{en:?}");
        let out = decode_with("hel", &d, &UserHistory::new(), "", &off);
        assert!(out
            .iter()
            .all(|c| c.source != CandidateSource::EnglishInline));
    }

    #[test]
    fn raw_ascii_fallback_is_last_with_lowest_score() {
        let cfg = EngineConfig::default();
        let out = decode_with("nihao", &dict(), &UserHistory::new(), "", &cfg);
        let last = out.last().expect("non-empty");
        assert_eq!(last.source, CandidateSource::RawAscii);
        assert_eq!(last.text, "nihao");
        assert!(
            out.iter()
                .filter(|c| c.source == CandidateSource::RawAscii)
                .count()
                == 1
        );
    }

    #[test]
    fn english_inline_skips_non_word_input() {
        let d = en_dict();
        let cfg = EngineConfig::default();
        let out = decode_with("hel'lo", &d, &UserHistory::new(), "", &cfg);
        assert!(out
            .iter()
            .all(|c| c.source != CandidateSource::EnglishInline));
    }
}
