//! Optional on-device sentence reranker for [`kb_core::Engine`].
//!
//! [`NeuralReranker`] always applies a small heuristic scorer. With the `onnx`
//! Cargo feature and a local model + tokenizer it can add ONNX Runtime scores
//! as well (telemetry disabled). The `kb-ffi` and `kb-jni` bridges build engines
//! through [`new_engine`] so the C `enable_rerank` / JNI `enableRerank` flag
//! really installs it. The default (heuristic-only) build is pure, deterministic
//! and does no I/O and no network access.

#[cfg(feature = "onnx")]
use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(feature = "onnx")]
use std::sync::Mutex;

use kb_core::{Candidate, CandidateSource, CoreError, Engine, EngineConfig, Reranker};

/// Installs a heuristic-only [`NeuralReranker`] (`RerankConfig::new()`) on `engine` when `enable` is true.
///
/// When `enable` is false this is a no-op: it does not install a reranker and does not remove one
/// that is already installed. Call it on a freshly built engine (as [`new_engine`] does).
pub fn install(engine: &mut Engine, enable: bool) {
    if enable {
        engine.set_reranker(Box::new(NeuralReranker::new(RerankConfig::new())));
    }
}

/// Builds an [`Engine`] from `config`, installing the reranker when `enable_rerank` is true.
///
/// This is the single entry point used by the C and JNI bridges.
pub fn new_engine(config: EngineConfig, enable_rerank: bool) -> Result<Engine, CoreError> {
    let mut engine = Engine::new(config)?;
    install(&mut engine, enable_rerank);
    Ok(engine)
}

/// Configuration for the optional on-device sentence reranker.
#[derive(Debug, Clone, Default)]
pub struct RerankConfig {
    /// Optional path to a local ONNX sentence-scoring model (used when `onnx` feature is enabled).
    pub model_path: Option<PathBuf>,
    /// Optional path to HuggingFace `tokenizer.json` (defaults to sibling `tokenizer.json` next to `model_path`).
    pub tokenizer_path: Option<PathBuf>,
    /// Weight applied to the reranker's contextual score delta.
    pub alpha: f64,
}

impl RerankConfig {
    /// Creates a config with no model configured and `alpha = 1.0`.
    ///
    /// Note: `RerankConfig::default()` yields `alpha = 0.0` (no bonuses).
    pub fn new() -> Self {
        Self {
            model_path: None,
            tokenizer_path: None,
            alpha: 1.0,
        }
    }
}

#[cfg(feature = "onnx")]
struct OnnxState {
    session: Mutex<ort::session::Session>,
    vocab: HashMap<String, i64>,
    cls_id: i64,
    sep_id: i64,
    unk_id: i64,
}

#[cfg(feature = "onnx")]
impl OnnxState {
    fn load(
        model_path: &std::path::Path,
        tokenizer_path: Option<&std::path::Path>,
    ) -> Option<Self> {
        if !model_path.is_file() {
            return None;
        }
        let tok_path = tokenizer_path
            .map(PathBuf::from)
            .or_else(|| model_path.parent().map(|p| p.join("tokenizer.json")))
            .filter(|p| p.is_file())?;

        let tok_raw = std::fs::read_to_string(&tok_path).ok()?;
        let tok_json: serde_json::Value = serde_json::from_str(&tok_raw).ok()?;
        let vocab_obj = tok_json.get("model")?.get("vocab")?.as_object()?;
        let mut vocab = HashMap::with_capacity(vocab_obj.len());
        for (k, v) in vocab_obj {
            if let Some(id) = v.as_i64() {
                vocab.insert(k.clone(), id);
            }
        }
        let cls_id = *vocab.get("[CLS]").unwrap_or(&101);
        let sep_id = *vocab.get("[SEP]").unwrap_or(&102);
        let unk_id = *vocab.get("[UNK]").unwrap_or(&100);

        let env = ort::init().with_telemetry(false).build().ok()?;
        let session = ort::session::Session::builder(&env)
            .ok()?
            .with_intra_threads(2)
            .ok()?
            .commit_from_file(model_path)
            .ok()?;

        Some(Self {
            session: Mutex::new(session),
            vocab,
            cls_id,
            sep_id,
            unk_id,
        })
    }

    fn encode(&self, context: &str, text: &str) -> (Vec<i64>, usize) {
        let mut ids = Vec::with_capacity(64);
        ids.push(self.cls_id);
        // Include up to last 12 chars of context for contextual disambiguation
        let ctx_chars: Vec<char> = context.chars().collect();
        let ctx_start = ctx_chars.len().saturating_sub(12);
        for &ch in &ctx_chars[ctx_start..] {
            let s = ch.to_string();
            ids.push(*self.vocab.get(&s).unwrap_or(&self.unk_id));
        }
        let cand_start = ids.len();
        for ch in text.chars() {
            let s = ch.to_string();
            ids.push(*self.vocab.get(&s).unwrap_or(&self.unk_id));
        }
        ids.push(self.sep_id);
        (ids, cand_start)
    }

    fn score_sentence(&self, context: &str, text: &str) -> Option<f64> {
        let (ids, cand_start) = self.encode(context, text);
        let seq_len = ids.len();
        let cand_len = text.chars().count();
        if cand_len == 0 || seq_len < 3 {
            return None;
        }
        let attn = vec![1i64; seq_len];
        let token_type = vec![0i64; seq_len];

        let input_ids = ort::value::Tensor::from_array(([1usize, seq_len], ids.clone())).ok()?;
        let attention_mask = ort::value::Tensor::from_array(([1usize, seq_len], attn)).ok()?;
        let token_type_ids =
            ort::value::Tensor::from_array(([1usize, seq_len], token_type)).ok()?;

        let mut session = self.session.lock().ok()?;
        let outputs = session
            .run(ort::inputs![
                "input_ids" => input_ids,
                "attention_mask" => attention_mask,
                "token_type_ids" => token_type_ids,
            ])
            .ok()?;

        let (_shape, logits) = outputs[0].try_extract_tensor::<f32>().ok()?;
        let vocab_size = logits.len() / seq_len;
        if vocab_size == 0 {
            return None;
        }

        let mut log_prob_sum = 0.0f64;
        for pos in cand_start..(cand_start + cand_len) {
            let target_id = ids[pos] as usize;
            let row = &logits[pos * vocab_size..(pos + 1) * vocab_size];
            if target_id >= row.len() {
                continue;
            }
            let max_v = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let sum_exp: f64 = row.iter().map(|&x| ((x - max_v) as f64).exp()).sum();
            let lp = (row[target_id] - max_v) as f64 - sum_exp.ln();
            log_prob_sum += lp;
        }
        Some(log_prob_sum / cand_len as f64)
    }
}

/// On-device sentence reranker implementing [`kb_core::Reranker`].
///
/// When compiled with `--features onnx` and configured with a valid local `.onnx` model + `tokenizer.json`,
/// it runs quantized ONNX inference on top-5 candidates when `>= 2` syllables are present; otherwise it
/// gracefully falls back to a lightweight contextual feature scorer.
pub struct NeuralReranker {
    config: RerankConfig,
    #[cfg(feature = "onnx")]
    onnx: Option<OnnxState>,
}

impl NeuralReranker {
    /// Builds a reranker; loads the ONNX model only when the `onnx` feature is on and paths are valid.
    pub fn new(config: RerankConfig) -> Self {
        #[cfg(feature = "onnx")]
        let onnx = config
            .model_path
            .as_deref()
            .and_then(|p| OnnxState::load(p, config.tokenizer_path.as_deref()));

        Self {
            config,
            #[cfg(feature = "onnx")]
            onnx,
        }
    }

    /// Returns true if an on-device ONNX model is loaded (requires `onnx` feature).
    pub fn is_onnx_active(&self) -> bool {
        #[cfg(feature = "onnx")]
        {
            self.onnx.is_some()
        }
        #[cfg(not(feature = "onnx"))]
        {
            false
        }
    }

    fn score_candidate_heuristic(&self, context: &str, pinyin: &str, cand: &Candidate) -> f64 {
        if cand.source == CandidateSource::RawAscii || cand.source == CandidateSource::Emoji {
            return cand.score;
        }
        let syl_count = pinyin.split('\'').filter(|s| !s.is_empty()).count();
        let char_count = cand.text.chars().count();

        let mut bonus = 0.0;
        if syl_count > 1 && char_count == syl_count {
            bonus += 1.2 * self.config.alpha;
        }
        if !context.is_empty() && cand.source == CandidateSource::UserHistory {
            bonus += 0.8 * self.config.alpha;
        }
        if cand.source == CandidateSource::EnglishInline
            && pinyin
                .chars()
                .any(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            bonus += 1.5 * self.config.alpha;
        }

        cand.score + bonus
    }
}

impl Reranker for NeuralReranker {
    fn rerank(&self, context: &str, pinyin: &str, candidates: &mut [Candidate]) {
        if candidates.len() <= 1 {
            return;
        }

        #[cfg(feature = "onnx")]
        if let Some(ref onnx) = self.onnx {
            let syl_count = pinyin.split('\'').filter(|s| !s.is_empty()).count();
            if syl_count >= 2 {
                let top_k = candidates.len().min(5);
                for cand in candidates.iter_mut().take(top_k) {
                    if matches!(
                        cand.source,
                        CandidateSource::Dictionary | CandidateSource::UserHistory
                    ) {
                        if let Some(avg_lp) = onnx.score_sentence(context, &cand.text) {
                            cand.score += avg_lp * self.config.alpha;
                        }
                    }
                }
            }
        }

        for cand in candidates.iter_mut() {
            cand.score = self.score_candidate_heuristic(context, pinyin, cand);
        }
        candidates.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reranker_prefers_full_syllable_match() {
        let rr = NeuralReranker::new(RerankConfig::new());
        let mut cands = vec![
            Candidate {
                text: "中".into(),
                reading: "zhong".into(),
                annotation: None,
                score: 10.0,
                source: CandidateSource::Dictionary,
                consumed: 0,
            },
            Candidate {
                text: "中国".into(),
                reading: "zhong guo".into(),
                annotation: None,
                score: 9.5,
                source: CandidateSource::Dictionary,
                consumed: 0,
            },
        ];
        rr.rerank("", "zhong'guo", &mut cands);
        assert_eq!(cands[0].text, "中国");
    }

    fn cand(text: &str, score: f64, source: CandidateSource) -> Candidate {
        Candidate {
            text: text.into(),
            reading: String::new(),
            annotation: None,
            score,
            source,
            consumed: 0,
        }
    }

    #[test]
    fn empty_and_single_candidate_are_untouched() {
        let rr = NeuralReranker::new(RerankConfig::new());
        let mut none: Vec<Candidate> = vec![];
        rr.rerank("ctx", "ni'hao", &mut none);
        assert!(none.is_empty());
        let mut one = vec![cand("你好", 3.0, CandidateSource::Dictionary)];
        rr.rerank("ctx", "ni'hao", &mut one);
        assert_eq!(one[0].score, 3.0);
    }

    #[test]
    fn raw_ascii_and_emoji_keep_their_score() {
        let rr = NeuralReranker::new(RerankConfig::new());
        let mut c = vec![
            cand("ni", 2.0, CandidateSource::RawAscii),
            cand("x", 1.0, CandidateSource::Emoji),
        ];
        rr.rerank("", "ni'hao", &mut c);
        assert_eq!(c[0].score, 2.0);
        assert_eq!(c[1].score, 1.0);
    }

    #[test]
    fn user_history_bonus_needs_context() {
        let rr = NeuralReranker::new(RerankConfig::new());
        let mk = || {
            vec![
                cand("甲", 5.0, CandidateSource::Dictionary),
                cand("乙", 4.5, CandidateSource::UserHistory),
            ]
        };
        let mut no_ctx = mk();
        rr.rerank("", "a", &mut no_ctx);
        assert_eq!(no_ctx[0].text, "甲");
        let mut with_ctx = mk();
        rr.rerank("上文", "a", &mut with_ctx);
        assert_eq!(with_ctx[0].text, "乙");
    }

    #[test]
    fn english_inline_bonus_for_upper_or_digit_input() {
        let rr = NeuralReranker::new(RerankConfig::new());
        let mk = || {
            vec![
                cand("中", 5.0, CandidateSource::Dictionary),
                cand("iPhone", 4.0, CandidateSource::EnglishInline),
            ]
        };
        let mut lower = mk();
        rr.rerank("", "iphone", &mut lower);
        assert_eq!(lower[0].text, "中");
        let mut upper = mk();
        rr.rerank("", "iPhone", &mut upper);
        assert_eq!(upper[0].text, "iPhone");
    }

    #[test]
    fn zero_alpha_disables_bonuses() {
        let rr = NeuralReranker::new(RerankConfig {
            alpha: 0.0,
            ..RerankConfig::new()
        });
        let mut c = vec![
            cand("中", 10.0, CandidateSource::Dictionary),
            cand("中国", 9.5, CandidateSource::Dictionary),
        ];
        rr.rerank("", "zhong'guo", &mut c);
        assert_eq!(c[0].text, "中");
    }

    fn rerank_dict() -> kb_core::Dictionary {
        let mut d = kb_core::Dictionary::new();
        d.insert_zh("中", "zhong", 9.0);
        d.insert_zh("国", "guo", 9.0);
        d.insert_zh("中国", "zhong guo", 9.0);
        d.insert_zh("中国话", "zhong guo", 9.2);
        d.finalize();
        d
    }

    fn texts(e: &mut Engine) -> Vec<String> {
        let mut last = None;
        for ch in "zhongguo".chars() {
            last = Some(e.process_key(kb_core::KeyEvent {
                code: kb_core::KeyCode::Char(ch),
                modifiers: Default::default(),
                is_key_down: true,
            }));
        }
        last.unwrap()
            .candidates
            .into_iter()
            .map(|c| c.text)
            .collect()
    }

    #[test]
    fn install_flag_changes_engine_ranking_only_when_on() {
        let mut plain = Engine::with_dictionary(EngineConfig::default(), rerank_dict());
        let base = texts(&mut plain);
        assert_eq!(base.first().map(String::as_str), Some("中国话"));

        let mut off = Engine::with_dictionary(EngineConfig::default(), rerank_dict());
        install(&mut off, false);
        assert_eq!(texts(&mut off), base, "off must be a no-op");

        let mut on = Engine::with_dictionary(EngineConfig::default(), rerank_dict());
        install(&mut on, true);
        let ranked = texts(&mut on);
        assert_ne!(ranked, base, "on must change the ranking");
        assert_eq!(ranked.first().map(String::as_str), Some("中国"));
    }

    #[test]
    fn new_engine_honours_flag() {
        let path = std::env::temp_dir().join(format!("kb_rerank_test_{}.kbdt", std::process::id()));
        std::fs::write(&path, rerank_dict().to_bytes()).unwrap();
        let config = || EngineConfig {
            dict_path: Some(path.clone()),
            ..EngineConfig::default()
        };

        let mut plain = Engine::with_dictionary(EngineConfig::default(), rerank_dict());
        let base = texts(&mut plain);
        let mut off = new_engine(config(), false).unwrap();
        let mut on = new_engine(config(), true).unwrap();
        let (off_t, on_t) = (texts(&mut off), texts(&mut on));
        std::fs::remove_file(&path).ok();

        assert_eq!(off_t, base, "flag=false must not alter ranking");
        assert_ne!(on_t, base, "flag=true must install the reranker");
        assert_eq!(on_t.first().map(String::as_str), Some("中国"));
    }

    #[test]
    fn onnx_inactive_without_model() {
        let rr = NeuralReranker::new(RerankConfig::new());
        assert!(!rr.is_onnx_active());
    }

    #[test]
    fn config_new_defaults() {
        let c = RerankConfig::new();
        assert!(c.model_path.is_none() && c.tokenizer_path.is_none());
        assert_eq!(c.alpha, 1.0);
    }

    #[test]
    fn missing_model_file_falls_back_to_heuristic() {
        let rr = NeuralReranker::new(RerankConfig {
            model_path: Some(PathBuf::from("/nonexistent/model.onnx")),
            ..RerankConfig::new()
        });
        assert!(!rr.is_onnx_active());
        let mut c = vec![
            cand("中", 10.0, CandidateSource::Dictionary),
            cand("中国", 9.5, CandidateSource::Dictionary),
        ];
        rr.rerank("", "zhong'guo", &mut c);
        assert_eq!(c[0].text, "中国");
    }

    #[test]
    fn equal_scores_keep_original_order() {
        let rr = NeuralReranker::new(RerankConfig::new());
        let mut c = vec![
            cand("甲", 5.0, CandidateSource::Dictionary),
            cand("乙", 5.0, CandidateSource::Dictionary),
            cand("丙", 5.0, CandidateSource::Dictionary),
        ];
        rr.rerank("", "a", &mut c);
        let order: Vec<_> = c.iter().map(|x| x.text.as_str()).collect();
        assert_eq!(order, ["甲", "乙", "丙"]);
    }
}

#[cfg(test)]
mod nan_tests {
    use super::*;

    #[test]
    fn nan_scores_do_not_panic_when_sorting() {
        let rr = NeuralReranker::new(RerankConfig::new());
        let mk = |t: &str, s: f64| Candidate {
            text: t.into(),
            reading: String::new(),
            annotation: None,
            score: s,
            source: CandidateSource::Dictionary,
            consumed: 0,
        };
        let mut c = vec![mk("甲", f64::NAN), mk("乙", 1.0), mk("丙", 2.0)];
        rr.rerank("", "a", &mut c);
        assert_eq!(c.len(), 3);
    }
}
