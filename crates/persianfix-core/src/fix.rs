//! Persian proofreading, ported step-for-step from `fixPersian()` in textfix.js.
//!
//! The order of these steps is the contract. Two examples of why:
//! - kashida is stripped *before* the `W{2,}` suffix rules, because U+0640 is inside
//!   the W range and would otherwise glue a word's halves together and hide the suffix.
//! - the punctuation-spacing rules run before the ZWNJ rules, so `خانه ،های` reaches
//!   the suffix matcher already separated.
//!
//! Every rule is an explicit scan rather than a regex, for two reasons: the `regex`
//! crate has no lookahead, and the original relies on three lookaheads plus ordered
//! alternation. Writing them out makes each decision testable.

use crate::chars::{
    AR_DIGITS, FA_DIGITS, KASHIDA, ZWNJ, ar_to_fa_digit, has_ar_letter, in_word_context,
    is_ar_letter, is_js_space, is_latin_letter, is_word_char,
};

/// Whether Latin digits should also be converted to Persian digits at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DigitMode {
    /// Leave ASCII digits alone (the v2 default).
    #[default]
    Keep,
    /// `opts.digits === 'fa'` in v2: force Persian digits everywhere.
    Fa,
}

/// Options mirroring the v2 `fixPersian(text, opts)` shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FixOptions {
    pub digits: DigitMode,
}

impl FixOptions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_persian_digits() -> Self {
        FixOptions { digits: DigitMode::Fa }
    }
}

/// A fix pass plus what it changed, so callers can report a diff without rescanning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixResult {
    pub text: String,
    pub changed: bool,
    pub chars: usize,
    pub words: usize,
    /// How many rules actually rewrote something.
    ///
    /// Character-count deltas are useless as a headline number here: a نیم‌فاصله replaces
    /// a space, so a paragraph with three corrections is the same length before and after.
    /// The live Word test surfaced exactly that — `fixed (0 chars)` for a real fix. This
    /// counts rule firings instead, which is what a user reads as "what changed".
    pub corrections: usize,
}

impl FixResult {
    pub fn new(input: &str, opts: &FixOptions) -> Self {
        let (text, corrections) = fix_persian_counted(input, opts);
        let (chars, words) = stats(&text);
        FixResult { changed: text != input, text, chars, words, corrections }
    }
}

/// `fixPersian(text, opts)`.
pub fn fix_persian(text: &str, opts: &FixOptions) -> String {
    fix_persian_counted(text, opts).0
}

/// The same pass, reporting how many rules fired.
pub fn fix_persian_counted(text: &str, opts: &FixOptions) -> (String, usize) {
    if !has_ar_letter(text) {
        return (text.to_string(), 0);
    }
    // Each entry is a rule and its name, so the counter means something to the caller.
    type Step = (&'static str, fn(Vec<char>) -> Vec<char>);
    let steps: Vec<Step> = vec![
        ("letters", normalize_letters),
        ("kashida", strip_kashida),
        ("digits", arabic_digits_to_persian),
        ("zwnj", tidy_zwnj),
        ("spaces", collapse_spaces),
        ("comma", comma_after_word),
        ("semicolon", |v| simple_punct_after_word(v, ';', '؛')),
        ("question", |v| simple_punct_after_word(v, '?', '؟')),
        ("space-before-punct", drop_space_before_punct),
        ("space-after-punct", add_space_after_punct),
        ("space-after-open", drop_space_after_open),
        ("ellipsis", ellipsis),
        ("quotes", quotes_to_guillemets),
        ("prefix-zwnj", prefix_zwnj),
        ("suffix-zwnj", suffix_zwnj),
    ];

    let mut v: Vec<char> = text.chars().collect();
    let mut fired = 0usize;
    for (_, step) in &steps {
        let before: Vec<char> = v.clone();
        v = step(v);
        if v != before {
            fired += 1;
        }
    }

    let mut out: String = v.into_iter().collect();
    if opts.digits == DigitMode::Fa {
        let before = out.clone();
        out = to_persian_digits(&out);
        if out != before {
            fired += 1;
        }
    }
    (out, fired)
}

/// Arabic Yeh/Kaf -> Persian ی/ک.
fn normalize_letters(mut v: Vec<char>) -> Vec<char> {
    for c in v.iter_mut() {
        match *c {
            '\u{064A}' | '\u{0649}' => *c = '\u{06CC}', // ي ى -> ی
            '\u{0643}' => *c = '\u{06A9}',              // ك -> ک
            _ => {}
        }
    }
    v
}

/// `[.\u0640+] -> ''` — every kashida, including a single one.
fn strip_kashida(v: Vec<char>) -> Vec<char> {
    v.into_iter().filter(|&c| c != KASHIDA).collect()
}

/// `[٠-٩] -> ۰-۹`.
fn arabic_digits_to_persian(mut v: Vec<char>) -> Vec<char> {
    for c in v.iter_mut() {
        if let Some(fa) = ar_to_fa_digit(*c) {
            *c = fa;
        }
    }
    v
}

/// `\u200C{2,} -> \u200C`, then ` ?\u200C ? -> \u200C`.
///
/// The second rule consumes one optional space on each side, and JS `replace(g)`
/// continues after each match, so `a ZWNJ ZWNJ b` collapses to `aZWNJZWNJb` rather
/// than to `aZWNJb`. That quirk is preserved because the v2 tests pin it.
fn tidy_zwnj(v: Vec<char>) -> Vec<char> {
    // 1. collapse runs of two or more ZWNJ
    let mut collapsed: Vec<char> = Vec::with_capacity(v.len());
    let mut i = 0;
    while i < v.len() {
        if v[i] == ZWNJ {
            let mut j = i;
            while j < v.len() && v[j] == ZWNJ {
                j += 1;
            }
            collapsed.push(ZWNJ);
            i = j;
        } else {
            collapsed.push(v[i]);
            i += 1;
        }
    }

    // 2. remove a single space hugging either side of a ZWNJ
    let mut out: Vec<char> = Vec::with_capacity(collapsed.len());
    let n = collapsed.len();
    let mut i = 0;
    while i < n {
        if collapsed[i] == ZWNJ {
            // ` ?` before: only if it was emitted as the immediately previous char.
            if let Some(last) = out.last_mut() {
                if *last == ' ' {
                    *last = ZWNJ;
                    i += 1;
                    // ` ?` after
                    if i < n && collapsed[i] == ' ' {
                        i += 1;
                    }
                    continue;
                }
            }
            out.push(ZWNJ);
            i += 1;
            if i < n && collapsed[i] == ' ' {
                i += 1;
            }
            continue;
        }
        out.push(collapsed[i]);
        i += 1;
    }
    out
}

/// `[ \t]{2,} -> ' '`.
fn collapse_spaces(v: Vec<char>) -> Vec<char> {
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    let n = v.len();
    while i < n {
        if v[i] == ' ' || v[i] == '\t' {
            let mut j = i;
            while j < n && (v[j] == ' ' || v[j] == '\t') {
                j += 1;
            }
            if j - i >= 2 {
                out.push(' ');
            } else {
                out.extend(&v[i..j]);
            }
            i = j;
        } else {
            out.push(v[i]);
            i += 1;
        }
    }
    out
}

/// `(W) *,(?!\d) -> $1،` — an English comma stuck to a Persian word becomes `،`.
///
/// The negative lookahead is ASCII-only in JS, so a following Persian digit does not
/// suppress the conversion; only `0-9` does.
fn comma_after_word(v: Vec<char>) -> Vec<char> {
    punct_after_word(v, ',', '،', true)
}

/// `(W) *; -> $1؛` and `(W) *\? -> $1؟`.
fn simple_punct_after_word(v: Vec<char>, punct: char, repl: char) -> Vec<char> {
    punct_after_word(v, punct, repl, false)
}

fn punct_after_word(v: Vec<char>, punct: char, repl: char, block_before_digit: bool) -> Vec<char> {
    let n = v.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        if is_word_char(v[i]) && i + 1 < n {
            let mut j = i + 1;
            while j < n && v[j] == ' ' {
                j += 1;
            }
            if j < n && v[j] == punct {
                // JS `(?!\d)` is ASCII-only, so a following Persian digit does not
                // suppress the conversion. Keeping that literally.
                let blocked = block_before_digit && j + 1 < n && v[j + 1].is_ascii_digit();
                if !blocked {
                    out.push(v[i]);
                    out.push(repl);
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(v[i]);
        i += 1;
    }
    out
}

/// ` +([،؛؟!.:)\]»]) -> $1` — no space before closing punctuation.
fn drop_space_before_punct(v: Vec<char>) -> Vec<char> {
    const PUNCT: [char; 9] = ['،', '؛', '؟', '!', '.', ':', ')', ']', '»'];
    let n = v.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        if v[i] == ' ' {
            let mut j = i;
            while j < n && v[j] == ' ' {
                j += 1;
            }
            if j < n && PUNCT.contains(&v[j]) {
                out.push(v[j]);
                i = j + 1;
                continue;
            }
            out.extend(&v[i..j]);
            i = j;
            continue;
        }
        out.push(v[i]);
        i += 1;
    }
    out
}

/// `([،؛؟!])(?=W) -> $1 ` — one space after punctuation that runs into a word.
fn add_space_after_punct(v: Vec<char>) -> Vec<char> {
    const PUNCT: [char; 4] = ['،', '؛', '؟', '!'];
    let n = v.len();
    let mut out = Vec::with_capacity(n + 4);
    let mut i = 0;
    while i < n {
        out.push(v[i]);
        if PUNCT.contains(&v[i]) && i + 1 < n && is_word_char(v[i + 1]) {
            out.push(' ');
        }
        i += 1;
    }
    out
}

/// `([(\[«]) + -> $1` — no space inside an opening bracket.
fn drop_space_after_open(v: Vec<char>) -> Vec<char> {
    const OPEN: [char; 3] = ['(', '[', '«'];
    let n = v.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        if OPEN.contains(&v[i]) {
            let mut j = i + 1;
            while j < n && v[j] == ' ' {
                j += 1;
            }
            out.push(v[i]);
            if j > i + 1 {
                i = j;
            } else {
                i += 1;
            }
            continue;
        }
        out.push(v[i]);
        i += 1;
    }
    out
}

/// `\.{3,} -> …`
fn ellipsis(v: Vec<char>) -> Vec<char> {
    let mut out = Vec::with_capacity(v.len());
    let mut i = 0;
    let n = v.len();
    while i < n {
        if v[i] == '.' {
            let mut j = i;
            while j < n && v[j] == '.' {
                j += 1;
            }
            if j - i >= 3 {
                out.push('…');
            } else {
                out.extend(&v[i..j]);
            }
            i = j;
        } else {
            out.push(v[i]);
            i += 1;
        }
    }
    out
}

/// `"..." -> «...»`, only when the quoted run is Persian and has no Latin letters.
fn quotes_to_guillemets(v: Vec<char>) -> Vec<char> {
    let n = v.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        if v[i] == '"' {
            let mut j = i + 1;
            let mut closed = false;
            while j < n {
                if v[j] == '"' {
                    closed = true;
                    break;
                }
                if v[j] == '\n' {
                    break; // `[^"\n]` cannot cross a line
                }
                j += 1;
            }
            if closed {
                let inner = &v[i + 1..j];
                let persian = inner.iter().any(|&c| is_ar_letter(c));
                let latin = inner.iter().any(|&c| is_latin_letter(c));
                if persian && !latin {
                    out.push('«');
                    out.extend(inner);
                    out.push('»');
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(v[i]);
        i += 1;
    }
    out
}

/// `(^|[^L])(ن?می) (?=W{2,}) -> $1$2<ZWNJ>` — the verbal prefix.
///
/// JS backtracks the optional `ن`, and also re-tries `[^L]` after `^` fails at
/// position 0, so both branches are attempted here in the same order.
fn prefix_zwnj(v: Vec<char>) -> Vec<char> {
    let n = v.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        // Group 1 candidates: zero-width `^` (only at 0) then a single non-L char.
        let mut group1: Vec<(usize, usize)> = Vec::new(); // (start, consumed)
        if i == 0 {
            group1.push((i, 0));
        }
        if !in_word_context(v[i]) {
            group1.push((i, 1));
        }

        let mut done = false;
        for &(gstart, glen) in &group1 {
            let p = gstart + glen;
            // `ن?می`: try with ن first, then without.
            for pre in [true, false] {
                let mut q = p;
                if pre {
                    if q >= n || v[q] != '\u{0646}' {
                        continue;
                    }
                    q += 1;
                }
                if q + 1 >= n || v[q] != '\u{0645}' || v[q + 1] != '\u{06CC}' {
                    continue;
                }
                q += 2;
                // a single space, then at least two W chars
                if q >= n || v[q] != ' ' {
                    continue;
                }
                let mut w = q + 1;
                while w < n && is_word_char(v[w]) {
                    w += 1;
                }
                if w - (q + 1) < 2 {
                    continue;
                }
                out.extend(&v[gstart..gstart + glen]);
                if pre {
                    out.push('\u{0646}');
                }
                out.push('\u{0645}');
                out.push('\u{06CC}');
                out.push(ZWNJ);
                i = q + 1; // the space was consumed by the match
                done = true;
                break;
            }
            if done {
                break;
            }
        }
        if !done {
            out.push(v[i]);
            i += 1;
        }
    }
    out
}

/// The suffix list, in the exact order textfix.js tries them. Order is significant:
/// `ها` is attempted before `های`, and only the lookahead decides.
const SUFFIXES: [&str; 12] = [
    "ها", "های", "هایی", "هایم", "هایت", "هایش", "هایمان", "هایتان", "هایشان", "تر", "ترین", "تری",
];

/// `(W{2,}) (ها|…|تری)(?=$|[^L]) -> $1<ZWNJ>$2`
fn suffix_zwnj(v: Vec<char>) -> Vec<char> {
    let n = v.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        if is_word_char(v[i]) {
            // `W{2,}` is greedy; since U+0020 is not a W char, the maximal run is the
            // only one that can be followed by the literal space the rule needs.
            let mut j = i;
            while j < n && is_word_char(v[j]) {
                j += 1;
            }
            if j - i >= 2 && j < n && v[j] == ' ' {
                let s = j + 1;
                let mut hit: Option<(&'static str, usize)> = None;
                for suf in SUFFIXES.iter() {
                    let sc: Vec<char> = suf.chars().collect();
                    if s + sc.len() > n {
                        continue;
                    }
                    if !sc.iter().enumerate().all(|(k, c)| v[s + k] == *c) {
                        continue;
                    }
                    let after = s + sc.len();
                    // `(?=$|[^L])`
                    if after >= n || !in_word_context(v[after]) {
                        hit = Some((suf, after));
                        break;
                    }
                }
                if let Some((suf, after)) = hit {
                    out.extend(&v[i..j]);
                    out.push(ZWNJ);
                    out.extend(suf.chars());
                    i = after;
                    continue;
                }
            }
        }
        out.push(v[i]);
        i += 1;
    }
    out
}

/// `[0-9] -> ۰-۹` and `[٠-٩] -> ۰-۹`.
pub fn to_persian_digits(s: &str) -> String {
    s.chars()
        .map(|c| {
            if let Some(d) = c.to_digit(10) {
                if c.is_ascii_digit() {
                    return FA_DIGITS.chars().nth(d as usize).unwrap_or(c);
                }
            }
            ar_to_fa_digit(c).unwrap_or(c)
        })
        .collect()
}

/// `۰-۹`/`٠-٩` -> ASCII digits.
pub fn to_english_digits(s: &str) -> String {
    s.chars()
        .map(|c| {
            if let Some(i) = FA_DIGITS.chars().position(|x| x == c) {
                return char::from(b'0' + i as u8);
            }
            if let Some(i) = AR_DIGITS.chars().position(|x| x == c) {
                return char::from(b'0' + i as u8);
            }
            c
        })
        .collect()
}

/// `stats(t)`: character count and word count, where a word may contain ZWNJ.
///
/// `[^\s\u200C]+(?:\u200C[^\s\u200C]+)*` — so `می‌توانم` is one word and a leading
/// ZWNJ does not start one.
pub fn stats(t: &str) -> (usize, usize) {
    let v: Vec<char> = t.chars().collect();
    let n = v.len();
    let is_word = |c: char| !is_js_space(c) && c != ZWNJ;
    let mut words = 0;
    let mut i = 0;
    while i < n {
        if is_word(v[i]) {
            words += 1;
            while i < n && is_word(v[i]) {
                i += 1;
            }
            loop {
                if i < n && v[i] == ZWNJ && i + 1 < n && is_word(v[i + 1]) {
                    i += 1;
                    while i < n && is_word(v[i]) {
                        i += 1;
                    }
                } else {
                    break;
                }
            }
        } else {
            i += 1;
        }
    }
    (n, words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fx(s: &str) -> String {
        fix_persian(s, &FixOptions::default())
    }

    #[test]
    fn non_persian_is_untouched() {
        assert_eq!(fx("hello, world? 1... 2"), "hello, world? 1... 2");
        assert_eq!(fx(""), "");
    }

    #[test]
    fn arabic_letters_and_digits() {
        assert_eq!(fx("ي ك ١"), "ی ک ۱");
    }

    #[test]
    fn single_kashida_is_removed() {
        // The v3 core only handled doubled kashida; v2 removes all of it.
        assert_eq!(fx("خوبـه"), "خوبه");
        assert_eq!(fx("خوبــه"), "خوبه");
    }

    #[test]
    fn halfwidth_space_is_created() {
        assert_eq!(fx("خانه های بزرگ تر"), "خانه‌های بزرگ‌تر");
        assert_eq!(fx("نمی توانم"), "نمی‌توانم");
        assert_eq!(fx("می روم"), "می‌روم");
    }

    #[test]
    fn suffix_list_order() {
        // 'های' must win over 'ها' when the lookahead rules out the shorter form.
        assert_eq!(fx("خانه های من"), "خانه‌های من");
        assert_eq!(fx("بهترین ها"), "بهترین‌ها");
        // The rule inserts a نیم‌فاصله, it does not delete the space.
        assert_eq!(fx("زیبا تر از"), "زیبا‌تر از");
    }

    #[test]
    fn guillemets_only_for_persian_quotes() {
        assert_eq!(fx("کلمه \"مثال\" دیگر"), "کلمه «مثال» دیگر");
        assert_eq!(fx("say \"hello\" now"), "say \"hello\" now");
        assert_eq!(fx("mix \"سلام world\" x"), "mix \"سلام world\" x");
    }

    #[test]
    fn ellipsis() {
        assert_eq!(fx("صبر کن..."), "صبر کن…");
        assert_eq!(fx("دو نقطه.. آخر"), "دو نقطه.. آخر");
    }

    #[test]
    fn punctuation_spacing() {
        assert_eq!(fx("سلام،خوبی"), "سلام، خوبی");
        // A spaced English comma becomes `،` and then gains its trailing space.
        assert_eq!(fx("سلام ,خوبی"), "سلام، خوبی");
        assert_eq!(fx("سلام ، خوبی"), "سلام، خوبی");
        // Space inside the opening bracket goes; the one before `)` goes too.
        assert_eq!(fx(" ( سلام )"), " (سلام)");
        assert_eq!(fx("« سلام »"), "«سلام»");
    }

    #[test]
    fn comma_before_ascii_digit_is_left_alone() {
        assert_eq!(fx("عدد 1,234 است"), "عدد 1,234 است");
    }

    #[test]
    fn stray_zwnj_and_double_spaces() {
        assert_eq!(fx("سلام‌‌دنیا"), "سلام‌دنیا");
        assert_eq!(fx("سلام ‌دنیا"), "سلام‌دنیا");
        assert_eq!(fx("خانه  بزرگ"), "خانه بزرگ");
    }

    #[test]
    fn digit_modes() {
        assert_eq!(to_persian_digits("123"), "۱۲۳");
        assert_eq!(to_persian_digits("٤٥"), "۴۵");
        assert_eq!(to_english_digits("۱۲۳"), "123");
        assert_eq!(to_english_digits("٤٥"), "45");
        assert_eq!(
            fix_persian("سلام 12", &FixOptions::with_persian_digits()),
            "سلام ۱۲"
        );
        assert_eq!(fix_persian("سلام 12", &FixOptions::default()), "سلام 12");
    }

    #[test]
    fn stats_counts_zwnj_words_as_one() {
        assert_eq!(stats("می‌توانم"), (8, 1));
        assert_eq!(stats("سلام دنیا"), (9, 2));
        assert_eq!(stats(""), (0, 0));
        // A word cannot *start* with ZWNJ, matching the JS pattern.
        assert_eq!(stats("‌سلام"), (5, 1));
    }

    #[test]
    fn idempotent() {
        let a = "خانه های بزرگ تر ، با \"مثال\"...";
        let once = fx(a);
        assert_eq!(fx(&once), once, "fixing twice must not drift");
    }
}
