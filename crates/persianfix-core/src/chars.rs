//! Character classes, transcribed from the regex literals in `textfix.js` / `detect.js`.
//!
//! Keeping them in one place matters: the v3 core had the same ranges written four
//! times with three different results, and the differences were silent.

/// Persian digits ۰-۹.
pub const FA_DIGITS: &str = "۰۱۲۳۴۵۶۷۸۹";
/// Arabic-Indic digits ٠-٩.
pub const AR_DIGITS: &str = "٠١٢٣٤٥٦٧٨٩";
/// Zero-width non-joiner — نیم‌فاصله.
pub const ZWNJ: char = '\u{200C}';
/// Kashida (تطویل), the elongation stroke that must never survive into text.
pub const KASHIDA: char = '\u{0640}';

/// `AR_LETTER` in textfix.js: the Arabic block plus its supplements and presentation forms.
#[inline]
pub fn is_ar_letter(c: char) -> bool {
    matches!(
        c,
        '\u{0600}'..='\u{06FF}'
            | '\u{0750}'..='\u{077F}'
            | '\u{08A0}'..='\u{08FF}'
            | '\u{FB50}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFF}'
    )
}

/// `RTL_REGEX` in detect.js: any right-to-left script, Hebrew included.
#[inline]
pub fn is_rtl_char(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

/// `LATIN_LETTER` is ASCII-only in v2 (`/[A-Za-z]/`), so accented Latin letters are
/// neutral to the layout logic. Preserved deliberately.
#[inline]
pub fn is_latin_letter(c: char) -> bool {
    c.is_ascii_alphabetic()
}

/// `W` in textfix.js — a character that can be part of a Persian word.
///
/// The original also lists `\u06A9\u06AF\u06CC\u067E\u0686\u0698` individually. All six
/// already fall inside `066E..=06D3`, so they are recorded here rather than repeated
/// as unreachable patterns — the resulting set is identical.
#[inline]
pub fn is_word_char(c: char) -> bool {
    matches!(
        c,
        '\u{0621}'..='\u{064A}'
            | '\u{0660}'..='\u{0669}'
            | '\u{066E}'..='\u{06D3}' // پ چ ژ ک ی گ
            | '\u{06F0}'..='\u{06F9}'
    )
}

/// `L` in textfix.js — Persian/Arabic block *plus* ZWNJ. Used for the "is this still
/// inside the word" lookaheads.
#[inline]
pub fn in_word_context(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}') || c == ZWNJ
}

/// JS `\s` (the set used by `[^\s\u200C]` in `stats`). ZWNJ is *not* whitespace in JS.
#[inline]
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n'
            | '\u{000B}'
            | '\u{000C}'
            | '\r'
            | ' '
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

#[inline]
pub fn has_ar_letter(s: &str) -> bool {
    s.chars().any(is_ar_letter)
}

/// `FA_DIGITS[AR_DIGITS.indexOf(d)]` for an Arabic-Indic digit.
#[inline]
pub fn ar_to_fa_digit(c: char) -> Option<char> {
    AR_DIGITS.chars().position(|x| x == c).and_then(|i| FA_DIGITS.chars().nth(i))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kashida_counts_as_a_word_char() {
        // U+0640 falls inside W's 0621..=064A range, so an untreated kashida would
        // glue two halves of a word together and defeat the `W{2,}` suffix rules.
        // That is exactly why textfix.js strips kashida *before* any W-class rule
        // runs, and why the step order in fix.rs is load-bearing.
        assert!(is_word_char(KASHIDA));
        assert!(!is_word_char(ZWNJ));
        assert!(in_word_context(ZWNJ));
    }

    #[test]
    fn digit_maps_round_trip() {
        assert_eq!(ar_to_fa_digit('٣'), Some('۳'));
        assert_eq!(ar_to_fa_digit('3'), None);
    }

    #[test]
    fn js_space_set_matches_expectations() {
        assert!(is_js_space('\u{00A0}'));
        assert!(!is_js_space(ZWNJ));
        assert!(!is_js_space('\u{200D}'));
    }
}
