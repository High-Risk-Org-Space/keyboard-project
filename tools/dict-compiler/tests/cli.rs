use std::fs;
use std::path::PathBuf;
use std::process::Command;

use kb_core::Dictionary;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_dict-compiler"))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("dict-compiler-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn compiles_all_three_inputs() {
    let d = tmp("ok");
    fs::write(
        d.join("zh.tsv"),
        "# comment\n你好\tni hao\t10\n\n世界\tshi jie\n",
    )
    .unwrap();
    fs::write(d.join("bg.tsv"), "你好\t世界\t2.5\n").unwrap();
    fs::write(d.join("en.tsv"), "apple\t7\nbanana\n").unwrap();
    let out = d.join("nested/out.bin");
    let st = bin()
        .args(["--zh"])
        .arg(d.join("zh.tsv"))
        .arg("--bigram")
        .arg(d.join("bg.tsv"))
        .arg("--en")
        .arg(d.join("en.tsv"))
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(st.status.success());
    let dict = Dictionary::from_bytes(&fs::read(&out).unwrap()).unwrap();
    assert_eq!(dict.zh_len(), 2);
    assert_eq!(dict.bigram_len(), 1);
    assert_eq!(dict.en_len(), 2);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn missing_required_args_fail() {
    assert_eq!(bin().output().unwrap().status.code(), Some(1));
    assert_eq!(
        bin()
            .args(["--zh", "x.tsv"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn unknown_argument_fails_and_help_succeeds() {
    assert_eq!(
        bin().arg("--bogus").output().unwrap().status.code(),
        Some(1)
    );
    assert!(bin().arg("--help").output().unwrap().status.success());
}

#[test]
fn malformed_lines_are_skipped_and_defaults_applied() {
    let d = tmp("edge");
    // Single-column ZH line is skipped; bad freq falls back to the default.
    fs::write(
        d.join("zh.tsv"),
        "只有词\n  你好 \t ni hao \t notanumber\n# c\n",
    )
    .unwrap();
    fs::write(d.join("en.tsv"), "\t5\n  apple \t 7 \n").unwrap();
    let out = d.join("out.bin");
    let st = bin()
        .args(["--zh"])
        .arg(d.join("zh.tsv"))
        .arg("--en")
        .arg(d.join("en.tsv"))
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(st.status.success());
    let dict = Dictionary::from_bytes(&fs::read(&out).unwrap()).unwrap();
    assert_eq!(dict.zh_len(), 1);
    assert_eq!(dict.en_len(), 1);
    let hits = dict.lookup_exact("ni hao");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].word, "你好");
    assert_eq!(hits[0].freq, 5.0);
}

#[test]
fn flag_without_value_and_missing_input_file_fail() {
    // A trailing flag with no value is rejected as unknown.
    assert_eq!(
        bin().args(["--zh"]).output().unwrap().status.code(),
        Some(1)
    );
    let d = tmp("missing");
    let st = bin()
        .arg("--zh")
        .arg(d.join("nope.tsv"))
        .arg("--out")
        .arg(d.join("o.bin"))
        .output()
        .unwrap();
    assert!(!st.status.success());
    assert!(!d.join("o.bin").exists());
}

#[test]
fn missing_optional_inputs_fail_without_output_and_out_dir_is_created() {
    let d = tmp("optional");
    let zh = d.join("zh.tsv");
    fs::write(&zh, "你好\tni hao\t10\n").unwrap();
    for flag in ["--bigram", "--en"] {
        let out = d.join("o.bin");
        let st = bin()
            .arg("--zh")
            .arg(&zh)
            .arg(flag)
            .arg(d.join("nope.tsv"))
            .arg("--out")
            .arg(&out)
            .output()
            .unwrap();
        assert!(!st.status.success(), "{flag} missing file must fail");
        assert!(!out.exists());
    }
    // Output parent directories are created on demand.
    let nested = d.join("a").join("b").join("o.bin");
    let st = bin()
        .arg("--zh")
        .arg(&zh)
        .arg("--out")
        .arg(&nested)
        .output()
        .unwrap();
    assert!(st.status.success());
    assert!(nested.exists());
}

#[test]
fn unreadable_inputs_exit_cleanly_without_panic() {
    let d = tmp("clean-exit");
    let st = bin()
        .arg("--zh")
        .arg(d.join("nope.tsv"))
        .arg("--out")
        .arg(d.join("o.bin"))
        .output()
        .unwrap();
    assert_eq!(st.status.code(), Some(1));
    let err = String::from_utf8_lossy(&st.stderr);
    assert!(err.contains("failed to read --zh file"), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}
