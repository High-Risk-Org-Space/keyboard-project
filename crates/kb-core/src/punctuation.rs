//! ASCII-to-Chinese punctuation mapping with decimal and quote context rules.

/// Stateful EN/ZH punctuation mapper with auto-context (e.g. `3.14` stays `.`).
#[derive(Debug, Clone, Default)]
pub struct PunctuationMapper {
    double_quote_open: bool,
    single_quote_open: bool,
}

impl PunctuationMapper {
    /// Create a mapper with all quotes closed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget open-quote state (e.g. after focus change).
    pub fn reset_quotes(&mut self) {
        self.double_quote_open = false;
        self.single_quote_open = false;
    }

    /// Map an ASCII punctuation character to its Chinese counterpart when in ZH mode,
    /// respecting preceding context (e.g., ASCII digits keep `.` and `:`).
    pub fn map_char(&mut self, c: char, prev_char: Option<char>) -> Option<&'static str> {
        let prev_is_digit = prev_char.is_some_and(|p| p.is_ascii_digit());

        match c {
            ',' => Some("，"),
            '.' => {
                if prev_is_digit {
                    Some(".")
                } else {
                    Some("。")
                }
            }
            '?' => Some("？"),
            '!' => Some("！"),
            ':' => {
                if prev_is_digit {
                    Some(":")
                } else {
                    Some("：")
                }
            }
            ';' => Some("；"),
            '(' => Some("（"),
            ')' => Some("）"),
            '[' => Some("【"),
            ']' => Some("】"),
            '<' => Some("《"),
            '>' => Some("》"),
            '\\' => Some("、"),
            '^' => Some("……"),
            '_' => Some("——"),
            '~' => Some("～"),
            '$' => Some("￥"),
            '"' => {
                self.double_quote_open = !self.double_quote_open;
                if self.double_quote_open {
                    Some("“")
                } else {
                    Some("”")
                }
            }
            '\'' => {
                self.single_quote_open = !self.single_quote_open;
                if self.single_quote_open {
                    Some("‘")
                } else {
                    Some("’")
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_basic_punctuation() {
        let mut m = PunctuationMapper::new();
        for (c, z) in [
            (',', "，"),
            ('.', "。"),
            ('?', "？"),
            ('!', "！"),
            (':', "："),
            (';', "；"),
            ('(', "（"),
            (')', "）"),
            ('<', "《"),
            ('>', "》"),
            ('\\', "、"),
            ('^', "……"),
            ('_', "——"),
        ] {
            assert_eq!(m.map_char(c, None), Some(z), "{c}");
        }
    }

    #[test]
    fn digits_keep_ascii_dot_and_colon() {
        let mut m = PunctuationMapper::new();
        assert_eq!(m.map_char('.', Some('3')), Some("."));
        assert_eq!(m.map_char(':', Some('1')), Some(":"));
        assert_eq!(m.map_char('.', Some('a')), Some("。"));
        assert_eq!(m.map_char(':', Some('好')), Some("："));
        // Commas are not context-sensitive.
        assert_eq!(m.map_char(',', Some('3')), Some("，"));
    }

    #[test]
    fn quotes_alternate_and_reset() {
        let mut m = PunctuationMapper::new();
        assert_eq!(m.map_char('"', None), Some("“"));
        assert_eq!(m.map_char('"', None), Some("”"));
        assert_eq!(m.map_char('"', None), Some("“"));
        assert_eq!(m.map_char('\'', None), Some("‘"));
        // Double and single quote state are independent.
        assert_eq!(m.map_char('"', None), Some("”"));
        assert_eq!(m.map_char('\'', None), Some("’"));
        m.map_char('"', None);
        m.map_char('\'', None);
        m.reset_quotes();
        assert_eq!(m.map_char('"', None), Some("“"));
        assert_eq!(m.map_char('\'', None), Some("‘"));
    }

    #[test]
    fn unmapped_chars_return_none() {
        let mut m = PunctuationMapper::new();
        for c in ['a', 'Z', '5', ' ', '好', '@'] {
            assert_eq!(m.map_char(c, None), None, "{c:?}");
        }
    }

    #[test]
    fn maps_brackets_tilde_and_currency() {
        let mut m = PunctuationMapper::new();
        for (c, z) in [('[', "【"), (']', "】"), ('~', "～"), ('$', "￥")] {
            assert_eq!(m.map_char(c, None), Some(z), "{c}");
        }
        // Non-quote mappings never disturb quote state.
        assert_eq!(m.map_char('"', None), Some("“"));
    }
}
