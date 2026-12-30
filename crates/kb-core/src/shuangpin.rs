//! Double Pinyin (shuangpin): every syllable is typed as two keys, an *initial key* followed by a
//! *final key*. Key pairs are decoded to full Pinyin syllables that then flow through the normal
//! candidate pipeline (see [`crate::engine::Engine`]).
//!
//! Supported layouts ([`PinyinScheme`]): Microsoft (微软双拼), Xiaohe (小鹤双拼) and Natural Code
//! (自然码). All three share the consonant initial keys (each consonant on its own letter) and put
//! `zh`/`ch`/`sh` on `v`/`i`/`u`; they differ in the final keys and in how zero-initial syllables
//! are written:
//!
//! * Xiaohe and Natural Code spell a zero-initial syllable as its first letter plus the final key
//!   (`ai` = `a`+`ai`-key, `e` = `ee`, `ou` = `o`+`ou`-key, `a` = `aa`).
//! * Microsoft prefixes `o` to every zero-initial syllable (`a` = `oa`, `ai` = `ol`, `e` = `oe`).
//!
//! `y` and `w` are ordinary initial keys. `yu`/`yue`/`yuan`/`yun` use the plain `u`-type final keys
//! (the `ü` dots are implicit), as do `ju/qu/xu…`; `lv`, `nv` use the `ü` (`v`) final. `y`/`w` syllables
//! keep the plain final (`ya` = `ya`, `wan` = `w`+`an`-key). Key maps were checked against Rime's
//! official schemas; Rime's `derive` spellings are accepted as alternates when decoding.
//!
//! The decode table is derived by encoding every syllable of [`VALID_SYLLABLES`] with the scheme's
//! final-key table, so encode and decode cannot drift apart. A handful of key pairs are inherently
//! ambiguous (`lo`/`luo` everywhere; `lue`/`lve` and `nue`/`nve`, where `ue` and `ve` share `t`); decoding returns the common spelling
//! (`luo`, `lve`, `nve`). Interjection-only syllables (`m`, `n`, `ng`, `hm`, `hng`) have no
//! two-key spelling and cannot be typed in Double Pinyin.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::pinyin::VALID_SYLLABLES;
use crate::types::PinyinScheme;

struct Layout {
    /// `(final, key)` pairs. Several finals may share a key (e.g. Xiaohe `x` = `ia`/`ua`).
    finals: &'static [(&'static str, char)],
    /// Fixed zero-initial key (Microsoft `o`); `None` = use the syllable's own first letter.
    zero_key: Option<char>,
}

const XIAOHE: Layout = Layout {
    finals: &[
        ("iu", 'q'),
        ("ei", 'w'),
        ("e", 'e'),
        ("uan", 'r'),
        ("er", 'r'),
        ("ue", 't'),
        ("ve", 't'),
        ("un", 'y'),
        ("u", 'u'),
        ("i", 'i'),
        ("uo", 'o'),
        ("o", 'o'),
        ("ie", 'p'),
        ("ong", 's'),
        ("iong", 's'),
        ("ai", 'd'),
        ("en", 'f'),
        ("eng", 'g'),
        ("ang", 'h'),
        ("an", 'j'),
        ("uai", 'k'),
        ("ing", 'k'),
        ("uang", 'l'),
        ("iang", 'l'),
        ("ou", 'z'),
        ("ia", 'x'),
        ("ua", 'x'),
        ("ao", 'c'),
        ("ui", 'v'),
        ("v", 'v'),
        ("in", 'b'),
        ("iao", 'n'),
        ("ian", 'm'),
        ("a", 'a'),
    ],
    zero_key: None,
};

const MICROSOFT: Layout = Layout {
    finals: &[
        ("iu", 'q'),
        ("ia", 'w'),
        ("ua", 'w'),
        ("e", 'e'),
        ("uan", 'r'),
        ("er", 'r'),
        ("ue", 't'),
        ("ve", 't'),
        ("uai", 'y'),
        ("v", 'y'),
        ("u", 'u'),
        ("i", 'i'),
        ("uo", 'o'),
        ("o", 'o'),
        ("un", 'p'),
        ("ong", 's'),
        ("iong", 's'),
        ("uang", 'd'),
        ("iang", 'd'),
        ("en", 'f'),
        ("eng", 'g'),
        ("ang", 'h'),
        ("an", 'j'),
        ("ao", 'k'),
        ("ai", 'l'),
        ("ing", ';'),
        ("ei", 'z'),
        ("ie", 'x'),
        ("iao", 'c'),
        ("ui", 'v'),
        ("ou", 'b'),
        ("in", 'n'),
        ("ian", 'm'),
        ("a", 'a'),
    ],
    zero_key: Some('o'),
};

const NATURAL: Layout = Layout {
    finals: &[
        ("iu", 'q'),
        ("ia", 'w'),
        ("ua", 'w'),
        ("e", 'e'),
        ("uan", 'r'),
        ("er", 'r'),
        ("ue", 't'),
        ("ve", 't'),
        ("ing", 'y'),
        ("uai", 'y'),
        ("u", 'u'),
        ("i", 'i'),
        ("uo", 'o'),
        ("o", 'o'),
        ("un", 'p'),
        ("ong", 's'),
        ("iong", 's'),
        ("uang", 'd'),
        ("iang", 'd'),
        ("en", 'f'),
        ("eng", 'g'),
        ("ang", 'h'),
        ("an", 'j'),
        ("ao", 'k'),
        ("ai", 'l'),
        ("ei", 'z'),
        ("ie", 'x'),
        ("iao", 'c'),
        ("ui", 'v'),
        ("v", 'v'),
        ("ou", 'b'),
        ("in", 'n'),
        ("ian", 'm'),
        ("a", 'a'),
    ],
    zero_key: None,
};

fn layout(scheme: PinyinScheme) -> Option<&'static Layout> {
    match scheme {
        PinyinScheme::Quanpin => None,
        PinyinScheme::Microsoft => Some(&MICROSOFT),
        PinyinScheme::Xiaohe => Some(&XIAOHE),
        PinyinScheme::NaturalCode => Some(&NATURAL),
    }
}

const CONSONANT_KEYS: &str = "bpmfdtnlgkhjqxrzcsyw";

/// Spellings that lose a key-pair collision to a more common syllable on the same keys.
const RARE_SPELLINGS: &[&str] = &["lo", "lue", "nue"];

/// Split a syllable into `(initial, rest)`; the initial is empty for zero-initial syllables.
fn split_initial(syl: &str) -> (&str, &str) {
    for init in ["zh", "ch", "sh"] {
        if let Some(rest) = syl.strip_prefix(init) {
            return (init, rest);
        }
    }
    match syl.chars().next() {
        Some(c) if CONSONANT_KEYS.contains(c) => syl.split_at(1),
        _ => ("", syl),
    }
}

/// Final spelling for `y`/`w` syllables, which write the glide as the initial: the final key is
/// that of the remainder as written (`ya` = `y`+`a`, `wan` = `w`+`an`-key, `yao` = `y`+`ao`-key).
fn glide_final(init: &str, rest: &str) -> Option<String> {
    let s = match (init, rest) {
        ("y", "i" | "in" | "ing") => rest.to_string(),
        ("y", "u" | "ue" | "uan" | "un") => rest.to_string(),
        ("y", "a" | "an" | "ang" | "ao" | "e") => rest.to_string(),
        ("y", "ong") => "iong".to_string(),
        ("y", "o" | "ou") => rest.to_string(),
        ("w", "u" | "o" | "ei" | "en" | "eng") => rest.to_string(),
        ("w", "a" | "ai" | "an" | "ang") => rest.to_string(),
        _ => return None,
    };
    Some(s)
}

fn initial_key(init: &str) -> Option<char> {
    match init {
        "zh" => Some('v'),
        "ch" => Some('i'),
        "sh" => Some('u'),
        s if s.len() == 1 => s.chars().next().filter(|c| CONSONANT_KEYS.contains(*c)),
        _ => None,
    }
}

/// Encode a full Pinyin syllable (`ü` written `v`) as its two Double Pinyin keys.
///
/// Returns `None` for [`PinyinScheme::Quanpin`], for non-syllables, and for interjection
/// syllables that have no two-key spelling (`m`, `n`, `ng`, `hm`, `hng`).
pub fn encode_syllable(scheme: PinyinScheme, syl: &str) -> Option<[char; 2]> {
    let lay = layout(scheme)?;
    let (init, rest) = split_initial(syl);
    let (k1, fin): (char, String) = if init.is_empty() {
        if !matches!(syl.chars().next(), Some('a' | 'e' | 'o')) {
            return None;
        }
        if lay.zero_key.is_none() {
            // Official Xiaohe / Natural Code: `a`/`e`/`o` doubled, two-letter syllables spelled
            // as themselves, three-letter ones as first letter + final key.
            let cs: Vec<char> = syl.chars().collect();
            match cs.len() {
                1 => return Some([cs[0], cs[0]]),
                2 => return Some([cs[0], cs[1]]),
                _ => {}
            }
        }
        let k1 = lay.zero_key.unwrap_or_else(|| syl.chars().next().unwrap());
        (k1, syl.to_string())
    } else if init == "y" || init == "w" {
        (init.chars().next()?, glide_final(init, rest)?)
    } else {
        (initial_key(init)?, rest.to_string())
    };
    let k2 = lay
        .finals
        .iter()
        .find(|(f, _)| *f == fin)
        .map(|(_, k)| *k)?;
    Some([k1, k2])
}

/// Alternate (non-primary) key pairs that also decode to `syl`; each is accepted on input but never
/// produced by [`encode_syllable`]:
///
/// * `ju`/`qu`/`xu`/`yu` typed with the `ü` final key (Xiaohe `jv`, Microsoft `jy`);
/// * Microsoft `ue`/`ve` syllables typed with the `v` key (`jue` = `jv`, `lve` = `lv`);
/// * Microsoft zero-initial syllables spelled with their own first letter (`ai` = `al`, `e` = `ee`)
///   instead of the `o` prefix, and the plain `ou`;
/// * Xiaohe / Natural Code zero-initial syllables spelled as first letter + the layout's final key
///   (`ai` = `ad` / `al`, `ou` = `oz` / `ob`).
fn alt_encodings(scheme: PinyinScheme, syl: &str) -> Vec<[char; 2]> {
    let mut alts = Vec::new();
    let Some(lay) = layout(scheme) else {
        return alts;
    };
    let Some(primary) = encode_syllable(scheme, syl) else {
        return alts;
    };
    let (init, rest) = split_initial(syl);
    let key_of = |f: &str| lay.finals.iter().find(|(x, _)| *x == f).map(|(_, k)| *k);
    if matches!(init, "j" | "q" | "x" | "y") && rest == "u" {
        if let Some(k) = key_of("v") {
            alts.push([primary[0], k]);
        }
    }
    let microsoft = scheme == PinyinScheme::Microsoft;
    if microsoft && matches!(rest, "ue" | "ve") && !init.is_empty() {
        alts.push([primary[0], 'v']);
    }
    if init.is_empty() {
        let first = syl.chars().next().unwrap_or('a');
        if microsoft {
            alts.push([first, primary[1]]);
        }
        if !microsoft {
            if let Some(k) = key_of(syl) {
                alts.push([first, k]);
            }
        } else if syl == "ou" {
            alts.push(['o', 'u']);
        }
    }
    alts.retain(|a| *a != primary);
    alts
}

type PairMap = HashMap<(char, char), &'static str>;

fn pair_map(scheme: PinyinScheme) -> Option<&'static PairMap> {
    static MAPS: [OnceLock<PairMap>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let idx = match scheme {
        PinyinScheme::Quanpin => return None,
        PinyinScheme::Microsoft => 0,
        PinyinScheme::Xiaohe => 1,
        PinyinScheme::NaturalCode => 2,
    };
    Some(MAPS[idx].get_or_init(|| {
        let mut map: PairMap = HashMap::new();
        for &syl in VALID_SYLLABLES {
            let Some([a, b]) = encode_syllable(scheme, syl) else {
                continue;
            };
            match map.get(&(a, b)) {
                Some(existing)
                    if RARE_SPELLINGS.contains(&syl) || !RARE_SPELLINGS.contains(existing) => {}
                _ => {
                    map.insert((a, b), syl);
                }
            }
        }
        // Alternates never displace a primary spelling.
        for rare in [false, true] {
            for &syl in VALID_SYLLABLES {
                if RARE_SPELLINGS.contains(&syl) == rare {
                    for [a, b] in alt_encodings(scheme, syl) {
                        map.entry((a, b)).or_insert(syl);
                    }
                }
            }
        }
        map
    }))
}

/// Decode a two-key pair to its full Pinyin syllable (keys are matched case-insensitively).
pub fn decode_pair(scheme: PinyinScheme, k1: char, k2: char) -> Option<&'static str> {
    pair_map(scheme)?
        .get(&(k1.to_ascii_lowercase(), k2.to_ascii_lowercase()))
        .copied()
}

/// Whether `c` can start a syllable in `scheme` (every consonant letter, `v`/`i`/`u`, and the
/// zero-initial keys `a`/`o`/`e`; Microsoft's canonical zero-initial key is `o`, but Rime-style
/// `aa`/`ee` spellings are accepted too).
pub fn is_initial_key(scheme: PinyinScheme, c: char) -> bool {
    let c = c.to_ascii_lowercase();
    match scheme {
        PinyinScheme::Quanpin => false,
        _ => CONSONANT_KEYS.contains(c) || matches!(c, 'v' | 'i' | 'u' | 'a' | 'o' | 'e'),
    }
}

/// Whether the scheme uses `;` as a final key (Microsoft `ing`).
pub fn uses_semicolon(scheme: PinyinScheme) -> bool {
    scheme == PinyinScheme::Microsoft
}

/// Pinyin initial a lone initial key stands for (`u` -> `sh`, `b` -> `b`); `None` for zero-initial keys
/// (`a`/`e`/`o`), which stand for no consonant.
pub fn initial_text(key: char) -> Option<&'static str> {
    match key.to_ascii_lowercase() {
        'v' => Some("zh"),
        'i' => Some("ch"),
        'u' => Some("sh"),
        c => {
            let idx = CONSONANT_KEYS.find(c)?;
            Some(&CONSONANT_KEYS[idx..idx + 1])
        }
    }
}

/// Whether typing `c` next is valid given the pending initial key (if any).
pub fn accepts_key(scheme: PinyinScheme, pending: Option<char>, c: char) -> bool {
    match pending {
        None => is_initial_key(scheme, c),
        Some(k) => decode_pair(scheme, k, c).is_some(),
    }
}

/// Result of decoding a Double Pinyin key stream.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Decoded {
    /// Completed syllables, in order.
    pub syllables: Vec<&'static str>,
    /// Trailing initial key still waiting for its final key.
    pub pending: Option<char>,
}

impl Decoded {
    /// Text for the pending key: its consonant initial, or the vowel letter itself for a lone
    /// zero-initial key (`a`/`e`/`o` are themselves valid syllables, a sensible best guess).
    fn pending_text(&self) -> Option<String> {
        let k = self.pending?.to_ascii_lowercase();
        Some(initial_text(k).map_or_else(|| k.to_string(), str::to_string))
    }

    /// Full Pinyin for the candidate pipeline: `'`-separated syllables plus the pending key (a
    /// consonant initial is treated as a Jianpin initial downstream; a lone `a`/`e`/`o` as that
    /// syllable). Identical to [`Decoded::preedit`], so display and decoding never disagree.
    pub fn pinyin(&self) -> String {
        self.preedit()
    }

    /// Preedit text: decoded syllables, then the pending key.
    pub fn preedit(&self) -> String {
        let mut parts: Vec<String> = self.syllables.iter().map(|s| s.to_string()).collect();
        parts.extend(self.pending_text());
        parts.join("'")
    }
}

/// Decode a typed key stream. Lenient: keys that cannot continue the current syllable are skipped
/// (the engine never lets such keys into the buffer, so this only matters for foreign input).
pub fn decode_keys(scheme: PinyinScheme, raw: &str) -> Decoded {
    let mut out = Decoded::default();
    for c in raw.chars() {
        match out.pending {
            None => {
                if is_initial_key(scheme, c) {
                    out.pending = Some(c.to_ascii_lowercase());
                }
            }
            Some(k) => {
                if let Some(syl) = decode_pair(scheme, k, c) {
                    out.syllables.push(syl);
                    out.pending = None;
                } else if is_initial_key(scheme, c) {
                    out.pending = Some(c.to_ascii_lowercase());
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const SP: [PinyinScheme; 3] = [
        PinyinScheme::Microsoft,
        PinyinScheme::Xiaohe,
        PinyinScheme::NaturalCode,
    ];

    fn enc(s: PinyinScheme, syl: &str) -> String {
        encode_syllable(s, syl)
            .map(|k| k.iter().collect())
            .unwrap_or_default()
    }

    #[test]
    fn quanpin_has_no_pair_table() {
        assert_eq!(encode_syllable(PinyinScheme::Quanpin, "ni"), None);
        assert_eq!(decode_pair(PinyinScheme::Quanpin, 'n', 'i'), None);
        assert_eq!(decode_keys(PinyinScheme::Quanpin, "ni"), Decoded::default());
        assert!(!is_initial_key(PinyinScheme::Quanpin, 'n'));
        assert!(!accepts_key(PinyinScheme::Quanpin, None, 'n'));
        assert!(!accepts_key(PinyinScheme::Quanpin, Some('n'), 'i'));
    }

    /// Syllables with no two-key spelling.
    const UNTYPABLE: &[&str] = &["hm", "hng", "m", "n", "ng"];

    /// Pairs shared by two syllables in every scheme; the common spelling wins.
    fn collisions(scheme: PinyinScheme) -> Vec<(&'static str, &'static str)> {
        let _ = scheme;
        vec![("luo", "lo"), ("lve", "lue"), ("nve", "nue")]
    }

    #[test]
    fn every_syllable_round_trips_in_every_scheme() {
        for scheme in SP {
            let mut untypable = Vec::new();
            for &syl in VALID_SYLLABLES {
                let Some([a, b]) = encode_syllable(scheme, syl) else {
                    untypable.push(syl);
                    continue;
                };
                let back = decode_pair(scheme, a, b).unwrap();
                if back != syl {
                    assert!(
                        collisions(scheme).contains(&(back, syl)),
                        "{scheme:?}: {syl} -> {a}{b} -> {back}"
                    );
                }
            }
            assert_eq!(untypable, UNTYPABLE, "{scheme:?}");
        }
    }

    #[test]
    fn collisions_are_exactly_the_known_ones() {
        for scheme in SP {
            let mut seen: HashMap<[char; 2], Vec<&str>> = HashMap::new();
            for &syl in VALID_SYLLABLES {
                if let Some(k) = encode_syllable(scheme, syl) {
                    seen.entry(k).or_default().push(syl);
                }
            }
            let mut dup: Vec<Vec<&str>> = seen.into_values().filter(|v| v.len() > 1).collect();
            dup.iter_mut().for_each(|v| v.sort());
            dup.sort();
            let mut want: Vec<Vec<&str>> = collisions(scheme)
                .iter()
                .map(|&(a, b)| {
                    let mut v = vec![a, b];
                    v.sort();
                    v
                })
                .collect();
            want.sort();
            assert_eq!(dup, want, "{scheme:?}");
        }
    }

    #[test]
    fn decoded_syllables_are_valid_and_every_pair_is_two_letters_or_semicolon() {
        for scheme in SP {
            let map = pair_map(scheme).unwrap();
            let valid: HashSet<_> = VALID_SYLLABLES.iter().collect();
            for (&(a, b), syl) in map {
                assert!(valid.contains(syl));
                assert!(is_initial_key(scheme, a), "{scheme:?} {a}{b}");
                assert!(b.is_ascii_lowercase() || (b == ';' && uses_semicolon(scheme)));
            }
            // ';' is only ever a key in Microsoft.
            assert_eq!(
                map.keys().any(|&(_, b)| b == ';'),
                scheme == PinyinScheme::Microsoft
            );
        }
    }

    // NOTE: the key tables below were verified against Rime's official schemas
    // (double_pinyin_flypy / double_pinyin_mspy / double_pinyin) by applying their speller algebra
    // to every engine syllable and comparing; nothing was copied from those files.
    // Alternate (derive) spellings that Rime also accepts are covered by `alternate_spellings`.

    #[test]
    fn alternate_spellings_from_rime_derive_rules() {
        let (m, x, n) = (
            PinyinScheme::Microsoft,
            PinyinScheme::Xiaohe,
            PinyinScheme::NaturalCode,
        );
        let d = |s, a, b| decode_pair(s, a, b);
        // ju/qu/xu/yu with the ü key
        assert_eq!(d(x, 'j', 'v'), Some("ju"));
        assert_eq!(d(x, 'y', 'v'), Some("yu"));
        assert_eq!(d(n, 'x', 'v'), Some("xu"));
        assert_eq!(d(m, 'q', 'y'), Some("qu"));
        assert_eq!(d(m, 'y', 'y'), Some("yu"));
        // Microsoft ue/ve on `v`
        assert_eq!(d(m, 'j', 'v'), Some("jue"));
        assert_eq!(d(m, 'l', 'v'), Some("lve"));
        assert_eq!(d(m, 'n', 't'), Some("nve"));
        // Microsoft first-letter zero-initial spellings
        assert_eq!(d(m, 'a', 'a'), Some("a"));
        assert_eq!(d(m, 'a', 'l'), Some("ai"));
        assert_eq!(d(m, 'e', 'e'), Some("e"));
        assert_eq!(d(m, 'e', 'r'), Some("er"));
        assert_eq!(d(m, 'o', 'u'), Some("ou"));
        // Xiaohe / Natural Code: layout-key spellings still decode (primaries are the letters)
        for (s, pairs) in [
            (
                x,
                [
                    ("ai", "ad"),
                    ("an", "aj"),
                    ("ao", "ac"),
                    ("ei", "ew"),
                    ("ou", "oz"),
                ],
            ),
            (
                n,
                [
                    ("ai", "al"),
                    ("an", "aj"),
                    ("ao", "ak"),
                    ("ei", "ez"),
                    ("ou", "ob"),
                ],
            ),
        ] {
            for (syl, keys) in pairs {
                let k: Vec<char> = keys.chars().collect();
                assert_eq!(d(s, k[0], k[1]), Some(syl), "{s:?} {syl}");
                assert_ne!(enc(s, syl), keys, "{s:?} {syl} must not be primary");
            }
        }
        assert_eq!(d(x, 'e', 'f'), Some("en"));
        assert_eq!(d(m, 'o', 'l'), Some("ai"));
    }

    #[test]
    fn known_key_tables_xiaohe() {
        let x = PinyinScheme::Xiaohe;
        for (syl, keys) in [
            ("zhong", "vs"),
            ("guo", "go"),
            ("ni", "ni"),
            ("hao", "hc"),
            ("shuang", "ul"),
            ("pin", "pb"),
            ("ping", "pk"),
            ("chuan", "ir"),
            ("xiong", "xs"),
            ("jiang", "jl"),
            ("nv", "nv"),
            ("lve", "lt"),
            ("jue", "jt"),
            ("jun", "jy"),
            ("gui", "gv"),
            ("you", "yz"),
            ("wei", "ww"),
            ("yuan", "yr"),
            ("yue", "yt"),
            ("yao", "yc"),
            ("yan", "yj"),
            ("yang", "yh"),
            ("ye", "ye"),
            ("wai", "wd"),
            ("wan", "wj"),
            ("wang", "wh"),
            ("yun", "yy"),
            ("yu", "yu"),
            ("yong", "ys"),
            ("ying", "yk"),
            ("ya", "ya"),
            ("wa", "wa"),
            ("wo", "wo"),
            ("wen", "wf"),
            ("weng", "wg"),
            // zero-initial
            ("a", "aa"),
            ("ai", "ai"),
            ("an", "an"),
            ("ang", "ah"),
            ("ao", "ao"),
            ("e", "ee"),
            ("ei", "ei"),
            ("en", "en"),
            ("eng", "eg"),
            ("er", "er"),
            ("o", "oo"),
            ("ou", "ou"),
        ] {
            assert_eq!(enc(x, syl), keys, "xiaohe {syl}");
        }
    }

    #[test]
    fn known_key_tables_microsoft() {
        let m = PinyinScheme::Microsoft;
        for (syl, keys) in [
            ("zhong", "vs"),
            ("guo", "go"),
            ("hao", "hk"),
            ("shuang", "ud"),
            ("ping", "p;"),
            ("jiang", "jd"),
            ("chuai", "iy"),
            ("nv", "ny"),
            ("lve", "lt"),
            ("lue", "lt"),
            ("jue", "jt"),
            ("ya", "ya"),
            ("ye", "ye"),
            ("yao", "yk"),
            ("yan", "yj"),
            ("yang", "yh"),
            ("wa", "wa"),
            ("wai", "wl"),
            ("wan", "wj"),
            ("wang", "wh"),
            ("gui", "gv"),
            ("pin", "pn"),
            ("jun", "jp"),
            ("xiong", "xs"),
            ("you", "yb"),
            ("wei", "wz"),
            ("yuan", "yr"),
            ("ying", "y;"),
            // zero-initial: always `o` + final key
            ("a", "oa"),
            ("ai", "ol"),
            ("an", "oj"),
            ("ang", "oh"),
            ("ao", "ok"),
            ("e", "oe"),
            ("ei", "oz"),
            ("en", "of"),
            ("eng", "og"),
            ("er", "or"),
            ("o", "oo"),
            ("ou", "ob"),
        ] {
            assert_eq!(enc(m, syl), keys, "microsoft {syl}");
        }
        assert!(is_initial_key(m, 'o'));
        // Rime-style first-letter spellings are accepted as alternates.
        assert!(is_initial_key(m, 'a'));
    }

    #[test]
    fn known_key_tables_natural_code() {
        let n = PinyinScheme::NaturalCode;
        for (syl, keys) in [
            ("zhong", "vs"),
            ("guo", "go"),
            ("hao", "hk"),
            ("shuang", "ud"),
            ("ping", "py"),
            ("jiang", "jd"),
            ("guai", "gy"),
            ("nv", "nv"),
            ("lve", "lt"),
            ("gui", "gv"),
            ("pin", "pn"),
            ("you", "yb"),
            ("wei", "wz"),
            ("ying", "yy"),
            ("ya", "ya"),
            ("ye", "ye"),
            ("yao", "yk"),
            ("yan", "yj"),
            ("yang", "yh"),
            ("wa", "wa"),
            ("wai", "wl"),
            ("wan", "wj"),
            ("wang", "wh"),
            ("a", "aa"),
            ("ai", "ai"),
            ("an", "an"),
            ("ang", "ah"),
            ("ao", "ao"),
            ("e", "ee"),
            ("ei", "ei"),
            ("en", "en"),
            ("eng", "eg"),
            ("er", "er"),
            ("o", "oo"),
            ("ou", "ou"),
        ] {
            assert_eq!(enc(n, syl), keys, "natural {syl}");
        }
    }

    #[test]
    fn zhchsh_initial_keys_are_v_i_u_everywhere() {
        for scheme in SP {
            for (syl, key) in [("zhi", 'v'), ("chi", 'i'), ("shi", 'u')] {
                assert_eq!(encode_syllable(scheme, syl).unwrap()[0], key);
            }
        }
        assert_eq!(initial_text('v'), Some("zh"));
        assert_eq!(initial_text('i'), Some("ch"));
        assert_eq!(initial_text('u'), Some("sh"));
        assert_eq!(initial_text('b'), Some("b"));
        assert_eq!(initial_text('a'), None);
    }

    #[test]
    fn decode_keys_multi_syllable_pending_and_invalid() {
        let x = PinyinScheme::Xiaohe;
        let d = decode_keys(x, "vsgo");
        assert_eq!(d.syllables, ["zhong", "guo"]);
        assert_eq!(d.pending, None);
        assert_eq!(d.pinyin(), "zhong'guo");
        assert_eq!(d.preedit(), "zhong'guo");

        let d = decode_keys(x, "nih");
        assert_eq!(d.syllables, ["ni"]);
        assert_eq!(d.pending, Some('h'));
        assert_eq!(d.pinyin(), "ni'h");
        let d = decode_keys(x, "niu");
        assert_eq!(d.pinyin(), "ni'sh");

        // a lone zero-initial pending key is shown and decoded as itself (never empty pinyin)
        let d = decode_keys(x, "nio");
        assert_eq!(d.pinyin(), "ni'o");
        assert_eq!(d.preedit(), "ni'o");
        for k in ["a", "e", "o"] {
            let d = decode_keys(x, k);
            assert_eq!(d.pinyin(), k);
            assert_eq!(d.preedit(), k);
        }

        // invalid pair (`jz` = j + ou) is skipped leniently, the second key restarts
        let d = decode_keys(x, "jzni");
        assert_eq!(d.syllables, ["ni"]);
        // case-insensitive
        assert_eq!(decode_keys(x, "VS").syllables, ["zhong"]);
        // non-letters are ignored
        assert_eq!(decode_keys(x, "n1i").syllables, ["ni"]);
    }

    #[test]
    fn semicolon_only_valid_after_initial_in_microsoft() {
        let m = PinyinScheme::Microsoft;
        assert!(accepts_key(m, Some('p'), ';'));
        assert!(!accepts_key(m, None, ';'));
        assert!(!accepts_key(PinyinScheme::Xiaohe, Some('p'), ';'));
        assert!(accepts_key(m, Some('p'), 'n'));
        assert!(!accepts_key(m, Some('j'), 'b'));
        assert_eq!(decode_keys(m, "p;").syllables, ["ping"]);
    }
}
