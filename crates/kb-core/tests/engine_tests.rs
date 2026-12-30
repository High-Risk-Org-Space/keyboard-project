use std::path::PathBuf;
use std::time::Instant;

use kb_core::pinyin::segment_pinyin;
use kb_core::{
    Dictionary, EmojiCategory, Engine, EngineConfig, FuzzyConfig, InputMode, KeyCode, KeyEvent,
};

fn test_dict() -> Dictionary {
    let mut d = Dictionary::new();
    d.insert_zh("中国", "zhong guo", 10.5);
    d.insert_zh("中国人民", "zhong guo ren min", 9.8);
    d.insert_zh("中", "zhong", 9.0);
    d.insert_zh("国", "guo", 9.0);
    d.insert_zh("人", "ren", 9.2);
    d.insert_zh("民", "min", 8.8);
    d.insert_zh("人民", "ren min", 9.4);
    d.insert_zh("北京", "bei jing", 9.9);
    d.insert_zh("上海", "shang hai", 9.8);
    d.insert_zh("你好", "ni hao", 10.2);
    d.insert_zh("世界", "shi jie", 9.7);
    d.insert_zh("知道", "zhi dao", 9.6);
    d.insert_zh("牛奶", "niu nai", 9.0);
    d.insert_zh("飞机", "fei ji", 9.1);
    d.insert_zh("西安", "xi an", 9.2);
    d.insert_zh("先", "xian", 9.0);
    d.insert_zh("我", "wo", 9.7);
    d.insert_zh("喜欢", "xi huan", 9.5);
    d.insert_zh("心里", "xin li", 9.0);
    d.insert_bigram("你好", "世界", 2.8);
    d.insert_bigram("中国", "人民", 3.0);
    d.insert_bigram("我", "喜欢", 2.5);
    d.insert_en("vscode", 9.5);
    d.insert_en("wifi", 9.4);
    d.insert_en("iPhone", 9.3);
    d.insert_en("hello", 9.6);
    d.finalize();
    d
}

fn type_str(engine: &mut Engine, s: &str) -> kb_core::EngineOutput {
    let mut out = kb_core::EngineOutput::default();
    for c in s.chars() {
        out = engine.process_key(KeyEvent::char(c));
    }
    out
}

#[test]
fn pinyin_segmentation_and_apostrophe() {
    let (spans, preedit) = segment_pinyin("zhongguo", true);
    assert_eq!(spans.len(), 2);
    assert_eq!(preedit, "zhong'guo");

    let (spans2, preedit2) = segment_pinyin("xi'an", true);
    assert_eq!(spans2.len(), 2);
    assert_eq!(preedit2, "xi'an");
}

#[test]
fn full_pinyin_and_space_commit() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut engine, "zhongguo");
    assert_eq!(out.preedit, "zhong'guo");
    assert!(!out.candidates.is_empty());
    assert_eq!(out.candidates[0].text, "中国");

    let committed = engine.process_key(KeyEvent::key_down(KeyCode::Space));
    assert_eq!(committed.commit.as_deref(), Some("中国"));
    assert!(committed.preedit.is_empty());
}

#[test]
fn jianpin_zg_to_zhongguo() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut engine, "zg");
    assert!(
        out.candidates.iter().any(|c| c.text == "中国"),
        "expected 中国 in jianpin candidates: {:?}",
        out.candidates
    );
}

#[test]
fn fuzzy_pinyin_zh_z_and_n_l() {
    let cfg = EngineConfig {
        fuzzy: FuzzyConfig {
            zh_z: true,
            n_l: true,
            ..FuzzyConfig::none()
        },
        ..EngineConfig::default()
    };
    let mut engine = Engine::with_dictionary(cfg, test_dict());

    let out1 = type_str(&mut engine, "zidao");
    assert!(
        out1.candidates.iter().any(|c| c.text == "知道"),
        "expected 知道 with zh_z fuzzy: {:?}",
        out1.candidates
    );

    engine.reset_composition();
    let out2 = type_str(&mut engine, "liunai");
    assert!(
        out2.candidates.iter().any(|c| c.text == "牛奶"),
        "expected 牛奶 with n_l fuzzy: {:?}",
        out2.candidates
    );
}

#[test]
fn shift_tap_toggles_en_zh_and_enter_commits_ascii() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    assert_eq!(engine.mode(), InputMode::Zh);

    // Shift tap -> En
    engine.process_key(KeyEvent::key_down(KeyCode::Shift));
    let out = engine.process_key(KeyEvent::key_up(KeyCode::Shift));
    assert_eq!(out.mode, InputMode::En);

    // Shift + another key does NOT toggle
    engine.process_key(KeyEvent::key_down(KeyCode::Shift));
    engine.process_key(KeyEvent::char('A'));
    let out2 = engine.process_key(KeyEvent::key_up(KeyCode::Shift));
    assert_eq!(out2.mode, InputMode::En);

    // Shift tap -> Zh
    engine.process_key(KeyEvent::key_down(KeyCode::Shift));
    let out3 = engine.process_key(KeyEvent::key_up(KeyCode::Shift));
    assert_eq!(out3.mode, InputMode::Zh);

    // Enter commits raw ASCII
    type_str(&mut engine, "vscode");
    let enter_out = engine.process_key(KeyEvent::key_down(KeyCode::Enter));
    assert_eq!(enter_out.commit.as_deref(), Some("vscode"));
    assert!(enter_out.preedit.is_empty());
}

#[test]
fn inline_english_completion() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut engine, "vsc");
    assert!(
        out.candidates.iter().any(|c| c.text == "vscode"),
        "expected inline EN completion vscode: {:?}",
        out.candidates
    );
}

#[test]
fn punctuation_pairing_and_decimal_context() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let comma = engine.process_key(KeyEvent::char(','));
    assert_eq!(comma.commit.as_deref(), Some("，"));

    let q1 = engine.process_key(KeyEvent::char('"'));
    let q2 = engine.process_key(KeyEvent::char('"'));
    assert_eq!(q1.commit.as_deref(), Some("“"));
    assert_eq!(q2.commit.as_deref(), Some("”"));

    // Decimal context: 3.14 stays '.'
    engine.process_key(KeyEvent::char('3'));
    let dot = engine.process_key(KeyEvent::char('.'));
    assert_eq!(dot.commit.as_deref(), Some("."));
}

#[test]
fn user_learning_persists_and_respects_sensitive_field() {
    let tmp_db = PathBuf::from("/tmp/kb_core_test_user_history.tsv");
    let _ = std::fs::remove_file(&tmp_db);
    let _ = std::fs::remove_file(tmp_db.with_extension("key"));

    let cfg = EngineConfig {
        user_db_path: Some(tmp_db.clone()),
        ..EngineConfig::default()
    };
    let mut engine = Engine::with_dictionary(cfg.clone(), test_dict());

    // Normal mode: commit "国" for "guo" multiple times
    type_str(&mut engine, "guo");
    engine.process_key(KeyEvent::key_down(KeyCode::Space));
    engine.save_user_history().unwrap();
    assert!(tmp_db.exists());

    // Sensitive mode clears composition/context; snippets never surface.
    engine.snippet_add(Some("guo"), "Country", "中国").unwrap();
    type_str(&mut engine, "guo");
    engine.set_sensitive_field(true);
    let out = type_str(&mut engine, "guo");
    assert!(out.candidates.iter().all(|c| c.source != kb_core::CandidateSource::Snippet));
    engine.set_sensitive_field(false);

    let _ = std::fs::remove_file(&tmp_db);
    let _ = std::fs::remove_file(tmp_db.with_extension("key"));
}

#[test]
fn user_learning_is_encrypted_and_migrates_legacy_user_db() {
    use kb_core::secure_store::{StaticKey, KEY_LEN};
    use std::sync::Arc;

    let dir = std::env::temp_dir().join(format!("kb_core_enc_engine_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let legacy = dir.join("user.db");
    std::fs::write(&legacy, "U\tguo\t国\t3\t7\n").unwrap();

    let cfg = EngineConfig {
        user_db_path: Some(legacy.clone()),
        ..EngineConfig::default()
    };
    let keys = Arc::new(StaticKey([5u8; KEY_LEN]));
    let engine = Engine::with_key_provider(cfg, test_dict(), keys);
    engine.save_user_history().unwrap();

    assert!(!legacy.exists(), "plaintext user.db must be gone");
    let enc = std::fs::read(dir.join("user_learning.kbl")).unwrap();
    assert!(enc.starts_with(b"KBLN"));
    assert!(!String::from_utf8_lossy(&enc).contains("guo"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn emoji_catalog_search() {
    let engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let happy = engine.search_emoji("happy", None);
    assert!(!happy.is_empty());
    let kaomoji = engine.search_emoji("shrug", Some(EmojiCategory::Kaomoji));
    assert!(!kaomoji.is_empty());
}

#[test]
fn dictionary_binary_roundtrip_and_keystroke_latency() {
    let dict = test_dict();
    let bytes = dict.to_bytes();
    let decoded = Dictionary::from_bytes(&bytes).expect("roundtrip failed");
    assert_eq!(decoded.zh_len(), dict.zh_len());
    assert_eq!(decoded.en_len(), dict.en_len());

    let mut engine = Engine::with_dictionary(EngineConfig::default(), decoded);
    let start = Instant::now();
    let iterations = 100;
    for _ in 0..iterations {
        engine.reset_composition();
        for c in "zhongguorenmin".chars() {
            engine.process_key(KeyEvent::char(c));
        }
    }
    let elapsed = start.elapsed();
    let total_keystrokes = iterations * 14;
    let avg_us = elapsed.as_micros() as f64 / total_keystrokes as f64;
    assert!(
        avg_us < 2000.0,
        "average keystroke latency {avg_us:.1} us exceeded 2ms budget"
    );
}

#[test]
fn ambiguous_syllable_boundary_and_partial_prefix() {
    let mut dict = Dictionary::new();
    dict.insert_zh("今天", "jin tian", 9.5);
    dict.insert_zh("在", "zai", 9.5);
    dict.insert_zh("干", "gan", 8.6);
    dict.insert_zh("干嘛", "gan ma", 9.1);
    dict.insert_zh("呢", "ne", 9.0);
    dict.insert_zh("慢", "man", 8.5);
    dict.insert_bigram("今天", "在", 2.6);
    dict.insert_bigram("在", "干嘛", 3.2);
    dict.insert_bigram("干嘛", "呢", 3.1);
    dict.finalize();

    let mut engine = Engine::with_dictionary(EngineConfig::default(), dict);

    // 1. Incomplete trailing syllable `m` should still preserve the sentence prefix "今天在干"
    let out = type_str(&mut engine, "jintianzaiganm");
    assert!(
        out.candidates
            .iter()
            .any(|c| c.text.starts_with("今天在干")),
        "expected partial prefix '今天在干*', got {:?}",
        out.candidates
    );

    // 2. Completing `ane` ("jintianzaiganmane") should resolve `ma'ne` -> "今天在干嘛呢"
    let out = type_str(&mut engine, "ane");
    assert_eq!(
        out.candidates.first().map(|c| c.text.as_str()),
        Some("今天在干嘛呢"),
        "expected '今天在干嘛呢' as top candidate, got {:?}",
        out.candidates
    );
}

#[test]
fn typo_correction_and_emoji_suggestion() {
    let mut dict = test_dict();
    dict.insert_zh("开心", "kai xin", 9.6);
    dict.insert_zh("情况", "qing kuang", 9.4);
    dict.finalize();

    let mut engine = Engine::with_dictionary(EngineConfig::default(), dict);

    // 1. Transposed-letter typo: `nhiaoshijie` -> "你好世界"
    let out = type_str(&mut engine, "nhiaoshijie");
    assert!(
        out.candidates.iter().any(|c| c.text == "你好世界"),
        "expected transposed typo recovery '你好世界', got {:?}",
        out.candidates
    );

    // 2. Missing-g nasal typo: `qinkuang` -> "情况" (even with FuzzyConfig::none())
    engine.reset_composition();
    let out = type_str(&mut engine, "qinkuang");
    assert!(
        out.candidates.iter().any(|c| c.text == "情况"),
        "expected missing-g recovery '情况', got {:?}",
        out.candidates
    );

    // 3. Typing "kaixin" surfaces "开心" + secondary emoji candidate 😀
    engine.reset_composition();
    let out = type_str(&mut engine, "kaixin");
    assert_eq!(
        out.candidates.first().map(|c| c.text.as_str()),
        Some("开心")
    );
    assert!(
        out.candidates
            .iter()
            .any(|c| c.source == kb_core::CandidateSource::Emoji && c.text == "😀"),
        "expected emoji candidate 😀 for 开心, got {:?}",
        out.candidates
    );
}

#[test]
fn backspace_and_escape_edit_composition() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    type_str(&mut e, "nih");
    let out = e.process_key(KeyEvent::key_down(KeyCode::Backspace));
    assert!(out.consumed);
    assert_eq!(out.raw_input, "ni");
    e.process_key(KeyEvent::key_down(KeyCode::Backspace));
    let out = e.process_key(KeyEvent::key_down(KeyCode::Backspace));
    assert!(out.raw_input.is_empty() && out.candidates.is_empty());
    // Backspace with nothing composing is passed through to the application.
    assert!(
        !e.process_key(KeyEvent::key_down(KeyCode::Backspace))
            .consumed
    );

    type_str(&mut e, "nihao");
    let out = e.process_key(KeyEvent::key_down(KeyCode::Escape));
    assert!(out.raw_input.is_empty() && out.commit.is_none());
}

#[test]
fn enter_commits_raw_and_set_mode_clears_composition() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    type_str(&mut e, "nihao");
    let out = e.commit_raw();
    assert_eq!(out.commit.as_deref(), Some("nihao"));
    assert!(e.commit_raw().commit.is_none());

    type_str(&mut e, "ni");
    e.set_mode(InputMode::En);
    assert_eq!(e.mode(), InputMode::En);
    let out = e.process_key(KeyEvent::char('x'));
    assert!(out.raw_input.is_empty());
    assert_eq!(e.toggle_mode(), InputMode::Zh);
}

#[test]
fn paging_is_clamped() {
    let cfg = EngineConfig {
        page_size: 1,
        ..EngineConfig::default()
    };
    let mut e = Engine::with_dictionary(cfg, test_dict());
    let out = type_str(&mut e, "zhong");
    assert!(out.total_candidates >= 2);
    assert_eq!(e.prev_page().page, 0);
    assert_eq!(e.next_page().page, 1);
    for _ in 0..50 {
        e.next_page();
    }
    let last = e.next_page();
    assert_eq!(last.page, last.total_candidates - 1);
    // Output carries the full candidate list for scroll/dropdown hosts.
    assert_eq!(last.candidates.len(), last.total_candidates);
}

#[test]
fn paging_forward_then_back_restores_first_page() {
    let cfg = EngineConfig {
        page_size: 1,
        ..EngineConfig::default()
    };
    let mut e = Engine::with_dictionary(cfg, test_dict());
    let first = type_str(&mut e, "zhong");
    assert!(first.total_candidates >= 2);
    let second = e.next_page();
    assert_eq!(second.page, 1);
    assert_eq!(second.highlighted_index, 1);
    assert_eq!(second.candidates[0].text, first.candidates[0].text);
    let back = e.prev_page();
    assert_eq!(back.page, 0);
    assert_eq!(back.candidates[0].text, first.candidates[0].text);
    assert_eq!(back.highlighted_index, 0);
}

#[test]
fn paging_without_composition_is_a_noop() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let n = e.next_page();
    assert_eq!(n.page, 0);
    assert!(n.candidates.is_empty());
    assert!(n.raw_input.is_empty());
    assert_eq!(e.prev_page().page, 0);
}

#[test]
fn snippets_via_engine_trigger_search_remove() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let id = e.snippet_add(Some("dz"), "Address", "1 Example Street").unwrap();
    e.snippet_add(None, "Greeting", "你好，世界").unwrap();
    assert!(e.snippet_add(None, "bad", "password: hunter2hunter2").is_err());
    assert_eq!(e.snippet_list().len(), 2);
    assert_eq!(e.snippet_search("example").len(), 1);
    let out = type_str(&mut e, "dz");
    assert_eq!(out.candidates[0].text, "1 Example Street");
    assert_eq!(out.candidates[0].source, kb_core::CandidateSource::Snippet);
    let committed = e.process_key(KeyEvent::key_down(KeyCode::Space));
    assert_eq!(committed.commit.as_deref(), Some("1 Example Street"));
    assert!(e.snippet_remove(id).unwrap());
    assert!(!e.snippet_remove(id).unwrap());
}

#[test]
fn stats_counters_and_sensitive_records_nothing() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    e.set_current_day(20_100);
    type_str(&mut e, "nihao");
    e.process_key(KeyEvent::key_down(KeyCode::Backspace));
    type_str(&mut e, "o");
    e.process_key(KeyEvent::key_down(KeyCode::Space));
    e.note_en_commit(5);
    e.note_external_backspace(2);
    let before = e.stats_snapshot();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].compositions_started, 1);
    assert_eq!(before[0].backspaces_in_composition, 1);
    assert_eq!(before[0].commits_zh, 1);
    assert_eq!(before[0].commits_en, 1);
    assert_eq!(before[0].external_backspaces, 2);
    assert!(e.stats_snapshot_json().contains("\"day\":20100"));

    e.set_sensitive_field(true);
    type_str(&mut e, "nihao");
    e.process_key(KeyEvent::key_down(KeyCode::Space));
    e.note_en_commit(9);
    e.note_external_backspace(5);
    assert_eq!(e.stats_snapshot(), before);
}

#[test]
fn raw_ascii_learned_only_after_repeat() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    for _ in 0..2 {
        type_str(&mut e, "playertwo");
        e.process_key(KeyEvent::key_down(KeyCode::Enter));
    }
    let out = type_str(&mut e, "playertwo");
    assert!(out
        .candidates
        .iter()
        .any(|c| c.text == "playertwo" && c.source == kb_core::CandidateSource::UserHistory));
}

#[test]
fn up_down_wrap_highlight_and_space_commits_highlighted() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut e, "zhong");
    let n = out.candidates.len();
    assert!(n >= 2);
    let out = e.process_key(KeyEvent::key_down(KeyCode::Up));
    assert_eq!(out.highlighted_index, n - 1);
    let out = e.process_key(KeyEvent::key_down(KeyCode::Down));
    assert_eq!(out.highlighted_index, 0);
    let out = e.process_key(KeyEvent::key_down(KeyCode::Down));
    assert_eq!(out.highlighted_index, 1);
    let expected = out.candidates[1].text.clone();
    let out = e.process_key(KeyEvent::key_down(KeyCode::Space));
    assert_eq!(out.commit.as_deref(), Some(expected.as_str()));
    assert!(out.raw_input.is_empty());
}

#[test]
fn select_out_of_range_does_not_commit_or_lose_composition() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    type_str(&mut e, "nihao");
    let out = e.select_candidate(99);
    assert!(out.commit.is_none());
    assert_eq!(out.raw_input, "nihao");
    let out = e.select_candidate_global(9999);
    assert!(out.commit.is_none());
    assert_eq!(out.raw_input, "nihao");
}

#[test]
fn punctuation_while_composing_commits_candidate_then_punctuation() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    type_str(&mut e, "nihao");
    let out = e.process_key(KeyEvent::char(','));
    assert_eq!(out.commit.as_deref(), Some("你好，"));
    assert!(out.raw_input.is_empty());
}

#[test]
fn toggle_mode_flips_and_returns_new_mode() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let start = engine.mode();
    let next = engine.toggle_mode();
    assert_ne!(start, next);
    assert_eq!(engine.mode(), next);
    assert_eq!(engine.toggle_mode(), start);
}

#[test]
fn reset_composition_clears_state() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut engine, "nihao");
    assert!(!out.candidates.is_empty());
    engine.reset_composition();
    let out = engine.next_page();
    assert!(out.raw_input.is_empty());
    assert!(out.preedit.is_empty());
    assert!(out.candidates.is_empty());
    assert_eq!(out.page, 0);
}

#[test]
fn set_context_influences_bigram_ranking() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    engine.set_context("你好");
    let out = type_str(&mut engine, "shijie");
    assert_eq!(out.candidates[0].text, "世界");
}

#[test]
fn load_dictionary_bytes_swaps_dictionary_and_rejects_garbage() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), Dictionary::new());
    let out = type_str(&mut engine, "nihao");
    assert!(out.candidates.iter().all(|c| c.text != "你好"));

    // Loading while composing recomputes candidates.
    engine
        .load_dictionary_bytes(&test_dict().to_bytes())
        .expect("valid dictionary");
    let out = engine.next_page();
    assert!(out.candidates.iter().any(|c| c.text == "你好"));

    assert!(engine.load_dictionary_bytes(b"not a dictionary").is_err());
    // A failed load keeps the previous dictionary.
    engine.reset_composition();
    let out = type_str(&mut engine, "nihao");
    assert!(out.candidates.iter().any(|c| c.text == "你好"));
}

#[test]
fn set_fuzzy_config_refreshes_candidates_while_composing() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut engine, "zi'dao");
    assert!(out.candidates.iter().all(|c| c.text != "知道"));
    engine.set_fuzzy_config(FuzzyConfig::all());
    let out = engine.next_page();
    assert!(out.candidates.iter().any(|c| c.text == "知道"));
}

#[test]
fn sensitive_field_flag_roundtrips() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    assert!(!engine.is_sensitive_field());
    engine.set_sensitive_field(true);
    assert!(engine.is_sensitive_field());
}

#[test]
fn shift_tap_while_composing_commits_raw_and_switches_mode() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    type_str(&mut engine, "nihao");
    engine.process_key(KeyEvent::key_down(KeyCode::Shift));
    let out = engine.process_key(KeyEvent::key_up(KeyCode::Shift));
    assert_eq!(out.commit.as_deref(), Some("nihao"));
    assert_eq!(out.mode, InputMode::En);
    assert!(out.raw_input.is_empty());
}

#[test]
fn ctrl_shortcuts_and_key_up_are_not_consumed_and_keep_composition() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    type_str(&mut engine, "ni");
    let mut ev = KeyEvent::char('a');
    ev.modifiers.ctrl = true;
    let out = engine.process_key(ev);
    assert!(!out.consumed);
    assert_eq!(out.raw_input, "ni");

    let mut up = KeyEvent::char('x');
    up.is_key_down = false;
    let out = engine.process_key(up);
    assert!(!out.consumed);
    assert_eq!(out.raw_input, "ni");
}

#[test]
fn en_mode_passes_keys_through_without_composing() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    engine.set_mode(InputMode::En);
    let out = engine.process_key(KeyEvent::char('h'));
    assert!(!out.consumed);
    assert!(out.raw_input.is_empty() && out.candidates.is_empty());
}

#[test]
fn digit_beyond_page_size_commits_top_candidate_plus_digit() {
    let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
    type_str(&mut engine, "nihao");
    let out = engine.process_key(KeyEvent::char('9'));
    let commit = out.commit.expect("commit");
    assert!(
        commit.ends_with('9') && commit.chars().count() >= 2,
        "{commit}"
    );
    assert!(out.raw_input.is_empty());
}

#[test]
fn select_candidate_uses_current_page_offset() {
    let cfg = EngineConfig {
        page_size: 1,
        ..EngineConfig::default()
    };
    let mut e = Engine::with_dictionary(cfg, test_dict());
    let first = type_str(&mut e, "zhong");
    assert!(first.total_candidates >= 2);
    let second_text = {
        let out = e.next_page();
        assert_eq!(out.page, 1);
        out.candidates[1].text.clone()
    };
    // Index 0 on page 1 is the second candidate overall, not the first.
    let out = e.select_candidate(0);
    assert!(out.consumed);
    assert_eq!(out.commit.as_deref(), Some(second_text.as_str()));
    assert!(out.raw_input.is_empty());
    assert_eq!(out.page, 0);
}

#[test]
fn commit_raw_commits_typed_text_and_clears_composition() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    // Nothing composing: not consumed, nothing committed.
    let none = e.commit_raw();
    assert!(!none.consumed);
    assert!(none.commit.is_none());

    type_str(&mut e, "nihao");
    let out = e.commit_raw();
    assert!(out.consumed);
    assert_eq!(out.commit.as_deref(), Some("nihao"));
    assert!(out.raw_input.is_empty());
    assert!(out.candidates.is_empty());
}

#[test]
fn selection_is_not_learned_in_sensitive_field() {
    let tmp_db = PathBuf::from("/tmp/kb_core_test_sensitive_select.tsv");
    let _ = std::fs::remove_file(&tmp_db);
    let _ = std::fs::remove_file(tmp_db.with_extension("key"));
    let cfg = EngineConfig {
        user_db_path: Some(tmp_db.clone()),
        ..EngineConfig::default()
    };
    let mut e = Engine::with_dictionary(cfg, test_dict());
    e.set_sensitive_field(true);
    type_str(&mut e, "guo");
    let out = e.select_candidate(0);
    assert!(out.commit.is_some());
    e.save_user_history().unwrap();
    // Nothing was learned: reload (decrypting) and check the history is empty.
    assert!(tmp_db.exists(), "encrypted file should have been written");
    let reloaded = kb_core::learning::UserHistory::load_from_file(&tmp_db).unwrap();
    assert!(
        reloaded.lookup_unigrams("guo").is_empty(),
        "sensitive selection was learned"
    );
    let _ = std::fs::remove_file(&tmp_db);
    let _ = std::fs::remove_file(tmp_db.with_extension("key"));
}

#[test]
fn fuzzy_config_any_enabled_matches_presets() {
    assert!(!FuzzyConfig::none().any_enabled());
    assert!(FuzzyConfig::all().any_enabled());
    let one = FuzzyConfig {
        uan_uang: true,
        ..FuzzyConfig::none()
    };
    assert!(one.any_enabled());
}

/// Deterministic xorshift so the fuzz test is reproducible without a `rand` dep.
fn xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn random_key_sequences_never_panic() {
    let alphabet: Vec<char> = "abcdefghijklmnopqrstuvwxyzABC' 0123456789.,;éñ中😀\u{0}\u{7f}"
        .chars()
        .collect();
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    for round in 0..40 {
        let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
        if round % 2 == 1 {
            engine.set_fuzzy_config(FuzzyConfig::all());
        }
        for _ in 0..200 {
            let r = xorshift(&mut seed);
            match r % 11 {
                0 => {
                    engine.process_key(KeyEvent::key_down(KeyCode::Backspace));
                }
                1 => {
                    engine.select_candidate((r >> 8) as usize % 12);
                }
                2 => {
                    engine.commit_raw();
                }
                3 if r.is_multiple_of(97) => engine.reset_composition(),
                _ => {
                    let c = alphabet[(r >> 16) as usize % alphabet.len()];
                    let out = engine.process_key(KeyEvent::char(c));
                    // Preedit must stay valid UTF-8 and candidates non-empty text.
                    assert!(out.candidates.iter().all(|c| !c.text.is_empty()));
                }
            }
        }
    }
}

/// Test reranker that reverses candidate order, to prove the hook is applied.
struct ReverseReranker;

impl kb_core::Reranker for ReverseReranker {
    fn rerank(&self, _context: &str, _pinyin: &str, candidates: &mut [kb_core::Candidate]) {
        candidates.reverse();
    }
}

#[test]
fn installed_reranker_reorders_candidates() {
    let mut plain = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let base = type_str(&mut plain, "zhongguo");
    let base_texts: Vec<_> = base.candidates.iter().map(|c| c.text.clone()).collect();
    assert!(base_texts.len() > 1);

    let mut reranked = Engine::with_dictionary(EngineConfig::default(), test_dict());
    reranked.set_reranker(Box::new(ReverseReranker));
    let out = type_str(&mut reranked, "zhongguo");
    let texts: Vec<_> = out.candidates.iter().map(|c| c.text.clone()).collect();
    assert_ne!(texts, base_texts, "reranker must change the order");
    assert_eq!(texts.len(), base_texts.len());
}

#[test]
fn select_candidate_global_ignores_page_and_rejects_out_of_range() {
    let cfg = EngineConfig {
        page_size: 1,
        ..EngineConfig::default()
    };
    let mut e = Engine::with_dictionary(cfg, test_dict());
    let first = type_str(&mut e, "zhong");
    let total = first.total_candidates;
    assert!(total >= 2);
    let out = e.select_candidate_global(total);
    assert!(!out.consumed && out.commit.is_none());
    assert_eq!(out.raw_input, "zhong");
    let out = e.select_candidate_global(1);
    assert!(out.consumed && out.commit.is_some());
    assert!(out.raw_input.is_empty());
}

#[test]
fn engine_new_reports_missing_or_corrupt_dictionary() {
    let dir = std::env::temp_dir().join(format!("kb_engine_new_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let missing = EngineConfig {
        dict_path: Some(dir.join("nope.bin")),
        ..EngineConfig::default()
    };
    assert!(Engine::new(missing).is_err());
    let bad = dir.join("bad.bin");
    std::fs::write(&bad, b"not a dictionary").unwrap();
    let corrupt = EngineConfig {
        dict_path: Some(bad),
        ..EngineConfig::default()
    };
    assert!(Engine::new(corrupt).is_err());
    assert!(Engine::new(EngineConfig::default()).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn all_emoji_filters_by_category_and_save_history_without_path_is_ok() {
    let e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let all = e.all_emoji(None);
    let kao = e.all_emoji(Some(EmojiCategory::Kaomoji));
    assert!(!kao.is_empty() && kao.len() < all.len());
    assert!(kao.iter().all(|x| x.category == EmojiCategory::Kaomoji));
    assert!(e.save_user_history().is_ok());
}

#[test]
fn minus_and_equals_page_while_composing() {
    let cfg = EngineConfig {
        page_size: 1,
        ..EngineConfig::default()
    };
    let mut e = Engine::with_dictionary(cfg, test_dict());
    type_str(&mut e, "zhong");
    let fwd = e.process_key(KeyEvent::char('='));
    assert!(fwd.consumed);
    assert_eq!(fwd.page, 1);
    let back = e.process_key(KeyEvent::char('-'));
    assert!(back.consumed);
    assert_eq!(back.page, 0);
    assert_eq!(e.process_key(KeyEvent::char(']')).page, 1);
    assert_eq!(e.process_key(KeyEvent::char('[')).page, 0);
}

#[test]
fn editing_keys_without_composition_are_not_consumed() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    for code in [
        KeyCode::Backspace,
        KeyCode::Escape,
        KeyCode::Enter,
        KeyCode::Space,
        KeyCode::Tab,
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::PageUp,
        KeyCode::PageDown,
    ] {
        let out = e.process_key(KeyEvent::key_down(code));
        assert!(!out.consumed, "{code:?}");
        assert!(out.commit.is_none(), "{code:?}");
        assert!(out.raw_input.is_empty(), "{code:?}");
    }
}

#[test]
fn leading_digit_and_apostrophe_do_not_start_composition() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    for c in ['1', '\''] {
        let out = e.process_key(KeyEvent::char(c));
        assert!(out.raw_input.is_empty(), "{c}");
    }
    assert!(e.process_key(KeyEvent::char('7')).raw_input.is_empty());
}

#[test]
fn tab_while_composing_keeps_composition() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    type_str(&mut e, "nihao");
    let out = e.process_key(KeyEvent::key_down(KeyCode::Tab));
    assert!(out.commit.is_none());
    assert_eq!(out.raw_input, "nihao");
}

#[test]
fn shift_with_ctrl_held_does_not_toggle_mode() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let mut down = KeyEvent::key_down(KeyCode::Shift);
    down.modifiers.ctrl = true;
    e.process_key(down);
    e.process_key(KeyEvent::key_up(KeyCode::Shift));
    assert_eq!(e.mode(), InputMode::Zh);
}

#[test]
fn shift_chord_with_another_key_does_not_toggle_mode() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    e.process_key(KeyEvent::key_down(KeyCode::Shift));
    e.process_key(KeyEvent::char('a')); // Shift+A style chord cancels the tap
    e.process_key(KeyEvent::key_up(KeyCode::Shift));
    assert_eq!(e.mode(), InputMode::Zh);
}

#[test]
fn shift_tap_without_composition_has_no_commit() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    e.process_key(KeyEvent::key_down(KeyCode::Shift));
    let out = e.process_key(KeyEvent::key_up(KeyCode::Shift));
    assert!(out.commit.is_none());
    assert_eq!(out.mode, InputMode::En);
}

#[test]
fn zh_punctuation_disabled_passes_ascii_punctuation_through() {
    let cfg = EngineConfig {
        enable_zh_punctuation: false,
        ..EngineConfig::default()
    };
    let mut e = Engine::with_dictionary(cfg, test_dict());
    // Not composing: nothing to commit, key is left to the application.
    let out = e.process_key(KeyEvent::char(','));
    assert!(out.commit.is_none());
    // Composing: top candidate is committed followed by the literal ASCII char.
    type_str(&mut e, "nihao");
    let out = e.process_key(KeyEvent::char(','));
    assert_eq!(out.commit.as_deref(), Some("你好,"));
}

#[test]
fn long_context_is_trimmed_without_breaking_char_boundaries() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    e.set_mode(InputMode::En);
    for _ in 0..200 {
        e.process_key(KeyEvent::char('国'));
    }
    e.set_mode(InputMode::Zh);
    // Still functional after heavy context growth (no panic on multibyte trim).
    let out = type_str(&mut e, "nihao");
    assert!(!out.candidates.is_empty());
}

#[test]
fn max_candidates_caps_ranked_list() {
    let mut e = Engine::with_dictionary(
        EngineConfig {
            max_candidates: 2,
            page_size: 5,
            ..EngineConfig::default()
        },
        test_dict(),
    );
    let out = type_str(&mut e, "zhong");
    assert!(out.total_candidates <= 2, "got {}", out.total_candidates);
    assert!(!out.candidates.is_empty());
}

#[test]
fn jianpin_disabled_does_not_expand_initials() {
    let mut e = Engine::with_dictionary(
        EngineConfig {
            enable_jianpin: false,
            ..EngineConfig::default()
        },
        test_dict(),
    );
    let out = type_str(&mut e, "zg");
    assert!(
        out.candidates.iter().all(|c| c.text != "中国"),
        "jianpin result leaked while disabled"
    );
}

#[test]
fn config_reflects_live_sensitive_and_fuzzy_changes() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    assert!(!e.config().sensitive_field);
    assert!(!e.config().fuzzy.any_enabled());
    e.set_sensitive_field(true);
    e.set_fuzzy_config(FuzzyConfig::all());
    assert!(e.config().sensitive_field);
    assert!(e.config().fuzzy.any_enabled());
}

#[test]
fn select_candidate_with_huge_index_is_rejected_without_overflow() {
    let cfg = EngineConfig {
        page_size: 1,
        ..EngineConfig::default()
    };
    let mut e = Engine::with_dictionary(cfg, test_dict());
    type_str(&mut e, "zhong");
    e.next_page();
    // `page * page_size + index` must not overflow for hostile FFI indices.
    let out = e.select_candidate(usize::MAX);
    assert!(out.commit.is_none());
    assert_eq!(out.raw_input, "zhong");
}

#[test]
fn page_size_zero_does_not_panic() {
    let cfg = EngineConfig {
        page_size: 0,
        ..EngineConfig::default()
    };
    let mut e = Engine::with_dictionary(cfg, test_dict());
    type_str(&mut e, "nihao");
    e.next_page();
    e.prev_page();
    // Only requirement: no panic or arithmetic overflow with a degenerate page size.
    let _ = e.select_candidate(0);
}

#[test]
fn very_long_and_non_ascii_input_does_not_panic() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    // 128 letters: enough to stress composition without a minute-long test run.
    let long = "zhongguo".repeat(16);
    let out = type_str(&mut e, &long);
    assert_eq!(out.raw_input, long);
    e.reset_composition();
    let mixed = type_str(&mut e, "ni好hao\u{1F600}Ä");
    // Mixed / non-ASCII input must not panic or leave the engine unusable.
    let _ = mixed;
    e.reset_composition();
    let out = type_str(&mut e, "nihao");
    assert!(
        !out.candidates.is_empty(),
        "engine must still produce candidates after reset"
    );
}

#[test]
fn mixed_english_surfaces_in_zh_mode() {
    let mut d = test_dict();
    d.insert_en("hello", 6.0);
    d.insert_en("help", 5.5);
    d.insert_en("you", 7.0);
    d.finalize();
    let mut e = Engine::with_dictionary(EngineConfig::default(), d);
    let out = type_str(&mut e, "hello");
    assert!(
        out.candidates.iter().take(3).any(|c| c.text == "hello"),
        "exact EN word should surface near top: {:?}",
        out.candidates.iter().map(|c| &c.text).collect::<Vec<_>>()
    );
    e.reset_composition();
    let out = type_str(&mut e, "you");
    assert!(
        out.candidates.iter().take(4).any(|c| c.text == "you"),
        "EN homophone should be visible: {:?}",
        out.candidates.iter().map(|c| &c.text).collect::<Vec<_>>()
    );
}

#[test]
fn predict_next_zh_and_en() {
    let mut d = test_dict();
    d.insert_bigram("今天", "晚上", 3.6);
    d.insert_bigram("今天", "下午", 3.4);
    d.insert_bigram("thank", "you", 4.6);
    d.finalize();
    let e = Engine::with_dictionary(EngineConfig::default(), d);
    assert_eq!(e.predict_next("今天", 8), vec!["晚上", "下午"]);
    assert_eq!(e.predict_next("thank", 8), vec!["you"]);
    assert!(e.predict_next("", 8).is_empty());
    assert!(e.predict_next("不存在词", 8).is_empty());
}

#[test]
fn partial_selection_keeps_remainder_composition() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut e, "zhongguorenmin");
    let idx = out
        .candidates
        .iter()
        .position(|c| c.text == "中国")
        .expect("prefix candidate 中国");
    assert_eq!(out.candidates[idx].consumed, "zhongguo".len());
    // Dropdown path (global index).
    let out = e.select_candidate_global(idx);
    assert_eq!(out.commit.as_deref(), Some("中国"));
    assert_eq!(out.raw_input, "renmin", "remainder must not be cleared");
    assert_eq!(out.preedit, "ren'min");
    assert!(
        out.candidates.iter().any(|c| c.text == "人民"),
        "fresh candidates for remainder: {:?}",
        out.candidates
    );
    // Selecting the remainder's full candidate finishes the phrase.
    let idx = out.candidates.iter().position(|c| c.text == "人民").unwrap();
    let out = e.select_candidate_global(idx);
    assert_eq!(out.commit.as_deref(), Some("人民"));
    assert!(out.raw_input.is_empty());
    assert!(out.preedit.is_empty());
}

#[test]
fn partial_selection_first_syllable_and_incomplete_tail() {
    // First-syllable candidate of a longer phrase.
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut e, "zhongguorenmin");
    let idx = out.candidates.iter().position(|c| c.text == "中").unwrap();
    let out = e.select_candidate_global(idx);
    assert_eq!(out.commit.as_deref(), Some("中"));
    assert_eq!(out.raw_input, "guorenmin");

    // Incomplete trailing syllable stays composing after a partial pick.
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut e, "zhongguorenm");
    let idx = out
        .candidates
        .iter()
        .position(|c| c.text == "中国")
        .expect("prefix candidate with incomplete tail");
    let out = e.select_candidate_global(idx);
    assert_eq!(out.commit.as_deref(), Some("中国"));
    assert_eq!(out.raw_input, "renm");
    assert!(!out.candidates.is_empty());
}

#[test]
fn full_selection_still_clears_composition() {
    let mut e = Engine::with_dictionary(EngineConfig::default(), test_dict());
    let out = type_str(&mut e, "zhongguorenmin");
    let idx = out
        .candidates
        .iter()
        .position(|c| c.text == "中国人民")
        .expect("full-phrase candidate");
    let out = e.select_candidate_global(idx);
    assert_eq!(out.commit.as_deref(), Some("中国人民"));
    assert!(out.raw_input.is_empty());
    assert!(out.preedit.is_empty());
}
