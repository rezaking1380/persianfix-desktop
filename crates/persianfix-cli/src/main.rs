//! PersianFix CLI.
//!
//! Unlike the v3 CLI this one does not silently swallow the input encoding: on
//! Windows `stdin` is *not* UTF-8 when piped from PowerShell 5.1, which is exactly
//! how the v3 comparisons produced mojibake. Bytes are read and decoded explicitly,
//! and output is written as UTF-8 with no BOM.

use std::io::{Read, Write};
use std::process::ExitCode;

use persianfix_core::detect;
use persianfix_core::fix_persian;
use persianfix_core::layout::{Layout, Request};
use persianfix_core::{convert_layout, stats, DigitMode, FixOptions};

const USAGE: &str = r#"PersianFix — Persian typography engine

Usage:
  persianfix fix [options] [FILE]            proofread text (stdin or FILE)
  persianfix convert [auto|toFa|toEn] [options] [FILE]
  persianfix stats [FILE]
  persianfix font <font-family>              classify a CSS font stack
  persianfix parity IN.tsv OUT.tsv           replay a case file through the engine
  persianfix selftest                        run the built-in behaviour checks

parity reads tab-separated records `op<TAB>a<TAB>b<TAB>text` (with \t and \n escaped)
and writes them back with the engine result appended. tools/parity uses it to diff
this Rust engine against the original v2 JavaScript, so the port can be proven
instead of asserted.

fix options:
  --persian-digits     also turn ASCII digits into Persian digits
  --json               emit {"text":...,"changed":...,"chars":...,"words":...}

convert options:
  --layout standard|legacy                   keyboard layout (default: standard)
"#;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("help");
    let rest = &args[1..];

    let result = match cmd {
        "fix" => run_fix(rest),
        "convert" => run_convert(rest),
        "stats" => run_stats(rest),
        "font" => run_font(rest),
        "parity" => run_parity(rest),
        "selftest" => run_selftest(),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(0)
        }
        other => Err(format!("unknown command: {other}\n\n{USAGE}")),
    };

    match result {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("persianfix: {e}");
            ExitCode::from(2)
        }
    }
}

/// Split args into flags, positional values, and an optional input file.
struct Parsed {
    flags: Vec<String>,
    positional: Vec<String>,
}

fn parse(args: &[String]) -> Parsed {
    let mut flags = Vec::new();
    let mut positional = Vec::new();
    for a in args {
        if a.starts_with("--") {
            flags.push(a.clone());
        } else {
            positional.push(a.clone());
        }
    }
    Parsed { flags, positional }
}

/// Read input as UTF-8: from FILE when given, otherwise from stdin as raw bytes.
fn read_input(positional: &[String]) -> std::io::Result<String> {
    if let Some(path) = positional.first() {
        let bytes = std::fs::read(path)?;
        return Ok(decode(&bytes));
    }
    let mut buf = Vec::new();
    std::io::stdin().lock().read_to_end(&mut buf)?;
    Ok(decode(&buf))
}

/// Tolerate a UTF-8 BOM; fall back to the Windows codepage so piped PowerShell text
/// still means something instead of turning into replacement characters.
fn decode(bytes: &[u8]) -> String {
    let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(bytes);
    match std::str::from_utf8(body) {
        Ok(s) => s.to_string(),
        Err(_) => {
            // Without a dependency we cannot map an arbitrary codepage; the closest
            // lossless-for-ASCII fallback is latin-1, which keeps Persian text that
            // arrived as UTF-8-but-flagged-invalid from being dropped entirely.
            body.iter().map(|&b| b as char).collect()
        }
    }
}

fn emit(s: &str) {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(s.as_bytes());
    let _ = out.flush();
}

fn run_fix(args: &[String]) -> Result<i32, String> {
    let p = parse(args);
    let opts = FixOptions {
        digits: if p.flags.iter().any(|f| f == "--persian-digits") { DigitMode::Fa } else { DigitMode::Keep },
    };
    let input = read_input(&p.positional).map_err(|e| e.to_string())?;
    let result = persianfix_core::fix_text(&input, &opts);
    if p.flags.iter().any(|f| f == "--json") {
        emit(&format!(
            "{{\"text\":{},\"changed\":{},\"corrections\":{},\"chars\":{},\"words\":{}}}\n",
            json_str(&result.text),
            result.changed,
            result.corrections,
            result.chars,
            result.words
        ));
    } else {
        emit(&result.text);
    }
    Ok(0)
}

fn run_convert(args: &[String]) -> Result<i32, String> {
    let p = parse(args);
    let request = p
        .positional
        .first()
        .map(|s| Request::parse(s))
        .unwrap_or(Request::Auto);
    let layout = p
        .flags
        .iter()
        .position(|f| f == "--layout")
        .and_then(|i| p.flags.get(i + 1))
        .and_then(|s| Layout::parse(s))
        // `--layout legacy` arrives as two tokens only if the caller passes them
        // separately; a bare positional after the flags is also accepted.
        .or_else(|| {
            p.positional
                .iter()
                .find_map(|s| Layout::parse(s))
        })
        .unwrap_or_default();
    // `--layout legacy` style: the value may have landed in positional instead.
    let layout = if p.flags.iter().any(|f| f == "--layout=legacy") {
        Layout::Legacy
    } else {
        layout
    };
    let files: Vec<String> = p
        .positional
        .iter()
        .filter(|s| Layout::parse(s).is_none() && !matches!(s.as_str(), "auto" | "toFa" | "toEn"))
        .cloned()
        .collect();
    let input = read_input(&files).map_err(|e| e.to_string())?;
    let conv = convert_layout(&input, request, layout);
    emit(&conv.text);
    Ok(0)
}

fn run_stats(args: &[String]) -> Result<i32, String> {
    let p = parse(args);
    let input = read_input(&p.positional).map_err(|e| e.to_string())?;
    let (chars, words) = stats(&input);
    emit(&format!("chars={chars} words={words}\n"));
    Ok(0)
}

fn run_font(args: &[String]) -> Result<i32, String> {
    let stack = args.join(", ");
    if stack.trim().is_empty() {
        return Err("usage: persianfix font <font-family>".into());
    }
    let class = match detect::classify_family(&stack) {
        detect::FontClass::Icon => "icon",
        detect::FontClass::Mono => "mono",
        detect::FontClass::Persian => "persian",
        detect::FontClass::Text => "text",
    };
    emit(&format!("{class}\n"));
    Ok(0)
}

/// Replay `op<TAB>a<TAB>b<TAB>text` records through the engine.
///
/// The escaping convention matches `tools/parity/gen.mjs`, which is what lets the
/// same case file drive both the JavaScript original and this port.
fn run_parity(args: &[String]) -> Result<i32, String> {
    let (inp, outp) = match (args.first(), args.get(1)) {
        (Some(a), Some(b)) => (a.clone(), b.clone()),
        _ => return Err("usage: persianfix parity IN.tsv OUT.tsv".into()),
    };
    let raw = std::fs::read(&inp).map_err(|e| format!("{inp}: {e}"))?;
    let body = raw.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&raw[..]);
    let text = std::str::from_utf8(body).map_err(|e| format!("{inp}: not UTF-8: {e}"))?;

    let mut out = String::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut it = line.splitn(4, '\t');
        let op = it.next().unwrap_or("");
        let a = it.next().unwrap_or("");
        let b = it.next().unwrap_or("");
        let raw_text = it.next().unwrap_or("");
        let input = unescape(raw_text);

        let result = match op {
            "fix" => {
                let opts = FixOptions {
                    digits: if a == "fa" { DigitMode::Fa } else { DigitMode::Keep },
                };
                fix_persian(&input, &opts)
            }
            "convert" => convert_layout(&input, Request::parse(a), Layout::parse(b).unwrap_or_default()).text,
            "direction" => {
                let c = convert_layout(&input, Request::parse(a), Layout::parse(b).unwrap_or_default());
                match c.direction {
                    Some(d) => d.as_str().to_string(),
                    None => "null".to_string(),
                }
            }
            "stats" => {
                let (c, w) = stats(&input);
                format!("{c},{w}")
            }
            "dominant" => match persianfix_core::dominant_script(&input) {
                Some(persianfix_core::Script::Fa) => "fa".to_string(),
                Some(persianfix_core::Script::En) => "en".to_string(),
                None => "null".to_string(),
            },
            other => return Err(format!("unknown parity op: {other}")),
        };
        out.push_str(&format!("{op}\t{a}\t{b}\t{raw_text}\t{}\n", escape(&result)));
    }
    std::fs::write(&outp, out.as_bytes()).map_err(|e| format!("{outp}: {e}"))?;
    Ok(0)
}

fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\\' => o.push_str("\\\\"),
            c => o.push(c),
        }
    }
    o
}

fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('t') => o.push('\t'),
            Some('n') => o.push('\n'),
            Some('r') => o.push('\r'),
            Some('\\') => o.push('\\'),
            Some(other) => o.push(other),
            None => o.push('\\'),
        }
    }
    o
}

/// A tiny self-check so a shipped binary can prove the engine behaves, without the
/// caller having to run `cargo test` on the target machine.
fn run_selftest() -> Result<i32, String> {
    let cases: &[(&str, &str)] = &[
        ("خانه های بزرگ تر", "خانه‌های بزرگ‌تر"),
        ("نمی توانم", "نمی‌توانم"),
        ("خوبـه", "خوبه"),
        ("سلام،خوبی", "سلام، خوبی"),
        ("کلمه \"مثال\" دیگر", "کلمه «مثال» دیگر"),
        ("صبر کن...", "صبر کن…"),
    ];
    let mut bad = 0;
    for (input, want) in cases {
        let got = fix_persian(input, &FixOptions::default());
        if got != *want {
            eprintln!("FAIL  {input}\n  want: {want}\n   got: {got}");
            bad += 1;
        }
    }
    let layout_cases: &[(&str, &str, Layout)] = &[
        ("sghl", "سلام", Layout::Standard),
        ("H", "آ", Layout::Standard),
        ("C", "ژ", Layout::Standard),
        ("m", "پ", Layout::Standard),
        ("m", "ئ", Layout::Legacy),
    ];
    for (input, want, lay) in layout_cases {
        let got = convert_layout(input, Request::ToFa, *lay).text;
        if got != *want {
            eprintln!("FAIL  {input} ({lay:?})\n  want: {want}\n   got: {got}");
            bad += 1;
        }
    }
    if bad == 0 {
        emit(&format!("selftest: ok ({} checks)\n", cases.len() + layout_cases.len()));
        Ok(0)
    } else {
        Err(format!("{bad} checks failed"))
    }
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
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
    out.push('"');
    out
}
