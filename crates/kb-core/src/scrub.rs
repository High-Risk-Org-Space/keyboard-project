//! Hand-written sensitive-content scanners (no regex, no dependencies).
//!
//! Used to gate user learning, explicit snippets, and any diagnostic text
//! before it is stored or leaves the engine. Clipboard content is never
//! recorded by this project at all; this module is defence in depth for the
//! data classes that *are* stored (learned words, snippets) and for text a
//! host may want to check before putting it in an incident report.
//!
//! Deliberate non-goals / tuning decisions:
//! - A bare 40-hex git SHA (or 64-hex SHA-256) is **not** sensitive on its
//!   own: it identifies public content, and blocking it would break learning
//!   of commit references. It is only flagged with credential context
//!   (assignment, Bearer, token-bearing URL, known prefix).
//! - Ordinary English/Chinese prose, code identifiers (`snake_case`,
//!   `CamelCase`), file paths, and UUIDs are not flagged.
//! - A bare digit run is only an OTP with nearby context words
//!   (`code`, `otp`, 验证码, ...); a bare 13-19 digit run must pass Luhn to
//!   count as a payment card.

/// Bitflags of sensitive-content kinds found by [`classify`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct SensitiveKinds(pub u32);

impl SensitiveKinds {
    /// PEM / OpenSSH private key material.
    pub const PRIVATE_KEY: Self = Self(1 << 0);
    /// Known credential token prefix (GitHub, AWS, Google, Slack, OpenAI...).
    pub const CREDENTIAL_TOKEN: Self = Self(1 << 1);
    /// JSON Web Token (three base64url segments, header starts `eyJ`).
    pub const JWT: Self = Self(1 << 2);
    /// `Bearer <token>` authorization value.
    pub const BEARER_TOKEN: Self = Self(1 << 3);
    /// `api_key = ...` / `password: ...` / 密码是... style assignment.
    pub const SECRET_ASSIGNMENT: Self = Self(1 << 4);
    /// URL with userinfo or a secret-bearing query parameter.
    pub const TOKEN_URL: Self = Self(1 << 5);
    /// Payment card number (13-19 digits, Luhn-valid).
    pub const PAYMENT_CARD: Self = Self(1 << 6);
    /// One-time code with nearby context words.
    pub const OTP: Self = Self(1 << 7);
    /// Long high-entropy token with mixed character classes.
    pub const HIGH_ENTROPY: Self = Self(1 << 8);
    /// Mainland China mobile number.
    pub const CN_MOBILE: Self = Self(1 << 9);
    /// Mainland China resident ID (18 chars, checksum-valid).
    pub const CN_ID: Self = Self(1 << 10);

    const ALL: [(Self, &'static str); 11] = [
        (Self::PRIVATE_KEY, "private_key"),
        (Self::CREDENTIAL_TOKEN, "credential_token"),
        (Self::JWT, "jwt"),
        (Self::BEARER_TOKEN, "bearer_token"),
        (Self::SECRET_ASSIGNMENT, "secret_assignment"),
        (Self::TOKEN_URL, "token_url"),
        (Self::PAYMENT_CARD, "payment_card"),
        (Self::OTP, "otp"),
        (Self::HIGH_ENTROPY, "high_entropy"),
        (Self::CN_MOBILE, "cn_mobile"),
        (Self::CN_ID, "cn_id"),
    ];

    /// Raw bitmask (stable; used by the C ABI `kb_scrub_classify`).
    pub fn bits(self) -> u32 {
        self.0
    }

    /// True when no sensitive kind was found.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// True when `kind` is present.
    pub fn contains(self, kind: Self) -> bool {
        self.0 & kind.0 == kind.0
    }

    /// Stable names of the kinds present, in bit order.
    pub fn names(self) -> Vec<&'static str> {
        Self::ALL
            .iter()
            .filter(|(k, _)| self.contains(*k))
            .map(|(_, n)| *n)
            .collect()
    }
}

impl std::ops::BitOr for SensitiveKinds {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for SensitiveKinds {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

#[derive(Debug, Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
    kind: SensitiveKinds,
}

/// Classify `text`; returns every sensitive kind found.
pub fn classify(text: &str) -> SensitiveKinds {
    scan(text).iter().fold(SensitiveKinds::default(), |a, s| a | s.kind)
}

/// True when `text` contains anything [`classify`] flags.
pub fn contains_sensitive(text: &str) -> bool {
    !classify(text).is_empty()
}

/// Replace every sensitive span with `[REDACTED]`. Idempotent:
/// `redact(redact(x)) == redact(x)`.
pub fn redact(text: &str) -> String {
    let mut spans = scan(text);
    if spans.is_empty() {
        return text.to_string();
    }
    spans.sort_by_key(|s| (s.start, s.end));
    // Merge overlapping spans.
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for s in spans {
        if let Some(last) = merged.last_mut() {
            if s.start <= last.1 {
                last.1 = last.1.max(s.end);
                continue;
            }
        }
        merged.push((s.start, s.end));
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for (start, end) in merged {
        if start > pos {
            out.push_str(&text[pos..start]);
        }
        out.push_str("[REDACTED]");
        pos = end;
    }
    if pos < text.len() {
        out.push_str(&text[pos..]);
    }
    out
}

fn scan(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    scan_private_keys(text, &mut spans);
    scan_credential_prefixes(text, &mut spans);
    scan_jwt(text, &mut spans);
    scan_bearer(text, &mut spans);
    scan_assignments(text, &mut spans);
    scan_urls(text, &mut spans);
    scan_digit_runs(text, &mut spans);
    scan_otp_context(text, &mut spans);
    scan_high_entropy(text, &mut spans);
    spans.retain(|s| s.start < s.end && s.end <= text.len());
    spans
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'+' | b'=' | b'~')
}

/// Byte range of the token starting at `start` (token chars only).
fn token_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len() && is_token_char(bytes[i]) {
        i += 1;
    }
    // Trailing sentence punctuation is not part of the token.
    while i > start && matches!(bytes[i - 1], b'.' | b'-') {
        i -= 1;
    }
    i
}

fn boundary_before(bytes: &[u8], i: usize) -> bool {
    i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_'
}

fn scan_private_keys(text: &str, spans: &mut Vec<Span>) {
    let upper = text.to_ascii_uppercase();
    let mut from = 0;
    while let Some(rel) = upper[from..].find("-----BEGIN") {
        let start = from + rel;
        let header_end = upper[start + 5..]
            .find("-----")
            .map(|e| start + 5 + e + 5)
            .unwrap_or(text.len());
        let header = &upper[start..header_end.min(upper.len())];
        if header.contains("PRIVATE KEY") {
            // Span through the END line when present, else to end of text:
            // key bodies are base64 lines that must not survive redaction.
            let end = upper[header_end..]
                .find("-----END")
                .and_then(|e| {
                    let e = header_end + e;
                    upper[e + 5..].find("-----").map(|c| e + 5 + c + 5)
                })
                .unwrap_or(text.len());
            spans.push(Span { start, end, kind: SensitiveKinds::PRIVATE_KEY });
            from = end;
        } else {
            from = header_end;
        }
        if from >= text.len() {
            break;
        }
    }
    // PuTTY / OpenSSH one-line markers without PEM armour.
    for marker in ["openssh-key-v1", "PuTTY-User-Key-File"] {
        if let Some(i) = text.find(marker) {
            spans.push(Span {
                start: i,
                end: token_end(text.as_bytes(), i).max(i + marker.len()),
                kind: SensitiveKinds::PRIVATE_KEY,
            });
        }
    }
}

fn scan_credential_prefixes(text: &str, spans: &mut Vec<Span>) {
    let bytes = text.as_bytes();
    // (prefix, minimum total token length)
    const PREFIXES: &[(&str, usize)] = &[
        ("github_pat_", 30),
        ("ghp_", 24),
        ("gho_", 24),
        ("ghu_", 24),
        ("ghs_", 24),
        ("ghr_", 24),
        ("glpat-", 24),
        ("xoxb-", 20),
        ("xoxp-", 20),
        ("xoxa-", 20),
        ("xoxr-", 20),
        ("xoxs-", 20),
        ("sk-proj-", 24),
        ("sk-ant-", 24),
        ("sk-", 24),
        ("AIza", 30),
        ("hf_", 24),
        ("npm_", 24),
        ("pypi-", 24),
        ("AKIA", 20),
        ("ASIA", 20),
    ];
    for (prefix, min_len) in PREFIXES {
        let mut from = 0;
        while let Some(rel) = text[from..].find(prefix) {
            let start = from + rel;
            from = start + prefix.len();
            if !boundary_before(bytes, start) {
                continue;
            }
            let end = token_end(bytes, start);
            let token = &text[start..end];
            // AKIA/ASIA access key ids are exactly 20 chars of [0-9A-Z].
            let ok = if *prefix == "AKIA" || *prefix == "ASIA" {
                token.len() >= 20
                    && token[..20].bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            } else {
                token.len() >= *min_len
                    && token.bytes().any(|b| b.is_ascii_digit())
                    && token.bytes().any(|b| b.is_ascii_alphabetic())
            };
            if ok {
                spans.push(Span {
                    start,
                    end: if *prefix == "AKIA" || *prefix == "ASIA" { start + 20 } else { end },
                    kind: SensitiveKinds::CREDENTIAL_TOKEN,
                });
            }
        }
    }
}

fn is_b64url(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

fn scan_jwt(text: &str, spans: &mut Vec<Span>) {
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(rel) = text[from..].find("eyJ") {
        let start = from + rel;
        from = start + 3;
        if !boundary_before(bytes, start) {
            continue;
        }
        let mut parts = 0usize;
        let mut i = start;
        let mut valid = true;
        loop {
            let seg_start = i;
            while i < bytes.len() && is_b64url(bytes[i]) {
                i += 1;
            }
            if i - seg_start < 8 {
                valid = false;
                break;
            }
            parts += 1;
            if parts == 3 {
                break;
            }
            if i < bytes.len() && bytes[i] == b'.' {
                i += 1;
            } else {
                valid = false;
                break;
            }
        }
        if valid && parts == 3 {
            spans.push(Span { start, end: i, kind: SensitiveKinds::JWT });
            from = i;
        }
    }
}

fn scan_bearer(text: &str, spans: &mut Vec<Span>) {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("bearer") {
        let start = from + rel;
        from = start + 6;
        if !boundary_before(bytes, start) {
            continue;
        }
        let mut i = start + 6;
        // Require at least one space/tab between Bearer and the token, and
        // that "bearer" is not part of a longer word.
        if i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            continue;
        }
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        if i == start + 6 {
            continue;
        }
        let end = token_end(bytes, i);
        if end - i >= 10 {
            spans.push(Span { start, end, kind: SensitiveKinds::BEARER_TOKEN });
            from = end;
        }
    }
}

const ASSIGNMENT_KEYS: &[&str] = &[
    "api_key", "apikey", "api-key", "access_token", "refresh_token", "auth_token",
    "client_secret", "private_key", "secret_key", "access_key", "session_token",
    "password", "passwd", "pwd", "secret", "token",
];

fn scan_assignments(text: &str, spans: &mut Vec<Span>) {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    for key in ASSIGNMENT_KEYS {
        let mut from = 0;
        while let Some(rel) = lower[from..].find(key) {
            let start = from + rel;
            from = start + key.len();
            if !boundary_before(bytes, start) {
                continue;
            }
            let after = start + key.len();
            // Key must not continue as a longer identifier (token_count, ...).
            if after < bytes.len() && (bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_') {
                continue;
            }
            if let Some((vs, ve)) = assignment_value(bytes, after) {
                if ve - vs >= 4 && !is_placeholder(&text[vs..ve]) {
                    spans.push(Span { start: vs, end: ve, kind: SensitiveKinds::SECRET_ASSIGNMENT });
                }
            }
        }
    }
    // Chinese: 密码 / 验证码 / 密钥 followed by 是/为/:/： and a value.
    for key in ["密码", "验证码", "校验码", "密钥", "令牌"] {
        let mut from = 0;
        while let Some(rel) = text[from..].find(key) {
            let start = from + rel;
            from = start + key.len();
            let rest = &text[start + key.len()..];
            let rest = rest.trim_start_matches([' ', '\t']);
            let rest = rest
                .strip_prefix('是')
                .or_else(|| rest.strip_prefix('为'))
                .or_else(|| rest.strip_prefix(':'))
                .or_else(|| rest.strip_prefix('：'))
                .unwrap_or(rest);
            let rest = rest.trim_start_matches([' ', '\t']);
            let vs = text.len() - rest.len();
            let ve = token_end(bytes, vs);
            if ve - vs >= 4 && !is_placeholder(&text[vs..ve]) {
                spans.push(Span { start: vs, end: ve, kind: SensitiveKinds::SECRET_ASSIGNMENT });
            }
        }
    }
}

/// After a key, skip spaces/quotes, require `=` or `:`, return value span.
fn assignment_value(bytes: &[u8], mut i: usize) -> Option<(usize, usize)> {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'"' | b'\'') {
        i += 1;
    }
    if i >= bytes.len() || !matches!(bytes[i], b'=' | b':') {
        return None;
    }
    i += 1;
    // `==` comparison and `=>` are code, not assignments of a secret literal.
    if i < bytes.len() && matches!(bytes[i], b'=' | b'>') {
        return None;
    }
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
        let quote = bytes[i];
        let vs = i + 1;
        let mut ve = vs;
        while ve < bytes.len() && bytes[ve] != quote && bytes[ve] != b'\n' {
            ve += 1;
        }
        return (ve > vs).then_some((vs, ve));
    }
    let vs = i;
    let ve = token_end(bytes, vs);
    (ve > vs).then_some((vs, ve))
}

fn is_placeholder(v: &str) -> bool {
    let l = v.to_ascii_lowercase();
    matches!(
        l.as_str(),
        "null" | "none" | "true" | "false" | "redacted" | "[redacted]" | "xxx" | "xxxx"
            | "changeme" | "example" | "your_token" | "your-token" | "placeholder"
    ) || l.starts_with('<')
        || l.starts_with("${")
        || l.chars().all(|c| c == 'x' || c == '*')
}

fn scan_urls(text: &str, spans: &mut Vec<Span>) {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("://") {
        let scheme_end = from + rel + 3;
        // URL runs until whitespace or a quote/bracket delimiter.
        let mut end = scheme_end;
        while end < bytes.len()
            && !matches!(bytes[end], b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\'' | b'<' | b'>' | b')' | b']')
        {
            end += 1;
        }
        from = end.max(scheme_end);
        let url = &text[scheme_end..end];
        let url_lower = &lower[scheme_end..end];
        let mut sensitive = false;
        // userinfo: something@host before any '/', '?', '#'
        let authority_end = url.find(['/', '?', '#']).unwrap_or(url.len());
        if url[..authority_end].contains('@') {
            sensitive = true;
        }
        if let Some(q) = url_lower.find('?') {
            for pair in url_lower[q + 1..].split(['&', '#']) {
                let name = pair.split('=').next().unwrap_or("");
                if matches!(
                    name,
                    "token" | "access_token" | "refresh_token" | "api_key" | "apikey" | "key"
                        | "secret" | "signature" | "sig" | "auth" | "password" | "passwd"
                        | "session" | "x-amz-signature" | "x-amz-credential"
                ) && pair.contains('=')
                    && pair.len() > name.len() + 4
                {
                    sensitive = true;
                }
            }
        }
        if sensitive {
            // Span from the authority start so redaction drops credentials
            // but keeps the scheme visible for diagnostics.
            spans.push(Span { start: scheme_end, end, kind: SensitiveKinds::TOKEN_URL });
        }
    }
}

fn luhn_ok(digits: &[u8]) -> bool {
    let mut sum = 0u32;
    for (i, d) in digits.iter().rev().enumerate() {
        let mut v = (d - b'0') as u32;
        if i % 2 == 1 {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
    }
    sum % 10 == 0
}

fn cn_id_ok(s: &[u8]) -> bool {
    if s.len() != 18 || !s[..17].iter().all(|b| b.is_ascii_digit()) {
        return false;
    }
    const W: [u32; 17] = [7, 9, 10, 5, 8, 4, 2, 1, 6, 3, 7, 9, 10, 5, 8, 4, 2];
    const CHECK: &[u8] = b"10X98765432";
    let sum: u32 = s[..17]
        .iter()
        .zip(W)
        .map(|(d, w)| (d - b'0') as u32 * w)
        .sum();
    let expect = CHECK[(sum % 11) as usize];
    s[17].to_ascii_uppercase() == expect
        && {
            // Birthdate plausibility: YYYYMMDD at offset 6.
            let num = |a: usize, b: usize| -> u32 {
                s[a..b].iter().fold(0, |acc, d| acc * 10 + (d - b'0') as u32)
            };
            let (y, m, d) = (num(6, 10), num(10, 12), num(12, 14));
            (1900..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)
        }
}

fn scan_digit_runs(text: &str, spans: &mut Vec<Span>) {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        // A run of digits possibly grouped by single spaces or hyphens.
        let start = i;
        let mut digits: Vec<u8> = Vec::new();
        let mut j = i;
        while j < bytes.len() {
            if bytes[j].is_ascii_digit() {
                digits.push(bytes[j]);
                j += 1;
            } else if matches!(bytes[j], b' ' | b'-')
                && j + 1 < bytes.len()
                && bytes[j + 1].is_ascii_digit()
                && digits.len() >= 4
            {
                j += 1; // separator; digit consumed next iteration
            } else {
                break;
            }
        }
        let end = j;
        i = end.max(start + 1);
        // Must not be glued to letters on either side (ids, versions...),
        // except a trailing X/x for CN ID.
        let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        if !before_ok {
            continue;
        }
        let n = digits.len();
        if (13..=19).contains(&n) && luhn_ok(&digits) {
            // Avoid flagging plain timestamps/order numbers that happen to
            // pass Luhn at 13 digits with no grouping and no card prefix:
            // require grouping or a known card prefix for 13-15 digits.
            let grouped = text[start..end].contains([' ', '-']);
            let prefix_ok = matches!(digits[0], b'3' | b'4' | b'5' | b'6');
            if grouped || prefix_ok {
                spans.push(Span { start, end, kind: SensitiveKinds::PAYMENT_CARD });
                continue;
            }
        }
        if n == 11 && digits[0] == b'1' && (b'3'..=b'9').contains(&digits[1]) {
            let after_ok = end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
            if after_ok && !text[start..end].contains([' ', '-']) {
                spans.push(Span { start, end, kind: SensitiveKinds::CN_MOBILE });
                continue;
            }
        }
        if n == 17 && end < bytes.len() && matches!(bytes[end], b'X' | b'x') {
            let mut full = digits.clone();
            full.push(bytes[end]);
            if cn_id_ok(&full) {
                spans.push(Span { start, end: end + 1, kind: SensitiveKinds::CN_ID });
                continue;
            }
        }
        if n == 18 && cn_id_ok(&digits) {
            spans.push(Span { start, end, kind: SensitiveKinds::CN_ID });
        }
    }
}

fn scan_otp_context(text: &str, spans: &mut Vec<Span>) {
    const CONTEXT: &[&str] = &[
        "otp", "one-time", "one time", "verification code", "verify code", "security code",
        "auth code", "login code", "验证码", "校验码", "动态码", "短信码", "确认码",
    ];
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    for word in CONTEXT {
        let mut from = 0;
        while let Some(rel) = lower[from..].find(word) {
            let start = from + rel;
            from = start + word.len();
            // Search a window after (and a little before) the context word
            // for a standalone 4-8 digit run.
            let win_start = start.saturating_sub(16);
            let win_end = (start + word.len() + 40).min(text.len());
            let mut i = win_start;
            while i < win_end {
                if bytes[i].is_ascii_digit()
                    && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
                {
                    let mut j = i;
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        j += 1;
                    }
                    let len = j - i;
                    let after_ok = j >= bytes.len() || !bytes[j].is_ascii_alphanumeric();
                    if (4..=8).contains(&len) && after_ok {
                        spans.push(Span { start: i, end: j, kind: SensitiveKinds::OTP });
                    }
                    i = j;
                } else {
                    i += 1;
                }
            }
        }
    }
}

fn shannon_entropy(s: &str) -> f64 {
    let mut counts = [0usize; 128];
    let mut n = 0usize;
    for b in s.bytes() {
        if (b as usize) < 128 {
            counts[b as usize] += 1;
            n += 1;
        }
    }
    if n == 0 {
        return 0.0;
    }
    counts
        .iter()
        .filter(|&&c| c > 0)
        .map(|&c| {
            let p = c as f64 / n as f64;
            -p * p.log2()
        })
        .sum()
}

fn scan_high_entropy(text: &str, spans: &mut Vec<Span>) {
    for (start, token) in token_spans(text) {
        if token.len() < 24 || token.len() > 512 {
            continue;
        }
        if !token.bytes().all(|b| is_token_char(b)) {
            continue;
        }
        // Paths and dotted names are not secrets. A single '/' can be
        // base64, so only multi-segment paths are excluded.
        if token.matches('/').count() >= 2 || token.matches('.').count() >= 2 {
            continue;
        }
        let has_lower = token.bytes().any(|b| b.is_ascii_lowercase());
        let has_upper = token.bytes().any(|b| b.is_ascii_uppercase());
        let has_digit = token.bytes().any(|b| b.is_ascii_digit());
        let has_symbol = token.bytes().any(|b| matches!(b, b'+' | b'=' | b'~'));
        let classes = [has_lower, has_upper, has_digit, has_symbol]
            .iter()
            .filter(|&&c| c)
            .count();
        if classes < 3 || !has_digit {
            continue;
        }
        // Pure hex digests (git SHA-1/SHA-256, md5) identify content; alone
        // they are not credentials. See module docs.
        if token.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        // UUIDs are identifiers, not secrets.
        if is_uuid(token) {
            continue;
        }
        if shannon_entropy(token) >= 4.2 {
            spans.push(Span {
                start,
                end: start + token.len(),
                kind: SensitiveKinds::HIGH_ENTROPY,
            });
        }
    }
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(len, p)| p.len() == *len && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Whitespace/punctuation-delimited token spans (byte offsets).
fn token_spans(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, ch) in text.char_indices() {
        let tok = ch.is_ascii() && is_token_char(ch as u8);
        match (start, tok) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                out.push((s, &text[s..i]));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, &text[s..]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(s: &str) -> SensitiveKinds {
        classify(s)
    }

    #[test]
    fn private_key_block() {
        let s = "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAA=\n-----END OPENSSH PRIVATE KEY-----";
        assert!(kinds(s).contains(SensitiveKinds::PRIVATE_KEY));
        let r = redact(s);
        assert_eq!(r, "[REDACTED]");
        assert!(!r.contains("b3Bl"));
    }

    #[test]
    fn credential_prefixes() {
        for s in [
            "ghp_1234567890abcdefghijklmnopqrstuv",
            "github_pat_11ABCDEFG0aBcDeFgHiJkLmNoPqRsTuVwXyZ",
            "AKIAIOSFODNN7EXAMPLE",
            "AIzaSyA1234567890abcdefghijklmnopqrstu",
            "xoxb-123456789012-abcdefghijkl",
            "sk-1234567890abcdefghijklmnopqrstuvwx",
            "sk-proj-1234567890abcdefghijklmnopqrstuv",
        ] {
            assert!(kinds(s).contains(SensitiveKinds::CREDENTIAL_TOKEN), "{s}");
        }
    }

    #[test]
    fn jwt_and_bearer() {
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c";
        assert!(kinds(jwt).contains(SensitiveKinds::JWT));
        assert!(kinds("Authorization: Bearer abcdef1234567890XYZ")
            .contains(SensitiveKinds::BEARER_TOKEN));
        assert!(!contains_sensitive("the bearer of good news arrived"));
    }

    #[test]
    fn assignments() {
        for s in [
            "api_key = \"sk_live_1234567890abcdef\"",
            "password: hunter2hunter2",
            "TOKEN=abcdef123456",
            "密码是 abc12345",
            "验证码：839201",
        ] {
            assert!(kinds(s).contains(SensitiveKinds::SECRET_ASSIGNMENT), "{s}");
        }
        for s in [
            "token_count = 5",
            "password field is required",
            "if password == input { }",
            "api_key = null",
            "secret = \"[REDACTED]\"",
        ] {
            assert!(!contains_sensitive(s), "{s}: {:?}", kinds(s).names());
        }
    }

    #[test]
    fn token_urls() {
        assert!(kinds("https://user:pass123@example.com/path").contains(SensitiveKinds::TOKEN_URL));
        assert!(kinds("https://example.com/cb?access_token=abcdef123456&x=1")
            .contains(SensitiveKinds::TOKEN_URL));
        assert!(kinds("https://bucket.s3.amazonaws.com/k?X-Amz-Signature=abcdef123456")
            .contains(SensitiveKinds::TOKEN_URL));
        assert!(!contains_sensitive("https://example.com/search?q=hello&page=2"));
        assert!(!contains_sensitive("https://github.com/org/repo/issues/12"));
    }

    #[test]
    fn cards_otp_mobile_id() {
        assert!(kinds("4111 1111 1111 1111").contains(SensitiveKinds::PAYMENT_CARD));
        assert!(kinds("5500005555555559").contains(SensitiveKinds::PAYMENT_CARD));
        assert!(!contains_sensitive("4111 1111 1111 1112")); // Luhn fails
        assert!(kinds("your verification code is 839201").contains(SensitiveKinds::OTP));
        assert!(kinds("验证码 123456 请勿泄露").contains(SensitiveKinds::OTP));
        assert!(!contains_sensitive("order 839201 shipped"));
        assert!(kinds("call 13812345678 tomorrow").contains(SensitiveKinds::CN_MOBILE));
        // Well-known checksum-valid example ID.
        assert!(kinds("11010519491231002X").contains(SensitiveKinds::CN_ID));
        assert!(!contains_sensitive("110105194912310021"));
    }

    #[test]
    fn high_entropy_and_negatives() {
        assert!(kinds("aB3dEf7hI9kLmNoPqRsTuVwXyZ0123456789+/ab")
            .contains(SensitiveKinds::HIGH_ENTROPY));
        for s in [
            "hello world this is ordinary english text for typing",
            "你好世界这是一个普通的中文句子用于测试",
            "snake_case_identifier_name_here_ok",
            "CamelCaseIdentifierNameHereOkay",
            "/home/user/projects/keyboard-project/crates/kb-core/src/engine.rs",
            "c52ebdc0a1b2c3d4e5f60718293a4b5c6d7e8f90", // 40-hex git SHA alone
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", // sha256 alone
            "550e8400-e29b-41d4-a716-446655440000",     // UUID
            "version 1.2.3 released on 2026-12-13",
            "ni hao shi jie",
        ] {
            assert!(!contains_sensitive(s), "{s}: {:?}", kinds(s).names());
        }
    }

    #[test]
    fn redact_is_idempotent_and_keeps_context() {
        let s = "key ghp_1234567890abcdefghijklmnopqrstuv and card 4111 1111 1111 1111 done";
        let once = redact(s);
        assert_eq!(once, redact(&once));
        assert!(once.starts_with("key [REDACTED]"));
        assert!(once.ends_with("done"));
        assert!(!contains_sensitive(&once));
        assert_eq!(redact("plain text"), "plain text");
    }
}
