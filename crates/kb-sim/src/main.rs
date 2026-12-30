//! Interactive CLI / TUI simulator, latency benchmark, and eval harness for `kb-core`.
//!
//! Usage: `kb-sim [--dict <dict.bin>] [--raw] [--bench] [--eval <tsv>]`.
//! Without `--dict` the engine has an empty dictionary.

use std::env;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use kb_core::{
    EmojiCategory, Engine, EngineConfig, FuzzyConfig, InputMode, KeyCode, KeyEvent, PinyinScheme,
};
use kb_sim::{score_eval, toggle_fuzzy, Args};

const ACCENT: &str = "\x1b[38;2;153;174;187m"; // #99aebb signature accent
const ACCENT_BG: &str = "\x1b[48;2;153;174;187;30m";
const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

struct RawModeGuard {
    active: bool,
}

impl RawModeGuard {
    fn enter() -> Self {
        let ok = Command::new("stty")
            .args(["raw", "-echo"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        Self { active: ok }
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = Command::new("stty").arg("sane").status();
        }
    }
}

/// Try to read more bytes from stdin, waiting up to `timeout_ms`.
/// Used to finish a CSI arrow-key sequence without hanging on a bare ESC.
fn read_available(stdin: &mut impl std::io::Read, buf: &mut [u8], timeout_ms: i32) -> usize {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        #[repr(C)]
        struct PollFd {
            fd: i32,
            events: i16,
            revents: i16,
        }
        extern "C" {
            fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
        }
        const POLLIN: i16 = 0x0001;
        let fd = std::io::stdin().as_raw_fd();
        let mut fds = [PollFd {
            fd,
            events: POLLIN,
            revents: 0,
        }];
        let ready = unsafe { poll(fds.as_mut_ptr(), 1, timeout_ms) };
        if ready > 0 {
            return stdin.read(buf).unwrap_or(0);
        }
        0
    }
    #[cfg(not(unix))]
    {
        let _ = (stdin, buf, timeout_ms);
        0
    }
}

/// Decode one raw-TTY key from `bytes`.
///
/// Arrow keys arrive as CSI sequences (`ESC [ A/B/C/D`) and are mapped to
/// Up/Down/Right/Left. A lone ESC is Escape. Returns `(event, bytes_consumed)`.
fn decode_raw_event(bytes: &[u8]) -> Option<(KeyEvent, usize)> {
    let b = *bytes.first()?;
    match b {
        b'\r' | b'\n' => Some((KeyEvent::key_down(KeyCode::Enter), 1)),
        127 | 8 => Some((KeyEvent::key_down(KeyCode::Backspace), 1)),
        27 => {
            if bytes.len() >= 3 && bytes[1] == b'[' {
                let code = match bytes[2] {
                    b'A' => KeyCode::Up,
                    b'B' => KeyCode::Down,
                    b'C' => KeyCode::Right,
                    b'D' => KeyCode::Left,
                    _ => return Some((KeyEvent::key_down(KeyCode::Escape), 1)),
                };
                return Some((KeyEvent::key_down(code), 3));
            }
            Some((KeyEvent::key_down(KeyCode::Escape), 1))
        }
        b' ' => Some((KeyEvent::key_down(KeyCode::Space), 1)),
        b'0'..=b'9' => Some((KeyEvent::key_down(KeyCode::Digit(b - b'0')), 1)),
        _ => Some((KeyEvent::char(b as char), 1)),
    }
}

/// Known `:` commands, including prefix forms. Anything else starting with `:`
/// is unknown and must not be sent to the engine as typed input.
fn is_known_colon_command(trimmed: &str) -> bool {
    matches!(
        trimmed,
        ":quit"
            | ":q"
            | ":help"
            | ":mode"
            | ":sens"
            | ":raw"
            | ":next"
            | ":prev"
            | ":bench"
            | ":snippets"
            | ":stats" | ":stats-summary"
            | ":emoji"
    ) || trimmed.starts_with(":snippet ")
        || trimmed.starts_with(":scrub ")
        || trimmed.starts_with(":fuzzy ")
        || trimmed.starts_with(":scheme ")
        || trimmed.starts_with(":emoji ")
}

fn print_help() {
    println!(
        "{BOLD}{ACCENT}kb-sim{RESET} — Bilingual EN/ZH IME Simulator & Latency Benchmark\n\
         Commands (in line mode, or press keys directly in --raw mode):\n  \
           :mode            Toggle ZH / EN mode\n  \
           :fuzzy <flag>    Toggle fuzzy flag (zh_z, ch_c, sh_s, n_l, f_h, r_l, in_ing, en_eng, an_ang, ian_iang, uan_uang, all, none)\n  \
           :scheme <name>   Typing scheme: quanpin (default), microsoft, xiaohe, natural (Double Pinyin)\n  \
           :emoji [query]   Search emoji/symbol/kaomoji catalog\n  \
           :snippet add <trigger|-> <text>  Add explicit snippet/custom phrase\n  \
           :snippet rm <id> Remove snippet\n  \
           :snippets        List explicit snippets (clipboard is never recorded)\n  \
           :stats           Show local daily aggregate counters as JSON\n  \
           :stats-summary   Show aggregated today/7d/30d counters as JSON\n  \
           :scrub <text>    Classify/redact sensitive content\n  \
           :sens            Toggle sensitive-field mode\n  \
           :next / :prev    Page candidates\n  \
           :raw             Commit raw ASCII buffer\n  \
           :bench           Run keystroke latency benchmark\n  \
           :quit            Exit"
    );
}

fn render_output(out: &kb_core::EngineOutput, committed_line: &str, sensitive: bool) {
    let mode_tag = match out.mode {
        InputMode::Zh => format!("{ACCENT_BG} ZH {RESET}"),
        InputMode::En => format!("{DIM}[EN]{RESET}"),
    };
    let sens_tag = if sensitive { " [SENSITIVE]" } else { "" };
    print!("\r\n{mode_tag}{sens_tag} Committed: {BOLD}{committed_line}{RESET}\r\n");
    if !out.preedit.is_empty() || !out.raw_input.is_empty() {
        print!(
            "  Preedit: {ACCENT}{}{RESET}  (raw: {})\r\n",
            out.preedit, out.raw_input
        );
    }
    if !out.candidates.is_empty() {
        print!("  Candidates (p.{}): ", out.page + 1);
        for (i, c) in out.candidates.iter().enumerate() {
            let num = i + 1;
            if i == out.highlighted_index {
                print!("{ACCENT_BG} {num}.{} {RESET} ", c.text);
            } else {
                print!("{num}.{} ", c.text);
            }
            if !c.reading.is_empty() {
                print!("{DIM}({}){RESET} ", c.reading);
            }
        }
        print!("\r\n");
    }
    let _ = io::stdout().flush();
}

fn warn_dictionary(dict_path: Option<&PathBuf>, err: Option<&kb_core::CoreError>) {
    match (dict_path, err) {
        (None, _) => eprintln!(
            "warning: no dictionary loaded (pass --dict <path>); Chinese candidates will be unavailable"
        ),
        (Some(path), Some(err)) => eprintln!(
            "warning: failed to load dictionary {}: {err}; continuing without a dictionary",
            path.display()
        ),
        (Some(path), None) => eprintln!(
            "warning: failed to load dictionary {}; continuing without a dictionary",
            path.display()
        ),
    }
}

fn new_engine(dict_path: Option<PathBuf>) -> Engine {
    if dict_path.is_none() {
        warn_dictionary(None, None);
    }
    let mut cfg = EngineConfig {
        dict_path: dict_path.clone(),
        ..EngineConfig::default()
    };
    // Aggregate-eval tuning experiments: KB_TUNE_WORD_LEN_BONUS,
    // KB_TUNE_BIGRAM_SCALE, KB_TUNE_PARTICLE_BONUS,
    // KB_TUNE_VARIANT_PENALTY (f64 each).
    for (name, slot) in [
        ("KB_TUNE_WORD_LEN_BONUS", &mut cfg.tuning.word_len_bonus),
        ("KB_TUNE_BIGRAM_SCALE", &mut cfg.tuning.bigram_scale),
        ("KB_TUNE_PARTICLE_BONUS", &mut cfg.tuning.particle_bonus),
        ("KB_TUNE_VARIANT_PENALTY", &mut cfg.tuning.variant_penalty),
    ] {
        if let Ok(v) = std::env::var(name) {
            if let Ok(parsed) = v.parse::<f64>() {
                *slot = parsed;
            }
        }
    }
    match Engine::new(cfg) {
        Ok(engine) => engine,
        Err(err) => {
            warn_dictionary(dict_path.as_ref(), Some(&err));
            Engine::with_dictionary(EngineConfig::default(), kb_core::Dictionary::new())
        }
    }
}

fn run_benchmark(dict_path: Option<PathBuf>) {
    let mut engine = new_engine(dict_path);

    let sequences = [
        "nihao",
        "zhongguo",
        "zg",
        "vscode",
        "womenzaiceshi",
        "shijie",
        "diannao",
        "chengxuyuan",
    ];

    let mut samples_us: Vec<f64> = Vec::with_capacity(2000);

    // Warmup
    for _ in 0..5 {
        for seq in &sequences {
            for ch in seq.chars() {
                let _ = engine.process_key(KeyEvent::char(ch));
            }
            let _ = engine.process_key(KeyEvent::key_down(KeyCode::Space));
        }
    }

    // Measure
    for _ in 0..50 {
        for seq in &sequences {
            for ch in seq.chars() {
                let t0 = Instant::now();
                let _ = engine.process_key(KeyEvent::char(ch));
                samples_us.push(t0.elapsed().as_secs_f64() * 1_000_000.0);
            }
            let t0 = Instant::now();
            let _ = engine.process_key(KeyEvent::key_down(KeyCode::Space));
            samples_us.push(t0.elapsed().as_secs_f64() * 1_000_000.0);
        }
    }

    samples_us.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = samples_us.len();
    let p50 = samples_us[n / 2];
    let p95 = samples_us[(n * 95) / 100];
    let p99 = samples_us[(n * 99) / 100];
    let max = samples_us[n - 1];
    let avg = samples_us.iter().sum::<f64>() / n as f64;

    println!("{BOLD}{ACCENT}=== kb-sim Latency Benchmark ({n} keystrokes) ==={RESET}");
    println!("  avg : {avg:7.2} us");
    println!("  p50 : {p50:7.2} us");
    println!("  p95 : {p95:7.2} us");
    println!("  p99 : {p99:7.2} us");
    println!("  max : {max:7.2} us");

    // Smoke-check core features
    engine.reset_composition();
    engine.set_mode(InputMode::Zh);
    for ch in "zg".chars() {
        let _ = engine.process_key(KeyEvent::char(ch));
    }
    let jianpin_out = engine.process_key(KeyEvent::key_down(KeyCode::Space));
    println!(
        "  Jianpin 'zg' + Space -> {:?}",
        jianpin_out.commit.as_deref().unwrap_or("")
    );

    let emojis = engine.search_emoji("smile", None);
    println!("  Emoji search 'smile' -> {} hits", emojis.len());

    let snippet = engine.snippet_add(Some("test"), "Test", "test snippet");
    println!(
        "  Snippet add -> {:?}, count={}",
        snippet,
        engine.snippet_list().len()
    );
}

fn run_eval(dict_path: Option<PathBuf>, eval_path: PathBuf) {
    let content = match std::fs::read_to_string(&eval_path) {
        Ok(s) => s,
        Err(err) => {
            eprintln!(
                "error: failed to read eval TSV {}: {err}",
                eval_path.display()
            );
            std::process::exit(1);
        }
    };
    let mut engine = new_engine(dict_path);

    let start = Instant::now();
    let r = score_eval(&mut engine, &content);
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("Eval complete in {elapsed_ms:.1} ms ({} cases):", r.total());
    if r.clean_total > 0 {
        println!(
            "  clean_long: top1={}/{} ({:.1}%), top5={}/{} ({:.1}%)",
            r.clean_top1,
            r.clean_total,
            r.clean_top1 as f64 * 100.0 / r.clean_total as f64,
            r.clean_top5,
            r.clean_total,
            r.clean_top5 as f64 * 100.0 / r.clean_total as f64
        );
    }
    if r.fuzzy_total > 0 {
        println!(
            "  fuzzy_long: top1={}/{} ({:.1}%), top5={}/{} ({:.1}%)",
            r.fuzzy_top1,
            r.fuzzy_total,
            r.fuzzy_top1 as f64 * 100.0 / r.fuzzy_total as f64,
            r.fuzzy_top5,
            r.fuzzy_total,
            r.fuzzy_top5 as f64 * 100.0 / r.fuzzy_total as f64
        );
    }
    if r.by_kind.len() > 2 {
        for (kind, (total, t1, t5)) in &r.by_kind {
            println!(
                "  {kind}: top1={t1}/{total} ({:.1}%), top5={t5}/{total} ({:.1}%)",
                *t1 as f64 * 100.0 / *total as f64,
                *t5 as f64 * 100.0 / *total as f64
            );
        }
    }
    if !r.misses.is_empty() {
        println!("  Sample misses:");
        for (k, py, exp, got) in r.misses.iter().take(15) {
            println!("    [{k}] {py} -> expected '{exp}', got '{got}'");
        }
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let Args {
        dict_path,
        eval_path,
        bench,
        raw_tty,
        help,
    } = Args::parse(&args);
    if help {
        print_help();
        return;
    }

    if let Some(ep) = eval_path {
        run_eval(dict_path, ep);
        return;
    }

    if bench {
        run_benchmark(dict_path);
        return;
    }

    let mut engine = new_engine(dict_path.clone());
    let mut committed = String::new();
    let mut fuzzy = FuzzyConfig::none();
    engine.set_current_day(0);

    print_help();

    if raw_tty {
        use std::io::Read;
        let _guard = RawModeGuard::enter();
        println!("\r\n{ACCENT}Raw keystroke mode active. Press Ctrl+C or Ctrl+D to exit.{RESET}");
        let mut stdin = io::stdin();
        let mut pending = Vec::new();
        let mut buf = [0u8; 16];
        loop {
            if pending.is_empty() {
                let n = stdin.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                pending.extend_from_slice(&buf[..n]);
            }
            if pending[0] == 3 || pending[0] == 4 {
                break;
            }
            // If we only have the start of a CSI sequence, wait briefly for the rest
            // so a bare Escape still returns immediately.
            if pending[0] == 27 && pending.len() < 3 {
                let n = read_available(&mut stdin, &mut buf, 25);
                if n > 0 {
                    pending.extend_from_slice(&buf[..n]);
                }
            }
            let Some((ev, used)) = decode_raw_event(&pending) else {
                break;
            };
            pending.drain(..used);
            let out = engine.process_key(ev);
            if let Some(ref c) = out.commit {
                committed.push_str(c);
            }
            render_output(&out, &committed, engine.is_sensitive_field());
        }
        return;
    }

    let stdin = io::stdin();
    loop {
        print!("{ACCENT}kb>{RESET} ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed == ":quit" || trimmed == ":q" {
            break;
        } else if trimmed == ":help" {
            print_help();
        } else if trimmed == ":mode" {
            let m = engine.toggle_mode();
            println!("Mode -> {m:?}");
        } else if trimmed == ":sens" {
            let next = !engine.is_sensitive_field();
            engine.set_sensitive_field(next);
            println!("Sensitive field -> {next}");
        } else if trimmed == ":raw" {
            let out = engine.commit_raw();
            if let Some(ref c) = out.commit {
                committed.push_str(c);
            }
            render_output(&out, &committed, engine.is_sensitive_field());
        } else if trimmed == ":next" {
            let out = engine.next_page();
            render_output(&out, &committed, engine.is_sensitive_field());
        } else if trimmed == ":prev" {
            let out = engine.prev_page();
            render_output(&out, &committed, engine.is_sensitive_field());
        } else if trimmed == ":bench" {
            run_benchmark(dict_path.clone());
        } else if trimmed == ":snippets" {
            for item in engine.snippet_list() {
                println!(
                    "  [{}] trigger={} label={} text={} (pinned={})",
                    item.id,
                    item.trigger.as_deref().unwrap_or("-"),
                    item.label,
                    item.text,
                    item.pinned
                );
            }
        } else if trimmed == ":stats" {
            println!("{}", engine.stats_snapshot_json());
        } else if trimmed == ":stats-summary" {
            println!("{}", engine.stats_summary_json());
        } else if let Some(rest) = trimmed.strip_prefix(":scrub ") {
            let kinds = kb_core::scrub::classify(rest);
            println!("kinds={:?} redacted={}", kinds.names(), kb_core::scrub::redact(rest));
        } else if let Some(rest) = trimmed.strip_prefix(":snippet ") {
            if let Some(add) = rest.strip_prefix("add ") {
                let mut parts = add.splitn(2, ' ');
                let trigger = parts.next().unwrap_or("-");
                let text = parts.next().unwrap_or("");
                let trigger = if trigger == "-" { None } else { Some(trigger) };
                match engine.snippet_add(trigger, "", text) {
                    Ok(id) => println!("Snippet added -> {id}"),
                    Err(e) => println!("Snippet refused -> {e}"),
                }
            } else if let Some(rm) = rest.strip_prefix("rm ") {
                match rm.trim().parse::<u64>() {
                    Ok(id) => println!("Snippet remove -> {:?}", engine.snippet_remove(id)),
                    Err(_) => println!("Usage: :snippet rm <id>"),
                }
            } else {
                println!("Usage: :snippet add <trigger|-> <text> | :snippet rm <id>");
            }
        } else if let Some(rest) = trimmed.strip_prefix(":fuzzy ") {
            if toggle_fuzzy(&mut fuzzy, rest.trim()) {
                engine.set_fuzzy_config(fuzzy);
                println!("Fuzzy updated.");
            } else {
                println!("Unknown fuzzy flag: {rest}");
            }
        } else if let Some(rest) = trimmed.strip_prefix(":scheme ") {
            match PinyinScheme::from_name(rest) {
                Some(scheme) if scheme == engine.pinyin_scheme() => {
                    println!("Scheme already {}.", scheme.name());
                }
                Some(scheme) => {
                    engine.set_pinyin_scheme(scheme);
                    println!("Scheme set to {} (composition cleared).", scheme.name());
                }
                None => println!("Unknown scheme: {rest} (quanpin, microsoft, xiaohe, natural)"),
            }
        } else if trimmed == ":emoji" || trimmed.starts_with(":emoji ") {
            let q = trimmed.strip_prefix(":emoji").unwrap_or("").trim();
            let hits = if q.is_empty() {
                engine.all_emoji(None).to_vec()
            } else {
                engine.search_emoji(q, None)
            };
            for e in hits.iter().take(20) {
                let cat = match e.category {
                    EmojiCategory::Emoji => "emoji",
                    EmojiCategory::Symbol => "symbol",
                    EmojiCategory::Kaomoji => "kaomoji",
                };
                println!("  {}  {} [{}]", e.value, e.label, cat);
            }
        } else if trimmed.starts_with(':') {
            // Known commands are matched above; leftover ":" lines are rejected.
            debug_assert!(!is_known_colon_command(trimmed));
            eprintln!("Unknown command: {trimmed}");
        } else {
            let mut last_out = None;
            for ch in trimmed.chars() {
                let ev = if ch == ' ' {
                    KeyEvent::key_down(KeyCode::Space)
                } else if ch.is_ascii_digit() {
                    KeyEvent::key_down(KeyCode::Digit((ch as u8) - b'0'))
                } else {
                    KeyEvent::char(ch)
                };
                let out = engine.process_key(ev);
                if let Some(ref c) = out.commit {
                    committed.push_str(c);
                }
                last_out = Some(out);
            }
            if let Some(out) = last_out {
                render_output(&out, &committed, engine.is_sensitive_field());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_raw_event_maps_arrow_keys_and_leaves_other_bytes() {
        let cases: [(&[u8], KeyCode, usize); 4] = [
            (b"\x1b[A", KeyCode::Up, 3),
            (b"\x1b[B", KeyCode::Down, 3),
            (b"\x1b[C", KeyCode::Right, 3),
            (b"\x1b[D", KeyCode::Left, 3),
        ];
        for (bytes, code, used) in cases {
            let (ev, n) = decode_raw_event(bytes).unwrap();
            assert_eq!(ev.code, code, "seq={bytes:?}");
            assert_eq!(n, used);
            assert!(ev.is_key_down);
        }
        // A bare ESC is Escape, and an unknown CSI is not swallowed as a letter.
        let (ev, n) = decode_raw_event(b"\x1b").unwrap();
        assert_eq!(ev.code, KeyCode::Escape);
        assert_eq!(n, 1);
        let (ev, n) = decode_raw_event(b"\x1b[Z").unwrap();
        assert_eq!(ev.code, KeyCode::Escape);
        assert_eq!(n, 1);
        let (ev, n) = decode_raw_event(b"a").unwrap();
        assert_eq!(ev.code, KeyCode::Char('a'));
        assert_eq!(n, 1);
    }

    #[test]
    fn unknown_colon_commands_are_not_known() {
        assert!(!is_known_colon_command(":foo"));
        assert!(!is_known_colon_command(":"));
        assert!(!is_known_colon_command(":quitters"));
        assert!(is_known_colon_command(":quit"));
        assert!(is_known_colon_command(":q"));
        assert!(!is_known_colon_command(":clip hello"));
        assert!(is_known_colon_command(":snippet add dz text"));
        assert!(is_known_colon_command(":snippets"));
        assert!(is_known_colon_command(":stats"));
        assert!(is_known_colon_command(":scrub hello"));
        assert!(is_known_colon_command(":fuzzy zh_z"));
        assert!(is_known_colon_command(":scheme xiaohe"));
        assert!(is_known_colon_command(":emoji"));
        assert!(is_known_colon_command(":emoji smile"));
        assert!(is_known_colon_command(":help"));
        assert!(is_known_colon_command(":mode"));
    }

    #[test]
    fn decode_raw_event_handles_control_digit_and_empty_input() {
        assert!(decode_raw_event(b"").is_none());
        for (bytes, code) in [
            (&b"\r"[..], KeyCode::Enter),
            (&b"\n"[..], KeyCode::Enter),
            (&b"\x7f"[..], KeyCode::Backspace),
            (&b"\x08"[..], KeyCode::Backspace),
            (&b" "[..], KeyCode::Space),
            (&b"7"[..], KeyCode::Digit(7)),
            (&b"0"[..], KeyCode::Digit(0)),
        ] {
            let (ev, n) = decode_raw_event(bytes).unwrap();
            assert_eq!(ev.code, code, "{bytes:?}");
            assert_eq!(n, 1);
        }
        // Only the first event is consumed from a longer buffer.
        let (ev, n) = decode_raw_event(b"ab").unwrap();
        assert_eq!((ev.code, n), (KeyCode::Char('a'), 1));
        // A truncated CSI prefix is just Escape.
        let (ev, n) = decode_raw_event(b"\x1b[").unwrap();
        assert_eq!((ev.code, n), (KeyCode::Escape, 1));
    }
}
