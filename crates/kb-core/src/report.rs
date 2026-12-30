//! Incident report bundle builder (user-initiated and automatic).
//!
//! Builds one bundle in the incident-inbox schema (schema_version 1) for a
//! report the user explicitly sends from a host's report UI, or for an
//! automatic crash/unexpected-state report (user decision 2026-12-14).
//! Automatic reports carry only tap *types* (letter/digit/space/
//! mode-switch/...), never typed text, candidate text or app names. This crate
//! performs no network I/O: the host owns the endpoint, route and client
//! key (entered by the user after install, never baked into builds — the
//! repository and its artifacts are public) and does the HTTPS POST.
//!
//! Everything textual is scrubbed here (`scrub::redact`) and literal
//! secrets the host passes in (client key, endpoint, route) are redacted
//! verbatim, so a user pasting their own key into the note cannot leak it.
//! No typed text, clipboard content, learning data or app names are ever
//! included; optional state is aggregate counters only.

use crate::scrub;
use crate::stats::StatsStore;

/// Inputs for one user-initiated report. All strings are treated as
/// untrusted and scrubbed before they reach the bundle.
pub struct UserReport<'a> {
    /// Short app id, e.g. `kb-ime-android`.
    pub app: &'a str,
    /// Release version (dev versions are dropped by the inbox).
    pub app_version: &'a str,
    /// Anonymized host label, e.g. `android` / `windows` — never a
    /// personal device name.
    pub host_label: &'a str,
    /// RFC 3339 timestamp supplied by the host.
    pub timestamp: &'a str,
    /// Platform label for the config map, e.g. `android-arm64`.
    pub platform: &'a str,
    /// Free text from the user describing the problem.
    pub note: &'a str,
    /// Include aggregate-counter summary in `state`.
    pub include_stats: bool,
    /// Literal values to redact wherever they appear (client key,
    /// endpoint, route). Empty strings are ignored.
    pub secrets: &'a [&'a str],
    /// Inbox trigger: `user:button` or `auto:exception`.
    pub trigger: &'a str,
    /// Error/state type name (never content), e.g. `UserReport` or
    /// the exception class simple name.
    pub error_name: &'a str,
    /// Normalized stack frames (class.method only). Empty for user
    /// reports, which get a note-hash frame for fingerprinting.
    pub stack_frames: &'a [&'a str],
}

fn clean(text: &str, secrets: &[&str], max_chars: usize) -> String {
    let mut out = scrub::redact(text);
    for secret in secrets {
        if !secret.is_empty() {
            out = out.replace(secret, "[REDACTED]");
        }
    }
    out.chars().take(max_chars).collect()
}

fn json_escape(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
}

fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    json_escape(&mut out, s);
    out.push('"');
    out
}

/// FNV-1a 64-bit, hex. Only used to give distinct user reports distinct
/// fingerprints (identical text still de-duplicates); not a security hash.
fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn stats_state(stats: &StatsStore) -> String {
    let mut parts = Vec::new();
    for (label, days) in [("stats_today", 1), ("stats_last7", 7), ("stats_last30", 30)] {
        let (w, _) = stats.summary_window(days);
        let ranked: u64 = w.rank_buckets.iter().sum();
        let top1 = if ranked == 0 {
            "-".to_string()
        } else {
            format!("{:.1}%", w.rank_buckets[0] as f64 * 100.0 / ranked as f64)
        };
        let commits = w.commits_zh + w.commits_en;
        let corrections = if commits == 0 {
            "-".to_string()
        } else {
            format!(
                "{:.1}",
                (w.backspaces_in_composition + w.external_backspaces) as f64 * 100.0
                    / commits as f64
            )
        };
        parts.push(format!(
            "{}:{}",
            quoted(label),
            quoted(&format!(
                "zh={} en={} top1={} corrections_per100={} raw={} cancelled={}/{} paging={}",
                w.commits_zh,
                w.commits_en,
                top1,
                corrections,
                w.raw_commits,
                w.compositions_cancelled,
                w.compositions_started,
                w.paging_events
            ))
        ));
    }
    parts.join(",")
}

/// Build the incident bundle JSON for a user-initiated report.
///
/// The result fits the inbox's 8192-byte cap by construction (note and
/// message are truncated well below it). `config_extra` is a pre-rendered
/// flat-map fragment from the engine (mode/flags), already trusted.
pub fn build_user_report_json(
    report: &UserReport<'_>,
    stats: &StatsStore,
    config_extra: &str,
) -> String {
    let note = clean(report.note, report.secrets, 1000);
    let message: String = note
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(200)
        .collect();
    // Distinct notes get distinct fingerprints; resending the same text
    // de-duplicates server-side instead of opening a second issue.
    // Automatic reports fingerprint on their real stack frames.
    let stack_json = if report.stack_frames.is_empty() {
        quoted(&format!("kb-ime:user_report_{}", &fnv1a_hex(&note)[..12]))
    } else {
        report
            .stack_frames
            .iter()
            .take(30)
            .map(|f| quoted(&clean(f, report.secrets, 200)))
            .collect::<Vec<_>>()
            .join(",")
    };
    let state = if report.include_stats {
        stats_state(stats)
    } else {
        String::new()
    };
    format!(
        "{{\"schema_version\":1,\"app\":{},\"app_version\":{},\"host\":{},\
         \"timestamp\":{},\"trigger\":{},\"error_name\":{},\
         \"message\":{},\"stack\":[{}],\
         \"log_tail\":[\"tap types only; no typed text collected\"],\
         \"config\":{{\"platform\":{}{}}},\"state\":{{{}}},\"user_note\":{}}}",
        quoted(&clean(report.app, report.secrets, 64)),
        quoted(&clean(report.app_version, report.secrets, 64)),
        quoted(&clean(report.host_label, report.secrets, 128)),
        quoted(&clean(report.timestamp, report.secrets, 64)),
        quoted(&clean(report.trigger, report.secrets, 32)),
        quoted(&clean(report.error_name, report.secrets, 128)),
        quoted(&message),
        stack_json,
        quoted(&clean(report.platform, report.secrets, 64)),
        if config_extra.is_empty() {
            String::new()
        } else {
            format!(",{config_extra}")
        },
        state,
        quoted(&note),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CandidateSource, PinyinScheme};

    fn report<'a>(note: &'a str, secrets: &'a [&'a str]) -> UserReport<'a> {
        UserReport {
            app: "kb-ime-android",
            app_version: "0.1.0",
            host_label: "android",
            timestamp: "2026-12-13T15:00:00Z",
            platform: "android-arm64",
            note,
            include_stats: true,
            secrets,
            trigger: "user:button",
            error_name: "UserReport",
            stack_frames: &[],
        }
    }

    #[test]
    fn bundle_shape_and_scrubbing() {
        let mut stats = StatsStore::new();
        stats.set_current_day(20_000);
        stats.note_zh_commit(
            PinyinScheme::Quanpin,
            Some(CandidateSource::Dictionary),
            Some(0),
            5,
            2,
            false,
        );
        let key = "deadbeefcafe1234567890abcdef";
        let json = build_user_report_json(
            &report(&format!("candidate wrong, my key is {key} ok"), &[key]),
            &stats,
            "\"mode\":\"zh\"",
        );
        assert!(json.contains("\"schema_version\":1"), "{json}");
        assert!(json.contains("\"trigger\":\"user:button\""));
        assert!(json.contains("\"error_name\":\"UserReport\""));
        assert!(json.contains("stats_today"));
        assert!(json.contains("top1=100.0%"));
        assert!(!json.contains(key), "client key leaked: {json}");
        assert!(json.len() <= 8192);
    }

    #[test]
    fn auto_report_bundle_tap_types_and_stack() {
        let stats = StatsStore::new();
        let mut r = report("auto state=NullPointerException taps=letter,space,mode-switch-en", &[]);
        r.trigger = "auto:exception";
        r.error_name = "NullPointerException";
        r.include_stats = false;
        r.stack_frames = &["KbInputMethodService.handleSpace", "KbInputMethodService.safe"];
        let json = build_user_report_json(&r, &stats, "\"mode\":\"en\"");
        assert!(json.contains("\"trigger\":\"auto:exception\""), "{json}");
        assert!(json.contains("\"error_name\":\"NullPointerException\""));
        assert!(json.contains("KbInputMethodService.handleSpace"));
        assert!(json.contains("taps=letter,space,mode-switch-en"));
        assert!(json.len() <= 8192);
    }

    #[test]
    fn distinct_notes_distinct_frames_same_note_same_frame() {
        let stats = StatsStore::new();
        let a = build_user_report_json(&report("bug one", &[]), &stats, "");
        let b = build_user_report_json(&report("bug two", &[]), &stats, "");
        let a2 = build_user_report_json(&report("bug one", &[]), &stats, "");
        let frame = |j: &str| {
            j.split("user_report_").nth(1).unwrap()[..12].to_string()
        };
        assert_ne!(frame(&a), frame(&b));
        assert_eq!(frame(&a), frame(&a2));
    }

    #[test]
    fn long_note_truncated_to_cap() {
        let stats = StatsStore::new();
        let note = "x".repeat(50_000);
        let json = build_user_report_json(&report(&note, &[]), &stats, "");
        assert!(json.len() <= 8192, "{}", json.len());
    }
}
