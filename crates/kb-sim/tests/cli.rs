use std::io::Write;
use std::process::{Command, Stdio};

fn run_with_stdin(args: &[&str], stdin_data: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_kb-sim"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn kb-sim");
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(stdin_data.as_bytes());
    }
    child.wait_with_output().expect("wait kb-sim")
}

#[test]
fn missing_eval_file_exits_with_error_instead_of_panicking() {
    let missing = std::env::temp_dir().join("kb-sim-missing-eval-does-not-exist.tsv");
    let _ = std::fs::remove_file(&missing);
    let out = Command::new(env!("CARGO_BIN_EXE_kb-sim"))
        .arg("--eval")
        .arg(&missing)
        .output()
        .expect("run kb-sim");
    assert!(!out.status.success(), "expected non-zero exit, got {out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stderr.contains("failed to read eval TSV"),
        "stderr={stderr:?} stdout={stdout:?}"
    );
    assert!(
        !stderr.contains("panicked") && !stdout.contains("panicked"),
        "should not panic: stderr={stderr:?} stdout={stdout:?}"
    );
}

#[test]
fn missing_dict_flag_warns_on_stderr() {
    let out = run_with_stdin(&[], ":quit\n");
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("warning: no dictionary loaded"),
        "stderr={stderr:?}"
    );
}

#[test]
fn failed_dict_path_warns_on_stderr_and_continues() {
    let missing = std::env::temp_dir().join("kb-sim-missing-dict-does-not-exist.bin");
    let _ = std::fs::remove_file(&missing);
    let out = run_with_stdin(&["--dict", missing.to_str().unwrap()], ":quit\n");
    assert!(
        out.status.success(),
        "should continue after a failed dict load: status={:?} stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("warning: failed to load dictionary"),
        "stderr={stderr:?}"
    );
    assert!(!stderr.contains("panicked"), "stderr={stderr:?}");
}

#[test]
fn help_does_not_warn_about_dictionary() {
    let out = Command::new(env!("CARGO_BIN_EXE_kb-sim"))
        .arg("--help")
        .output()
        .expect("run kb-sim --help");
    assert!(out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains("dictionary"),
        "help should not load or warn about a dictionary: stderr={stderr:?}"
    );
}
