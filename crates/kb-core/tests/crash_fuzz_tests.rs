//! Regression: no tap sequence may crash the engine. Deterministic
//! pseudo-random operation sequences (double space, rapid zh/en
//! toggling, stale candidate indices, paging past the end, emoji /
//! snippet / prediction calls with odd input) must never panic —
//! on Android a Rust panic crossing JNI aborts the IME process.

use kb_core::{Dictionary, Engine, EngineConfig, InputMode, KeyCode, KeyEvent};

fn test_dict() -> Dictionary {
    let mut d = Dictionary::new();
    d.insert_zh("中国", "zhong guo", 10.5);
    d.insert_zh("中国人民", "zhong guo ren min", 9.8);
    d.insert_zh("你好", "ni hao", 10.2);
    d.insert_zh("世界", "shi jie", 9.7);
    d.insert_zh("我", "wo", 9.7);
    d.insert_zh("卡了", "ka le", 9.0);
    d.insert_zh("一会儿", "yi hui r", 9.0);
    d.insert_bigram("你好", "世界", 2.8);
    d.insert_en("hello", 9.6);
    d.insert_en("world", 9.5);
    d.finalize();
    d
}

/// Tiny deterministic LCG so failures reproduce exactly.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

#[test]
fn random_tap_sequences_never_panic() {
    let chars: Vec<char> = "abcdefghijklmnopqrstuvwxyz'0123456789.,!?;: ".chars().collect();
    for seed in 0..40u64 {
        let mut engine = Engine::with_dictionary(EngineConfig::default(), test_dict());
        let mut rng = Rng(0x9e3779b97f4a7c15 ^ seed.wrapping_mul(0x2545f4914f6cdd1d));
        for _ in 0..2000 {
            match rng.below(14) {
                0..=5 => {
                    let c = chars[rng.below(chars.len() as u64) as usize];
                    engine.process_key(KeyEvent::char(c));
                }
                6 => {
                    // Double / triple space.
                    engine.process_key(KeyEvent::key_down(KeyCode::Space));
                    engine.process_key(KeyEvent::key_down(KeyCode::Space));
                }
                7 => {
                    engine.toggle_mode();
                }
                8 => {
                    engine.set_mode(if rng.below(2) == 0 {
                        InputMode::Zh
                    } else {
                        InputMode::En
                    });
                }
                9 => {
                    // Stale / out-of-range candidate indices.
                    engine.select_candidate_global(rng.below(80) as usize);
                    engine.select_candidate(rng.below(20) as usize);
                }
                10 => {
                    engine.next_page();
                    engine.prev_page();
                    engine.prev_page();
                }
                11 => {
                    engine.process_key(KeyEvent::key_down(KeyCode::Backspace));
                    engine.commit_raw();
                }
                12 => {
                    let _ = engine.predict_next("你好 ", 8);
                    let _ = engine.predict_next("", 8);
                    let _ = engine.predict_next("hello ", 0);
                    let _ = engine.en_suggestions("he", 10);
                    let _ = engine.en_suggestions("", 10);
                }
                _ => {
                    engine.reset_composition();
                    engine.set_sensitive_field(rng.below(2) == 0);
                }
            }
        }
    }
}
