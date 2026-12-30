use std::path::PathBuf;
use std::process::Command;

use kb_core::{Dictionary, Engine, EngineConfig, FuzzyConfig};
use kb_sim::{score_eval, toggle_fuzzy, Args};

const ZH_STARTER: &str = include_str!("../../../data/raw/zh_starter.tsv");
const ZH_BIGRAMS: &str = include_str!("../../../data/raw/zh_bigrams.tsv");
const EVAL_SMALL: &str = include_str!("fixtures/eval_small.tsv");

fn starter_dict() -> Dictionary {
    let mut d = Dictionary::new();
    for line in ZH_STARTER.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let p: Vec<&str> = line.split('\t').collect();
        d.insert_zh(p[0], p[1], p[2].parse().unwrap());
    }
    for line in ZH_BIGRAMS.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let p: Vec<&str> = line.split('\t').collect();
        d.insert_bigram(p[0], p[1], p[2].parse().unwrap());
    }
    d.finalize();
    d
}

fn engine() -> Engine {
    Engine::with_dictionary(EngineConfig::default(), starter_dict())
}

fn argv(v: &[&str]) -> Vec<String> {
    std::iter::once("kb-sim")
        .chain(v.iter().copied())
        .map(String::from)
        .collect()
}

#[test]
fn eval_fixture_meets_minimum_thresholds() {
    let r = score_eval(&mut engine(), EVAL_SMALL);
    assert!(r.clean_total >= 10, "clean_total={}", r.clean_total);
    assert!(r.fuzzy_total >= 5, "fuzzy_total={}", r.fuzzy_total);
    assert_eq!(r.total(), r.clean_total + r.fuzzy_total);
    assert!(r.clean_top5 >= r.clean_top1);
    assert!(r.fuzzy_top5 >= r.fuzzy_top1);
    // Thresholds are minimums that pass today; misses are shown on failure.
    assert!(
        r.clean_top5 * 100 >= r.clean_total * CLEAN_TOP5_MIN_PCT,
        "{r:?}"
    );
    assert!(
        r.clean_top1 * 100 >= r.clean_total * CLEAN_TOP1_MIN_PCT,
        "{r:?}"
    );
    assert!(
        r.fuzzy_top5 * 100 >= r.fuzzy_total * FUZZY_TOP5_MIN_PCT,
        "{r:?}"
    );
    assert!(r.misses.len() <= 10);
}

const CLEAN_TOP1_MIN_PCT: usize = 80;
const CLEAN_TOP5_MIN_PCT: usize = 90;
const FUZZY_TOP5_MIN_PCT: usize = 70;

#[test]
fn eval_stable_cases_hit_top1() {
    let tsv = "clean_x\tnihao\t你好\nclean_x\tbeijing\t北京\n";
    let r = score_eval(&mut engine(), tsv);
    assert_eq!((r.clean_total, r.clean_top1, r.clean_top5), (2, 2, 2));
    assert_eq!(r.fuzzy_total, 0);
    assert!(r.misses.is_empty());
}

#[test]
fn eval_skips_comments_blank_and_malformed_and_records_misses() {
    let tsv = "# c\n\nbadline\nclean_x\tnihao\n clean_x\tnihao\t不存在 \n";
    let r = score_eval(&mut engine(), tsv);
    assert_eq!(r.total(), 1);
    assert_eq!(r.clean_top1, 0);
    assert_eq!(r.misses.len(), 1);
    assert_eq!(r.misses[0].1, "nihao");
    assert_eq!(r.misses[0].3, "你好");
}

#[test]
fn eval_fuzzy_kind_enables_fuzzy_matching() {
    let r = score_eval(&mut engine(), "fuzzy_x\tsijie\t世界\n");
    assert_eq!(r.fuzzy_total, 1);
    assert_eq!(r.fuzzy_top5, 1);
}

#[test]
fn toggle_fuzzy_every_flag() {
    type Get = fn(&FuzzyConfig) -> bool;
    let flags: [(&str, Get); 11] = [
        ("zh_z", |f| f.zh_z),
        ("ch_c", |f| f.ch_c),
        ("sh_s", |f| f.sh_s),
        ("n_l", |f| f.n_l),
        ("f_h", |f| f.f_h),
        ("r_l", |f| f.r_l),
        ("in_ing", |f| f.in_ing),
        ("en_eng", |f| f.en_eng),
        ("an_ang", |f| f.an_ang),
        ("ian_iang", |f| f.ian_iang),
        ("uan_uang", |f| f.uan_uang),
    ];
    for (name, get) in flags {
        let mut f = FuzzyConfig::none();
        assert!(toggle_fuzzy(&mut f, name), "{name}");
        assert!(get(&f), "{name} on");
        // Only this flag changed.
        assert_ne!(f, FuzzyConfig::none());
        assert!(toggle_fuzzy(&mut f, name));
        assert!(!get(&f), "{name} off");
        assert_eq!(f, FuzzyConfig::none());
    }
}

#[test]
fn toggle_fuzzy_all_none_and_unknown() {
    let mut f = FuzzyConfig::none();
    assert!(toggle_fuzzy(&mut f, "all"));
    assert_eq!(f, FuzzyConfig::all());
    assert!(toggle_fuzzy(&mut f, "none"));
    assert_eq!(f, FuzzyConfig::none());
    let before = f;
    assert!(!toggle_fuzzy(&mut f, "bogus"));
    assert!(!toggle_fuzzy(&mut f, ""));
    assert_eq!(f, before);
}

#[test]
fn args_parsing() {
    assert_eq!(Args::parse(&argv(&[])), Args::default());
    let a = Args::parse(&argv(&[
        "--dict", "d.bin", "--eval", "e.tsv", "--bench", "--raw", "-h",
    ]));
    assert_eq!(a.dict_path, Some(PathBuf::from("d.bin")));
    assert_eq!(a.eval_path, Some(PathBuf::from("e.tsv")));
    assert!(a.bench && a.raw_tty && a.help);
    assert!(Args::parse(&argv(&["--help"])).help);
    // Value flag without a value, and unknown args, are ignored.
    let a = Args::parse(&argv(&["--wat", "--dict"]));
    assert_eq!(a, Args::default());
}

#[test]
fn cli_eval_and_help_smoke() {
    let dir = std::env::temp_dir().join(format!("kb-sim-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dict = dir.join("dict.bin");
    std::fs::write(&dict, starter_dict().to_bytes()).unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/eval_small.tsv");

    let out = Command::new(env!("CARGO_BIN_EXE_kb-sim"))
        .arg("--dict")
        .arg(&dict)
        .arg("--eval")
        .arg(&fixture)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(stdout.contains("Eval complete"), "{stdout}");
    assert!(stdout.contains("clean_long: top1="), "{stdout}");
    assert!(stdout.contains("fuzzy_long: top1="), "{stdout}");

    let out = Command::new(env!("CARGO_BIN_EXE_kb-sim"))
        .arg("--help")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(stdout.contains(":fuzzy"));
    assert!(stdout.contains("ian_iang") && stdout.contains("uan_uang"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn eval_caps_recorded_misses_at_200_but_counts_all() {
    let tsv = "clean_x\tnihao\t不存在\n".repeat(250);
    let r = score_eval(&mut engine(), &tsv);
    assert_eq!(r.clean_total, 250);
    assert_eq!(r.clean_top1, 0);
    assert_eq!(r.clean_top5, 0);
    assert_eq!(r.misses.len(), 200);
}

#[test]
fn eval_empty_input_yields_empty_report() {
    let r = score_eval(&mut engine(), "");
    assert_eq!(r.total(), 0);
    assert!(r.misses.is_empty());
}

#[test]
fn args_value_flag_consumes_next_token_even_if_flag_like() {
    let a = Args::parse(&argv(&["--dict", "--bench"]));
    assert_eq!(a.dict_path, Some(PathBuf::from("--bench")));
    assert!(!a.bench);
}
