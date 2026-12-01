//! Keyboard-layout conversion (fa <-> en), ported from `textfix.js`.
//!
//! Two Persian layouts are supported because Windows ships both and people switch
//! machines:
//! - `standard` — ISIRI 9147, the "Persian (Standard)" layout on Windows 10/11,
//!   macOS and Android Gboard. `m` = پ.
//! - `legacy` — the old Windows "Persian" layout. `m` = ئ and `\` = پ.
//!
//! The v3 desktop copy got this wrong in two ways that are worth naming so they do
//! not come back: it dropped the `H`/`C`/`?` shifted keys entirely (so `آ`, `ژ`, `؟`
//! were never produced) and it lowercased *every* character before lookup, which
//! turned a stray `H` into `ا`. Here the shifted keys are real entries and the
//! Caps-Lock fallback only applies to ASCII uppercase.

use std::collections::HashMap;

use crate::chars::{AR_DIGITS, FA_DIGITS, ZWNJ, is_ar_letter, is_latin_letter};

/// Which physical layout the wrong-looking text was typed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Standard,
    Legacy,
}

impl Layout {
    pub fn as_str(self) -> &'static str {
        match self {
            Layout::Standard => "standard",
            Layout::Legacy => "legacy",
        }
    }

    pub fn parse(s: &str) -> Option<Layout> {
        match s {
            "standard" => Some(Layout::Standard),
            "legacy" => Some(Layout::Legacy),
            _ => None,
        }
    }
}

impl Default for Layout {
    fn default() -> Self {
        Layout::Standard
    }
}

/// Which way to convert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    ToFa,
    ToEn,
}

impl Direction {
    pub fn as_str(self) -> &'static str {
        match self {
            Direction::ToFa => "toFa",
            Direction::ToEn => "toEn",
        }
    }
}

/// Caller intent: `auto` lets [`dominant_script`] decide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Auto,
    ToFa,
    ToEn,
}

impl Request {
    pub fn parse(s: &str) -> Request {
        match s {
            "toFa" => Request::ToFa,
            "toEn" => Request::ToEn,
            _ => Request::Auto,
        }
    }
}

/// Which script dominates a piece of text. `None` means neither does (digits,
/// punctuation, empty).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Fa,
    En,
}

/// Result of a layout conversion. `direction` is the direction actually applied,
/// or `None` when the input was empty and nothing was done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversion {
    pub text: String,
    pub direction: Option<Direction>,
}

/// US QWERTY key -> Persian character, shared by both layouts. Order is the
/// insertion order of `COMMON` in textfix.js, which decides the reverse map when a
/// Persian character could be produced by two keys.
const COMMON: &[(char, char)] = &[
    ('q', 'ض'),
    ('w', 'ص'),
    ('e', 'ث'),
    ('r', 'ق'),
    ('t', 'ف'),
    ('y', 'غ'),
    ('u', 'ع'),
    ('i', 'ه'),
    ('o', 'خ'),
    ('p', 'ح'),
    ('[', 'ج'),
    (']', 'چ'),
    ('a', 'ش'),
    ('s', 'س'),
    ('d', 'ی'),
    ('f', 'ب'),
    ('g', 'ل'),
    ('h', 'ا'),
    ('j', 'ت'),
    ('k', 'ن'),
    ('l', 'م'),
    (';', 'ک'),
    ('\'', 'گ'),
    ('z', 'ظ'),
    ('x', 'ط'),
    ('c', 'ز'),
    ('v', 'ر'),
    ('b', 'ذ'),
    ('n', 'د'),
    (',', 'و'),
    ('H', 'آ'),
    ('C', 'ژ'),
    ('?', '؟'),
];

/// The two layouts as (key, value) lists, in JS insertion order.
fn entries(layout: Layout) -> Vec<(char, char)> {
    let mut v: Vec<(char, char)> = COMMON.to_vec();
    match layout {
        // STANDARD = { ...COMMON, m: 'پ', M: 'ء', '\\': '\\' }
        Layout::Standard => v.extend([
            ('m', 'پ'),
            ('M', 'ء'),
            ('\\', '\\'),
        ]),
        // LEGACY = { ...COMMON, m: 'ئ', '\\': 'پ' }
        Layout::Legacy => v.extend([
            ('m', 'ئ'),
            ('\\', 'پ'),
        ]),
    }
    v
}

/// Both direction maps for a layout.
pub struct Maps {
    pub en2fa: HashMap<char, char>,
    pub fa2en: HashMap<char, char>,
}

pub fn maps(layout: Layout) -> Maps {
    let mut en2fa = HashMap::new();
    let mut fa2en: HashMap<char, char> = HashMap::new();

    for &(k, v) in &entries(layout) {
        en2fa.insert(k, v);
        // JS: if (!(v in fa2en) || k === k.toLowerCase()) fa2en[v] = k
        // Non-letters satisfy the lowercase test, so they can always (re)claim the key.
        let key_is_lower = k.to_lowercase().next() == Some(k);
        if !fa2en.contains_key(&v) || key_is_lower {
            fa2en.insert(v, k);
        }
    }

    // Arabic Yeh/Kaf also type back onto their Persian keys.
    fa2en.insert('\u{064A}', 'd'); // ي
    fa2en.insert('\u{0643}', ';'); // ك
    fa2en.insert('\u{0649}', 'd'); // ى

    for i in 0..10 {
        let fa = FA_DIGITS.chars().nth(i).unwrap();
        let ar = AR_DIGITS.chars().nth(i).unwrap();
        let ascii = char::from(b'0' + i as u8);
        fa2en.insert(fa, ascii);
        fa2en.insert(ar, ascii);
    }

    Maps { en2fa, fa2en }
}

/// `dominantScript(text)` -> `'fa' | 'en' | null`.
pub fn dominant_script(text: &str) -> Option<Script> {
    let (mut fa, mut en) = (0usize, 0usize);
    for c in text.chars() {
        if is_ar_letter(c) {
            fa += 1;
        } else if is_latin_letter(c) {
            en += 1;
        }
    }
    if fa == 0 && en == 0 {
        return None;
    }
    Some(if fa >= en { Script::Fa } else { Script::En })
}

/// Convert text typed with the wrong layout.
///
/// `Request::Auto` picks the *opposite* of the dominant script, matching v2:
/// Latin-dominant text is assumed to be Persian typed on an English layout.
pub fn convert_layout(text: &str, request: Request, layout: Layout) -> Conversion {
    if text.is_empty() {
        return Conversion { text: text.to_string(), direction: None };
    }
    let Maps { en2fa, fa2en } = maps(layout);
    let direction = match request {
        Request::ToFa => Direction::ToFa,
        Request::ToEn => Direction::ToEn,
        Request::Auto => {
            if dominant_script(text) == Some(Script::Fa) {
                Direction::ToEn
            } else {
                Direction::ToFa
            }
        }
    };

    let mut out = String::with_capacity(text.len());
    match direction {
        Direction::ToFa => {
            for ch in text.chars() {
                if let Some(&t) = en2fa.get(&ch) {
                    out.push(t);
                } else if ch.is_ascii_uppercase() {
                    // Caps Lock: the layout map only lists lowercase keys.
                    let lower = ch.to_ascii_lowercase();
                    match en2fa.get(&lower) {
                        Some(&t) => out.push(t),
                        None => out.push(ch),
                    }
                } else {
                    out.push(ch);
                }
            }
        }
        Direction::ToEn => {
            for ch in text.chars() {
                if let Some(&t) = fa2en.get(&ch) {
                    out.push(t);
                } else if ch == ZWNJ {
                    // A نیم‌فاصله has no single key; it becomes a space.
                    out.push(' ');
                } else {
                    out.push(ch);
                }
            }
        }
    }
    Conversion { text: out, direction: Some(direction) }
}

/// What kind of run a character belongs to, for [`find_run_before`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharClass {
    Fa,
    En,
    Neutral,
    Break,
}

/// `EN_KEYS`: every key of both layouts. `?`, `.`, `/` and `\` are excluded by the
/// caller because they appear in mixed-language punctuation constantly.
fn en_keys() -> HashMap<char, ()> {
    let mut m: HashMap<char, ()> = HashMap::new();
    for &(k, _) in &entries(Layout::Standard) {
        m.insert(k, ());
    }
    for &(k, _) in &entries(Layout::Legacy) {
        m.insert(k, ());
    }
    m
}

/// `charClass(ch)` from textfix.js.
pub fn char_class(ch: char) -> CharClass {
    thread_local! {
        static EN_KEYS: HashMap<char, ()> = en_keys();
    }
    if is_ar_letter(ch) || ch == ZWNJ {
        return CharClass::Fa;
    }
    if is_latin_letter(ch) || (EN_KEYS.with(|k| k.contains_key(&ch)) && !".?/\\".contains(ch)) {
        return CharClass::En;
    }
    if ch == '\n' || ch == '\r' {
        return CharClass::Break;
    }
    CharClass::Neutral
}

/// A homogeneous run of text ending at the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// Inclusive start, as a `char` index.
    pub start: usize,
    /// Exclusive end (the caret), as a `char` index.
    pub end: usize,
    pub script: Script,
}

impl Run {
    /// The run's own text. Always use this instead of `&text[start..end]`: those are
    /// character indices, and slicing a Persian string by them can land mid-codepoint.
    pub fn slice(&self, text: &str) -> String {
        text.chars().skip(self.start).take(self.end - self.start).collect()
    }
}

/// `findRunBefore(text, caret)`: the run just before the caret that was typed in one
/// layout, e.g. `"سلام lkdhl o,fd"` -> the Latin run. Used to convert only what the
/// user is currently typing instead of rewriting the whole field.
///
/// Offsets are `char` indices (the JS original counts UTF-16 units); callers that
/// work with UTF-16 must convert first.
pub fn find_run_before(text: &str, caret: usize) -> Option<Run> {
    let v: Vec<char> = text.chars().collect();
    let caret = caret.min(v.len());
    let mut i = caret;
    let mut script: Option<Script> = None;
    while i > 0 {
        let c = char_class(v[i - 1]);
        if c == CharClass::Break {
            break;
        }
        if c != CharClass::Neutral {
            let s = if c == CharClass::Fa { Script::Fa } else { Script::En };
            match script {
                None => script = Some(s),
                Some(prev) if prev != s => break,
                _ => {}
            }
        }
        i -= 1;
    }
    let mut start = i;
    while start < caret && char_class(v[start]) == CharClass::Neutral {
        start += 1;
    }
    script.map(|s| Run { start, end: caret, script: s })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_layout_maps_m_to_pe() {
        assert_eq!(convert_layout("m", Request::ToFa, Layout::Standard).text, "پ");
        assert_eq!(convert_layout("m", Request::ToFa, Layout::Legacy).text, "ئ");
    }

    #[test]
    fn shifted_keys_survive() {
        // The regression the v3 desktop copy introduced.
        assert_eq!(convert_layout("H", Request::ToFa, Layout::Standard).text, "آ");
        assert_eq!(convert_layout("C", Request::ToFa, Layout::Standard).text, "ژ");
        assert_eq!(convert_layout("?", Request::ToFa, Layout::Standard).text, "؟");
        assert_eq!(convert_layout("آ", Request::ToEn, Layout::Standard).text, "H");
        assert_eq!(convert_layout("ژ", Request::ToEn, Layout::Standard).text, "C");
    }

    #[test]
    fn caps_lock_falls_back_to_lowercase_key() {
        assert_eq!(convert_layout("S", Request::ToFa, Layout::Standard).text, "س");
        // 'H' is a real key of its own, so it must NOT fall through to 'h' -> 'ا'.
        assert_eq!(convert_layout("H", Request::ToFa, Layout::Standard).text, "آ");
    }

    #[test]
    fn auto_direction_matches_v2() {
        let r = convert_layout("sghl", Request::Auto, Layout::Standard);
        assert_eq!(r.direction, Some(Direction::ToFa));
        assert_eq!(r.text, "سلام");
        let r = convert_layout("سلام", Request::Auto, Layout::Standard);
        assert_eq!(r.direction, Some(Direction::ToEn));
        assert_eq!(r.text, "sghl");
    }

    #[test]
    fn empty_is_a_noop() {
        let r = convert_layout("", Request::Auto, Layout::Standard);
        assert_eq!(r.text, "");
        assert_eq!(r.direction, None);
    }

    #[test]
    fn to_en_turns_zwnj_into_space() {
        // م ی <ZWNJ> ت و ا ن م  ->  l d ' ' j , h k l
        assert_eq!(convert_layout("می‌توانم", Request::ToEn, Layout::Standard).text, "ld j,hkl");
    }

    #[test]
    fn digits_convert_back() {
        assert_eq!(convert_layout("۱۲۳", Request::ToEn, Layout::Standard).text, "123");
        assert_eq!(convert_layout("٤٥٦", Request::ToEn, Layout::Standard).text, "456");
    }

    #[test]
    fn run_before_finds_the_latin_tail() {
        let text = "سلام lkdhl o,fd";
        let caret = text.chars().count();
        let run = find_run_before(text, caret).expect("a run");
        assert_eq!(run.script, Script::En);
        assert_eq!(run.end, caret);
        // Run offsets are char indices, so read the text through Run::slice.
        assert_eq!(run.slice(text), "lkdhl o,fd");
    }

    #[test]
    fn run_before_stops_at_a_script_change() {
        let text = "abc سلام";
        let run = find_run_before(text, text.chars().count()).expect("a run");
        assert_eq!(run.script, Script::Fa);
    }

    #[test]
    fn run_before_is_line_bounded() {
        let text = "abc\ndef";
        let run = find_run_before(text, text.chars().count()).expect("a run");
        assert_eq!(run.start, 4);
    }
}
