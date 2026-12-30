//! Testable pieces of the `kb-sim` simulator: argument parsing, fuzzy-flag
//! toggling and the TSV evaluation scorer. Terminal I/O lives in `main.rs`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use kb_core::{Engine, FuzzyConfig};

/// Parsed command-line arguments.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Args {
    /// Path given via `--dict`.
    pub dict_path: Option<PathBuf>,
    /// Path given via `--eval`.
    pub eval_path: Option<PathBuf>,
    /// `--bench` was given.
    pub bench: bool,
    /// `--raw` was given (raw terminal key input).
    pub raw_tty: bool,
    /// `--help`/`-h` was given.
    pub help: bool,
}

impl Args {
    /// Parse arguments; `args[0]` is the program name and is skipped.
    /// Unknown arguments are ignored; `--dict`/`--eval` without a value are ignored.
    pub fn parse(args: &[String]) -> Self {
        let mut out = Args::default();
        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--bench" => out.bench = true,
                "--raw" => out.raw_tty = true,
                "--dict" if i + 1 < args.len() => {
                    i += 1;
                    out.dict_path = Some(PathBuf::from(&args[i]));
                }
                "--eval" if i + 1 < args.len() => {
                    i += 1;
                    out.eval_path = Some(PathBuf::from(&args[i]));
                }
                "--help" | "-h" => out.help = true,
                _ => {}
            }
            i += 1;
        }
        out
    }
}

/// Toggle a named fuzzy flag. Returns `false` for an unknown flag.
pub fn toggle_fuzzy(fuzzy: &mut FuzzyConfig, flag: &str) -> bool {
    match flag {
        "zh_z" => fuzzy.zh_z = !fuzzy.zh_z,
        "ch_c" => fuzzy.ch_c = !fuzzy.ch_c,
        "sh_s" => fuzzy.sh_s = !fuzzy.sh_s,
        "n_l" => fuzzy.n_l = !fuzzy.n_l,
        "f_h" => fuzzy.f_h = !fuzzy.f_h,
        "r_l" => fuzzy.r_l = !fuzzy.r_l,
        "in_ing" => fuzzy.in_ing = !fuzzy.in_ing,
        "en_eng" => fuzzy.en_eng = !fuzzy.en_eng,
        "an_ang" => fuzzy.an_ang = !fuzzy.an_ang,
        "ian_iang" => fuzzy.ian_iang = !fuzzy.ian_iang,
        "uan_uang" => fuzzy.uan_uang = !fuzzy.uan_uang,
        "all" => *fuzzy = FuzzyConfig::all(),
        "none" => *fuzzy = FuzzyConfig::none(),
        _ => return false,
    }
    true
}

/// A single top-1 miss: (kind, pinyin, expected, got).
pub type Miss = (String, String, String, String);

/// Aggregate results of scoring an eval TSV.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EvalReport {
    /// Number of non-fuzzy cases scored.
    pub clean_total: usize,
    /// Non-fuzzy cases whose first candidate matched.
    pub clean_top1: usize,
    /// Non-fuzzy cases whose expected text was within the first five candidates.
    pub clean_top5: usize,
    /// Number of fuzzy cases scored.
    pub fuzzy_total: usize,
    /// Fuzzy cases whose first candidate matched.
    pub fuzzy_top1: usize,
    /// Fuzzy cases whose expected text was within the first five candidates.
    pub fuzzy_top5: usize,
    /// Up to 200 sample top-1 misses.
    pub misses: Vec<Miss>,
    /// Per-kind (total, top1, top5) breakdown.
    pub by_kind: BTreeMap<String, (usize, usize, usize)>,
}

impl EvalReport {
    /// Total number of scored cases (clean + fuzzy).
    pub fn total(&self) -> usize {
        self.clean_total + self.fuzzy_total
    }
}

/// Score an eval TSV (`kind \t pinyin \t expected`; `#` comments and blank
/// lines skipped). Kinds starting with `fuzzy` run with all fuzzy flags on,
/// everything else with fuzzy off.
pub fn score_eval(engine: &mut Engine, tsv: &str) -> EvalReport {
    let mut r = EvalReport::default();
    for line in tsv.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.splitn(3, '\t');
        let (Some(kind), Some(py), Some(expected)) = (cols.next(), cols.next(), cols.next()) else {
            continue;
        };
        engine.reset_composition();
        let is_fuzzy = kind.starts_with("fuzzy");
        engine.set_fuzzy_config(if is_fuzzy {
            FuzzyConfig::all()
        } else {
            FuzzyConfig::none()
        });
        let last = engine.compose_pinyin(py);
        let top1 = last
            .candidates
            .first()
            .map(|c| c.text.as_str())
            .unwrap_or("");
        let in_top5 = last.candidates.iter().take(5).any(|c| c.text == expected);
        let is_top1 = top1 == expected;

        let (total, t1, t5) = if is_fuzzy {
            (&mut r.fuzzy_total, &mut r.fuzzy_top1, &mut r.fuzzy_top5)
        } else {
            (&mut r.clean_total, &mut r.clean_top1, &mut r.clean_top5)
        };
        *total += 1;
        *t1 += is_top1 as usize;
        *t5 += in_top5 as usize;
        let e = r.by_kind.entry(kind.to_string()).or_default();
        e.0 += 1;
        e.1 += is_top1 as usize;
        e.2 += in_top5 as usize;
        if !is_top1 && r.misses.len() < 200 {
            r.misses
                .push((kind.into(), py.into(), expected.into(), top1.into()));
        }
    }
    r
}
