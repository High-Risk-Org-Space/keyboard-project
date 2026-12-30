//! Engine-level Double Pinyin (shuangpin) tests; per-scheme key tables live in `shuangpin.rs`.

use kb_core::shuangpin::encode_syllable;
use kb_core::{
    CandidateSource, Dictionary, Engine, EngineConfig, EngineOutput, FuzzyConfig, KeyCode,
    KeyEvent, PinyinScheme,
};

const SCHEMES: [PinyinScheme; 3] = [
    PinyinScheme::Microsoft,
    PinyinScheme::Xiaohe,
    PinyinScheme::NaturalCode,
];

fn dict() -> Dictionary {
    let mut d = Dictionary::new();
    d.insert_zh("中国", "zhong guo", 10.5);
    d.insert_zh("中", "zhong", 9.0);
    d.insert_zh("国", "guo", 9.0);
    d.insert_zh("你好", "ni hao", 10.2);
    d.insert_zh("北京", "bei jing", 9.9);
    d.insert_zh("上海", "shang hai", 9.8);
    d.insert_zh("世界", "shi jie", 9.7);
    d.insert_zh("爱", "ai", 9.0);
    d.insert_zh("饿", "e", 8.0);
    d.insert_zh("欧", "ou", 8.0);
    d.insert_zh("女", "nv", 9.0);
    d.insert_zh("略", "lve", 8.5);
    d.insert_zh("有", "you", 9.5);
    d.insert_zh("为", "wei", 9.5);
    d.insert_zh("远", "yuan", 9.0);
    d.insert_zh("她", "ta", 9.0);
    d.insert_zh("他", "ta", 9.1);
    d.insert_zh("塌", "ta", 5.0);
    d.insert_zh("踏", "ta", 5.0);
    d.insert_zh("塔", "ta", 5.0);
    d.insert_zh("獭", "ta", 5.0);
    d.insert_zh("拓", "ta", 5.0);
    d.insert_zh("遢", "ta", 5.0);
    d.insert_en("hello", 9.6);
    d.finalize();
    d
}

fn engine(scheme: PinyinScheme) -> Engine {
    let cfg = EngineConfig {
        pinyin_scheme: scheme,
        ..EngineConfig::default()
    };
    Engine::with_dictionary(cfg, dict())
}

/// Double Pinyin keys for space-separated full-pinyin syllables.
fn keys(scheme: PinyinScheme, pinyin: &str) -> String {
    pinyin
        .split(' ')
        .flat_map(|s| encode_syllable(scheme, s).unwrap_or_else(|| panic!("no keys for {s}")))
        .collect()
}

fn type_str(e: &mut Engine, s: &str) -> EngineOutput {
    let mut out = EngineOutput::default();
    for c in s.chars() {
        out = e.process_key(KeyEvent::char(c));
    }
    out
}

fn top(out: &EngineOutput) -> &str {
    &out.candidates[0].text
}

#[test]
fn default_scheme_is_quanpin_and_unchanged() {
    assert_eq!(EngineConfig::default().pinyin_scheme, PinyinScheme::Quanpin);
    let mut e = Engine::with_dictionary(EngineConfig::default(), dict());
    let out = type_str(&mut e, "zhongguo");
    assert_eq!(out.preedit, "zhong'guo");
    assert_eq!(top(&out), "中国");
    // `vs` is not a pinyin word in quanpin: raw letters are kept as typed.
    e.reset_composition();
    let out = type_str(&mut e, "vs");
    assert_eq!(out.raw_input, "vs");
}

#[test]
fn multi_syllable_candidates_in_every_scheme() {
    for scheme in SCHEMES {
        for (pinyin, want) in [
            ("zhong guo", "中国"),
            ("ni hao", "你好"),
            ("bei jing", "北京"),
            ("shang hai", "上海"),
            ("shi jie", "世界"),
        ] {
            let mut e = engine(scheme);
            let k = keys(scheme, pinyin);
            let out = type_str(&mut e, &k);
            assert_eq!(top(&out), want, "{scheme:?} {k}");
            assert_eq!(out.preedit, pinyin.replace(' ', "'"), "{scheme:?} {k}");
            assert_eq!(out.raw_input, k);
            let c = e.process_key(KeyEvent::key_down(KeyCode::Space));
            assert_eq!(c.commit.as_deref(), Some(want));
            assert!(c.preedit.is_empty());
        }
    }
}

#[test]
fn zero_initial_syllables() {
    for scheme in SCHEMES {
        for (pinyin, want) in [("ai", "爱"), ("e", "饿"), ("ou", "欧")] {
            let mut e = engine(scheme);
            let out = type_str(&mut e, &keys(scheme, pinyin));
            assert_eq!(out.preedit, pinyin, "{scheme:?}");
            assert_eq!(top(&out), want, "{scheme:?} {pinyin}");
        }
    }
    // Spot-check the literal keys so the helper cannot mask a table error.
    let mut e = engine(PinyinScheme::Xiaohe);
    assert_eq!(top(&type_str(&mut e, "ad")), "爱");
    let mut e = engine(PinyinScheme::Microsoft);
    assert_eq!(top(&type_str(&mut e, "ol")), "爱");
    let mut e = engine(PinyinScheme::NaturalCode);
    assert_eq!(top(&type_str(&mut e, "al")), "爱");
}

#[test]
fn v_umlaut_and_glide_syllables() {
    let mut e = engine(PinyinScheme::Xiaohe);
    assert_eq!(top(&type_str(&mut e, "nv")), "女"); // nü
    e.reset_composition();
    assert_eq!(top(&type_str(&mut e, "lt")), "略"); // lüe
    e.reset_composition();
    assert_eq!(top(&type_str(&mut e, "yz")), "有"); // you
    e.reset_composition();
    assert_eq!(top(&type_str(&mut e, "ww")), "为"); // wei
    e.reset_composition();
    assert_eq!(top(&type_str(&mut e, "yr")), "远"); // yuan
    let mut e = engine(PinyinScheme::Microsoft);
    assert_eq!(top(&type_str(&mut e, "ny")), "女");
    e.reset_composition();
    assert_eq!(top(&type_str(&mut e, "yb")), "有");
}

#[test]
fn microsoft_semicolon_is_ing() {
    let mut e = engine(PinyinScheme::Microsoft);
    let out = type_str(&mut e, "bzj;");
    assert_eq!(out.preedit, "bei'jing");
    assert_eq!(top(&out), "北京");
    // Not a syllable key position -> punctuation path (commit top + full-width `；`).
    let mut e = engine(PinyinScheme::Microsoft);
    type_str(&mut e, "vs");
    let out = e.process_key(KeyEvent::char(';'));
    assert_eq!(out.commit.as_deref(), Some("中；"));
    // Idle `;` stays punctuation too.
    let mut e = engine(PinyinScheme::Microsoft);
    let out = e.process_key(KeyEvent::char(';'));
    assert_eq!(out.commit.as_deref(), Some("；"));
}

#[test]
fn pending_initial_shows_in_preedit() {
    let mut e = engine(PinyinScheme::Xiaohe);
    let out = type_str(&mut e, "ni");
    assert_eq!(out.preedit, "ni");
    let out = type_str(&mut e, "u");
    assert_eq!(out.preedit, "ni'sh");
    // zero-initial pending key is shown verbatim
    e.reset_composition();
    let out = type_str(&mut e, "o");
    assert_eq!(out.preedit, "o");
    assert!(out.consumed);
    // Enter commits the raw keys that were typed
    let c = e.process_key(KeyEvent::key_down(KeyCode::Enter));
    assert_eq!(c.commit.as_deref(), Some("o"));
}

#[test]
fn invalid_key_sequences_are_swallowed() {
    let mut e = engine(PinyinScheme::Xiaohe);
    type_str(&mut e, "j");
    // `jb` -> j + in? valid (jin); `jz` -> j + ou is not a syllable.
    let out = e.process_key(KeyEvent::char('z'));
    assert!(out.consumed);
    assert_eq!(out.raw_input, "j");
    assert_eq!(out.preedit, "j");
    // buffer still usable
    let out = e.process_key(KeyEvent::char('b'));
    assert_eq!(out.raw_input, "jb");
    assert_eq!(out.preedit, "jin");

    // Microsoft: `o` + `q` is not a syllable; the `q` is swallowed.
    let mut e = engine(PinyinScheme::Microsoft);
    type_str(&mut e, "o");
    let out = e.process_key(KeyEvent::char('q'));
    assert!(out.consumed);
    assert_eq!(out.raw_input, "o");
    let mut e = engine(PinyinScheme::Microsoft);
    // `;` after a complete syllable is not valid either; apostrophe is ignored while composing.
    type_str(&mut e, "ni");
    let out = e.process_key(KeyEvent::char('\''));
    assert!(out.consumed);
    assert_eq!(out.raw_input, "ni");
}

// Key tables were checked against Rime's official double-pinyin schemas (no files copied).
#[test]
fn rime_style_alternate_spellings_are_accepted() {
    let mut e = engine(PinyinScheme::Microsoft);
    let out = type_str(&mut e, "al");
    assert_eq!(out.preedit, "ai");
    let mut e = engine(PinyinScheme::Xiaohe);
    let out = type_str(&mut e, "jv");
    assert_eq!(out.preedit, "ju");
}

#[test]
fn backspace_removes_one_key() {
    let mut e = engine(PinyinScheme::Xiaohe);
    let out = type_str(&mut e, "vsg");
    assert_eq!(out.preedit, "zhong'g");
    let out = e.process_key(KeyEvent::key_down(KeyCode::Backspace));
    assert_eq!(out.raw_input, "vs");
    assert_eq!(out.preedit, "zhong");
    assert_eq!(top(&out), "中");
    let out = e.process_key(KeyEvent::key_down(KeyCode::Backspace));
    assert_eq!(out.raw_input, "v");
    assert_eq!(out.preedit, "zh");
    let out = e.process_key(KeyEvent::key_down(KeyCode::Backspace));
    assert!(out.raw_input.is_empty());
    assert!(out.preedit.is_empty());
    assert!(out.candidates.is_empty());
    // retype after emptying
    assert_eq!(top(&type_str(&mut e, "vsgo")), "中国");
}

#[test]
fn switch_scheme_at_runtime_cancels_composition() {
    let mut e = engine(PinyinScheme::Quanpin);
    type_str(&mut e, "zhong");
    e.set_pinyin_scheme(PinyinScheme::Xiaohe);
    assert_eq!(e.pinyin_scheme(), PinyinScheme::Xiaohe);
    assert_eq!(e.config().pinyin_scheme, PinyinScheme::Xiaohe);
    let out = e.process_key(KeyEvent::key_down(KeyCode::Escape));
    assert!(out.raw_input.is_empty());
    assert_eq!(top(&type_str(&mut e, "vsgo")), "中国");

    // Same scheme again: composition kept.
    e.set_pinyin_scheme(PinyinScheme::Xiaohe);
    let out = e.process_key(KeyEvent::key_down(KeyCode::Backspace));
    assert_eq!(out.raw_input, "vsg");

    // Different layout: same keys decode differently (`ni` + `u`..)
    e.reset_composition();
    e.set_pinyin_scheme(PinyinScheme::Microsoft);
    assert_eq!(type_str(&mut e, "hk").preedit, "hao");
    e.reset_composition();
    e.set_pinyin_scheme(PinyinScheme::Xiaohe);
    assert_eq!(type_str(&mut e, "hk").preedit, "huai");
    e.reset_composition();
    e.set_pinyin_scheme(PinyinScheme::Quanpin);
    assert_eq!(type_str(&mut e, "zhongguo").preedit, "zhong'guo");
}

#[test]
fn candidates_page_and_digit_select() {
    let mut e = engine(PinyinScheme::Xiaohe);
    let out = type_str(&mut e, "ta"); // t + a -> "ta" with 7 homophones
    assert_eq!(out.preedit, "ta");
    assert!(out.total_candidates > 5);
    assert_eq!(out.candidates.len(), out.total_candidates); // full list for dropdown hosts
    let out = e.process_key(KeyEvent::key_down(KeyCode::PageDown));
    assert_eq!(out.page, 1);
    let out = e.process_key(KeyEvent::key_down(KeyCode::PageUp));
    assert_eq!(out.page, 0);
    let want = out.candidates[1].text.clone();
    let c = e.process_key(KeyEvent::char('2'));
    assert_eq!(c.commit.as_deref(), Some(want.as_str()));
}

#[test]
fn raw_ascii_fallback_is_typed_keys_and_no_inline_english() {
    let mut e = engine(PinyinScheme::Xiaohe);
    // "he" would prefix-match the English word "hello" in quanpin.
    let out = type_str(&mut e, "he");
    assert!(out
        .candidates
        .iter()
        .all(|c| c.source != CandidateSource::EnglishInline));
    let raw = out
        .candidates
        .iter()
        .find(|c| c.source == CandidateSource::RawAscii)
        .expect("raw fallback");
    assert_eq!(raw.text, "he");
    let out = type_str(&mut e, "vs");
    let raw = out
        .candidates
        .iter()
        .find(|c| c.source == CandidateSource::RawAscii)
        .unwrap();
    assert_eq!(raw.text, "hevs");
}

#[test]
fn fuzzy_and_learning_work_on_decoded_pinyin() {
    let mut e = engine(PinyinScheme::Xiaohe);
    e.set_fuzzy_config(FuzzyConfig {
        zh_z: true,
        ..FuzzyConfig::none()
    });
    // `zs` = z + ong -> "zong"; zh_z fuzzy also finds zhong -> 中国
    let out = type_str(&mut e, "zsgo");
    assert!(
        out.candidates.iter().any(|c| c.text == "中国"),
        "{:?}",
        out.candidates
    );

    // Learning: choose the 2nd "ta" candidate; it becomes top next time.
    // Learning is keyed on the decoded pinyin reading, so a Double Pinyin session must learn
    // exactly like the equivalent full-pinyin session.
    let scores = |out: &EngineOutput| -> Vec<(String, f32)> {
        out.candidates
            .iter()
            .map(|c| (c.text.clone(), c.score as f32))
            .collect()
    };
    let mut sp = engine(PinyinScheme::NaturalCode);
    let mut qp = engine(PinyinScheme::Quanpin);
    let before = scores(&type_str(&mut sp, "ta"));
    sp.select_candidate(1);
    qp.process_key(KeyEvent::char('t'));
    qp.process_key(KeyEvent::char('a'));
    qp.select_candidate(1);
    let after_sp = scores(&type_str(&mut sp, "ta"));
    let after_qp = scores(&type_str(&mut qp, "ta"));
    assert_ne!(before, after_sp, "selection must be recorded");
    assert_eq!(after_sp, after_qp);

    // Sensitive fields never learn.
    let mut e = engine(PinyinScheme::NaturalCode);
    e.set_sensitive_field(true);
    let first = top(&type_str(&mut e, "ta")).to_string();
    e.select_candidate(1);
    assert_eq!(top(&type_str(&mut e, "ta")), first);
}

#[test]
fn en_mode_and_shift_toggle_ignore_scheme() {
    let mut e = engine(PinyinScheme::Xiaohe);
    type_str(&mut e, "vs");
    e.set_mode(kb_core::InputMode::En);
    let out = e.process_key(KeyEvent::char('v'));
    assert!(!out.consumed);
    assert!(out.raw_input.is_empty());

    // A real Shift tap (down + up) commits the typed keys and toggles to EN regardless of scheme.
    let mut e = engine(PinyinScheme::Xiaohe);
    type_str(&mut e, "vs");
    e.process_key(KeyEvent::key_down(KeyCode::Shift));
    let out = e.process_key(KeyEvent::key_up(KeyCode::Shift));
    assert_eq!(out.commit.as_deref(), Some("vs"));
    assert_eq!(out.mode, kb_core::InputMode::En);
    assert!(out.raw_input.is_empty());
}

#[test]
fn lone_zero_initial_key_decodes_as_itself() {
    // Typing `e`/`o`/`a` alone yields real candidates (never an empty pinyin string).
    let mut e = engine(PinyinScheme::Xiaohe);
    let out = type_str(&mut e, "e");
    assert_eq!(out.preedit, "e");
    assert_eq!(top(&out), "饿");
    let c = e.process_key(KeyEvent::key_down(KeyCode::Space));
    assert_eq!(c.commit.as_deref(), Some("饿"));

    // `a` has no dictionary entry: Space still commits something (the typed key), not nothing.
    for scheme in SCHEMES {
        let mut e = engine(scheme);
        type_str(&mut e, "a");
        let c = e.process_key(KeyEvent::key_down(KeyCode::Space));
        assert!(c.consumed, "{scheme:?}");
        // Either a prefix-matched candidate (爱) or the typed key; never empty.
        assert!(
            c.commit.as_deref().is_some_and(|t| !t.is_empty()),
            "{scheme:?}"
        );
        assert!(c.raw_input.is_empty());
    }
    // Punctuation after a lone zero-initial key commits then emits the punctuation.
    let mut e = engine(PinyinScheme::Xiaohe);
    type_str(&mut e, "a");
    let c = e.process_key(KeyEvent::char(','));
    let t = c.commit.as_deref().unwrap_or_default();
    assert!(t.chars().count() >= 2 && t.ends_with('，'), "{t:?}");
    assert!(c.raw_input.is_empty());

    // Preedit and decoded text agree (`nio` is `ni'o`, both displayed and decoded).
    let mut e = engine(PinyinScheme::Xiaohe);
    let out = type_str(&mut e, "nio");
    assert_eq!(out.preedit, "ni'o");
}

#[test]
fn typing_after_page_down_resets_page() {
    let mut e = engine(PinyinScheme::Xiaohe);
    type_str(&mut e, "ta");
    let out = e.process_key(KeyEvent::key_down(KeyCode::PageDown));
    assert_eq!(out.page, 1);
    // A further key recomputes candidates from page 0.
    let out = type_str(&mut e, "ni");
    assert_eq!(out.page, 0);
    assert_eq!(out.raw_input, "tani");
    assert_eq!(out.preedit, "ta'ni");
}

#[test]
fn uppercase_letters_are_keys_and_commit_typed_case() {
    let mut e = engine(PinyinScheme::Xiaohe);
    let out = type_str(&mut e, "NI");
    assert_eq!(out.raw_input, "NI");
    assert_eq!(out.preedit, "ni");
    let mut e = engine(PinyinScheme::Xiaohe);
    type_str(&mut e, "Ni");
    let out = type_str(&mut e, "hc");
    assert_eq!(top(&out), "你好");
    // Mixed-case keys with no match fall back to the exact typed text.
    let mut e = engine(PinyinScheme::Xiaohe);
    type_str(&mut e, "Q");
    let c = e.process_key(KeyEvent::key_down(KeyCode::Enter));
    assert_eq!(c.commit.as_deref(), Some("Q"));
}

#[test]
fn microsoft_semicolon_after_invalid_pending_initial_is_swallowed() {
    let mut e = engine(PinyinScheme::Microsoft);
    type_str(&mut e, "g");
    // `g;` (g + ing) is not a syllable: consumed, buffer unchanged.
    let out = e.process_key(KeyEvent::char(';'));
    assert!(out.consumed);
    assert_eq!(out.raw_input, "g");
    // Valid `p;` = ping.
    e.reset_composition();
    let out = type_str(&mut e, "p;");
    assert_eq!(out.preedit, "ping");
}
