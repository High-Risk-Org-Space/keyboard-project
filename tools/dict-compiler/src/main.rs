//! Compile tab-separated lexicons into a compact `KBDT` v1 dictionary (`--out`).
//!
//! Inputs: `--zh <word, pinyin, freq>`, optional `--bigram <prev, next, score>`
//! and `--en <word, freq>`. See `docs/DEVELOPMENT.md`.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use kb_core::Dictionary;

fn print_usage() {
    eprintln!(
        "Usage: dict-compiler --zh <zh.tsv> [--bigram <bigrams.tsv>] [--en <en.tsv>] --out <out.bin>"
    );
}

/// Read a lexicon file, exiting with status 1 and a readable message on failure.
fn read_input(path: &std::path::Path, flag: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("error: failed to read {flag} file {}: {e}", path.display());
        process::exit(1);
    })
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut zh_path: Option<PathBuf> = None;
    let mut bigram_path: Option<PathBuf> = None;
    let mut en_path: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--zh" if i + 1 < args.len() => {
                zh_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--bigram" if i + 1 < args.len() => {
                bigram_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--en" if i + 1 < args.len() => {
                en_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out" if i + 1 < args.len() => {
                out_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "-h" | "--help" => {
                print_usage();
                process::exit(0);
            }
            other => {
                eprintln!("Unknown argument: {other}");
                print_usage();
                process::exit(1);
            }
        }
    }

    let Some(zh_path) = zh_path else {
        eprintln!("Missing --zh");
        print_usage();
        process::exit(1);
    };
    let Some(out_path) = out_path else {
        eprintln!("Missing --out");
        print_usage();
        process::exit(1);
    };

    let mut dict = Dictionary::new();

    // Load ZH lexicon: word \t pinyin \t freq
    let zh_raw = read_input(&zh_path, "--zh");
    for line in zh_raw.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 2 {
            let word = parts[0].trim();
            let pinyin = parts[1].trim();
            let freq: f32 = parts
                .get(2)
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(5.0);
            dict.insert_zh(word, pinyin, freq);
        }
    }

    // Load Bigrams: prev \t next \t score
    if let Some(bg_path) = bigram_path {
        let bg_raw = read_input(&bg_path, "--bigram");
        for line in bg_raw.lines() {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 2 {
                let prev = parts[0].trim();
                let next = parts[1].trim();
                let score: f32 = parts
                    .get(2)
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(1.5);
                dict.insert_bigram(prev, next, score);
            }
        }
    }

    // Load EN lexicon: word \t freq
    if let Some(en_path) = en_path {
        let en_raw = read_input(&en_path, "--en");
        for line in en_raw.lines() {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split('\t').collect();
            if !parts[0].trim().is_empty() {
                let word = parts[0].trim();
                let freq: f32 = parts
                    .get(1)
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(5.0);
                dict.insert_en(word, freq);
            }
        }
    }

    dict.finalize();
    let bytes = dict.to_bytes();
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = fs::create_dir_all(parent) {
                eprintln!("error: failed to create {}: {e}", parent.display());
                process::exit(1);
            }
        }
    }
    if let Err(e) = fs::write(&out_path, &bytes) {
        eprintln!("error: failed to write {}: {e}", out_path.display());
        process::exit(1);
    }

    println!(
        "Compiled {} ({} bytes): {} ZH entries, {} bigrams, {} EN entries",
        out_path.display(),
        bytes.len(),
        dict.zh_len(),
        dict.bigram_len(),
        dict.en_len()
    );
}
