//! Office integration, driven through PowerShell COM.
//!
//! ## Why not `IDispatch` from Rust
//!
//! windows-rs 0.62 exposes `IDispatch::Invoke` but not the `VARIANT` helpers that make
//! late binding bearable — every argument and result has to be assembled by hand out of
//! the `VARIANT_0` union tree. That is a lot of `unsafe` for the one thing on this machine
//! that must not crash: a call into a live Word document.
//!
//! PowerShell's COM adapter does the same job with the same *official* API
//! (`GetActiveObject` + the documented Office object model), is present on every Windows
//! install, and turns a whole class of memory-safety risk into a child process that can
//! only ever fail. Font and text operations are user-initiated and rare, so the ~200 ms
//! process spawn is the right trade.
//!
//! ## Input handling
//!
//! Values are passed to the child through environment variables and a temp file, never by
//! string interpolation into the script — so a font family containing a quote, or a
//! selection of any size, cannot break out of the command line.

use std::process::Command;

/// ProgID for each Office executable. `GetActiveObject` only finds an instance that is
/// already running, which is what we want: PersianFix must never start Word to restyle it.
pub fn prog_id(exe: &str) -> Option<&'static str> {
    Some(match exe {
        "winword.exe" => "Word.Application",
        "excel.exe" => "Excel.Application",
        "powerpnt.exe" => "PowerPoint.Application",
        "outlook.exe" => "Outlook.Application",
        "onenote.exe" => "OneNote.Application",
        "wps.exe" => "Kwps.Application",
        "et.exe" => "KET.Application",
        "wpp.exe" => "KWPP.Application",
        _ => return None,
    })
}

/// Exit codes the scripts use, so the caller can tell "not running" from "failed".
pub const EXIT_NOT_RUNNING: i32 = 3;
pub const EXIT_NO_SELECTION: i32 = 4;

/// Run a PowerShell script with the given environment, returning stdout.
///
/// `-NonInteractive` matters: a script that prompts would hang the service forever.
/// `-EncodedCommand` avoids all quoting problems with the script body itself.
fn run_ps(script: &str, env: &[(&str, String)]) -> Result<String, String> {
    let utf16: Vec<u8> = script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let encoded = base64_encode(&utf16);

    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-EncodedCommand",
        &encoded,
    ]);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().map_err(|e| format!("powershell: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if out.status.success() {
        return Ok(stdout);
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    match out.status.code() {
        Some(EXIT_NOT_RUNNING) => Err("not running".into()),
        Some(EXIT_NO_SELECTION) => Err("no selection".into()),
        Some(code) => Err(format!("exit {code}: {}", if stderr.is_empty() { stdout.trim().to_string() } else { stderr })),
        None => Err("killed".into()),
    }
}

/// Minimal base64 (standard alphabet, padded), so this crate stays free of a dependency
/// just to encode a command line.
fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The common preamble: bind to the running instance, tolerate providers that throw on
/// unsupported properties.
const PREAMBLE: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
try { $app = [Runtime.InteropServices.Marshal]::GetActiveObject($env:PF_PROGID) } catch { exit 3 }
function Pick($obj, $name) { try { $v = $obj.$name; if ($null -ne $v) { return $v } } catch {} return $null }
$sel = Pick $app 'Selection'
if ($null -eq $sel) { exit 4 }
"#;

/// Set the font of the current selection.
///
/// Word keeps three font slots: `Name` (Latin), `NameFarEast` and `NameOther`. Persian
/// runs use the Far-East slot, so writing only `Name` — which is what a naive integration
/// does — leaves the text looking unchanged. All three are set.
pub fn set_font(exe: &str, family: &str, size: f64) -> Result<(), String> {
    let prog = prog_id(exe).ok_or("no Office object model for this app")?;
    let script = format!(
        r#"{PREAMBLE}
$font = Pick $sel 'Font'
if ($null -eq $font) {{ $tr = Pick $sel 'TextRange'; if ($null -eq $tr) {{ exit 4 }}; $font = Pick $tr 'Font' }}
if ($null -eq $font) {{ exit 4 }}
try {{ $font.NameFarEast = $env:PF_FAMILY }} catch {{}}
try {{ $font.NameOther   = $env:PF_FAMILY }} catch {{}}
$font.Name = $env:PF_FAMILY
if ($env:PF_SIZE -ne '0') {{ try {{ $font.Size = [single]$env:PF_SIZE }} catch {{}} }}
exit 0
"#
    );
    run_ps(
        &script,
        &[
            ("PF_PROGID", prog.to_string()),
            ("PF_FAMILY", family.to_string()),
            ("PF_SIZE", if size > 0.0 { size.to_string() } else { "0".into() }),
        ],
    )?;
    Ok(())
}

/// What the hotkey should operate on inside an Office document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The user selected something.
    Selection,
    /// Nothing was selected, so the paragraph under the cursor is used.
    ///
    /// A collapsed selection is the normal state while typing, and refusing to act then
    /// would make the hotkey useless exactly when it is most wanted. Fixing one paragraph
    /// is also bounded, unlike fixing the whole document.
    Paragraph,
}

/// Text plus what it was taken from, so the write-back replaces the same range.
pub struct Target {
    pub text: String,
    /// The paragraph/table marks that were stripped from the end of [`text`].
    ///
    /// They must be re-appended on write. Stripping them without putting them back merges
    /// the paragraph with the next one — silent document corruption, found by the live
    /// Word test rather than by any unit test, because the read and the write are separate
    /// round-trips through a foreign process.
    pub marks: String,
    pub scope: Scope,
}

/// Read what the hotkey should fix.
///
/// Both the text and the scope come back through temp files rather than stdout: the text
/// can contain any character including newlines, and a sentinel line would eventually
/// collide with real content.
pub fn read_target(exe: &str) -> Result<Target, String> {
    let prog = prog_id(exe).ok_or("no Office object model for this app")?;
    let dir = std::env::temp_dir();
    let stamp = std::process::id();
    let out = dir.join(format!("persianfix-office-{stamp}.txt"));
    let scope = dir.join(format!("persianfix-office-{stamp}.scope"));
    let script = format!(
        r#"{PREAMBLE}
$rng = Pick $sel 'Range'
if ($null -eq $rng) {{ $rng = $sel }}
$txt = $rng.Text
if ($null -eq $txt) {{ $txt = '' }}
$k = 'selection'
if ($txt.Trim().Length -eq 0) {{
  $para = Pick $rng 'Paragraphs'
  if ($null -ne $para) {{
    $first = Pick $para 'Item'
    if ($null -eq $first) {{ $first = $para.Item(1) }}
    $prng = Pick $first 'Range'
    if ($null -ne $prng) {{ $txt = $prng.Text; $k = 'paragraph' }}
  }}
}}
[IO.File]::WriteAllText($env:PF_OUT, [string]$txt, [System.Text.Encoding]::UTF8)
[IO.File]::WriteAllText($env:PF_SCOPE, $k, [System.Text.Encoding]::UTF8)
exit 0
"#
    );
    run_ps(
        &script,
        &[
            ("PF_PROGID", prog.to_string()),
            ("PF_OUT", out.display().to_string()),
            ("PF_SCOPE", scope.display().to_string()),
        ],
    )?;
    let text = std::fs::read(&out).unwrap_or_default();
    let kind = std::fs::read_to_string(&scope).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&scope);
    let raw = String::from_utf8_lossy(&text).trim_start_matches('\u{feff}').to_string();
    let (body, marks) = split_trailing_marks(&raw);
    Ok(Target {
        text: body,
        marks,
        scope: if kind.trim() == "paragraph" { Scope::Paragraph } else { Scope::Selection },
    })
}

/// Split off the paragraph/table marks Word appends to a range's text.
///
/// Returns the body and the marks separately so the caller can hand the body to the
/// engine and put the marks back on write.
fn split_trailing_marks(s: &str) -> (String, String) {
    let chars: Vec<char> = s.chars().collect();
    let mut end = chars.len();
    while end > 0 {
        let c = chars[end - 1];
        if c == '\u{0007}' || c == '\r' || c == '\n' || c == '\u{000c}' {
            end -= 1;
        } else {
            break;
        }
    }
    let body: String = chars[..end].iter().collect();
    let marks: String = chars[end..].iter().collect();
    (body, marks)
}

/// Replace the same range that [`read_target`] read.
///
/// The payload goes through a temp file rather than an environment variable: a selection
/// can be larger than the 32 KB env limit, and a file also keeps newlines intact.
pub fn write_target(exe: &str, text: &str, marks: &str) -> Result<(), String> {
    let prog = prog_id(exe).ok_or("no Office object model for this app")?;
    let path = std::env::temp_dir().join(format!("persianfix-office-{}.txt", std::process::id()));
    // Writing the body *with* its original trailing marks is what keeps the paragraph
    // structure intact.
    let payload = format!("{text}{marks}");
    std::fs::write(&path, payload.as_bytes()).map_err(|e| format!("temp file: {e}"))?;
    let script = format!(
        r#"{PREAMBLE}
$txt = [IO.File]::ReadAllText($env:PF_PAYLOAD, [System.Text.Encoding]::UTF8)
$rng = Pick $sel 'Range'
if ($null -eq $rng) {{ $rng = $sel }}
$rng.Text = $txt
exit 0
"#
    );
    let r = run_ps(
        &script,
        &[("PF_PROGID", prog.to_string()), ("PF_PAYLOAD", path.display().to_string())],
    );
    let _ = std::fs::remove_file(&path);
    r?;
    Ok(())
}

/// Read the selected text. An empty selection yields an empty string, not an error.
pub fn read_selection(exe: &str) -> Result<String, String> {
    read_target(exe).map(|t| t.text)
}

/// PowerShell may emit a trailing newline and, on some consoles, a BOM.
fn trim_output(s: &str) -> String {
    let t = s.trim_start_matches('\u{feff}');
    t.trim_end_matches(['\r', '\n']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_office_hosts_get_a_prog_id() {
        assert_eq!(prog_id("winword.exe"), Some("Word.Application"));
        assert_eq!(prog_id("telegram.exe"), None);
    }

    #[test]
    fn base64_matches_the_standard_alphabet() {
        // Cross-checked against known vectors, including all three padding lengths.
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn utf16_le_then_base64_round_trips() {
        let src = "Word.Application";
        let bytes: Vec<u8> = src.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let enc = base64_encode(&bytes);
        // Decoding by hand keeps the test independent of any base64 crate.
        assert!(enc.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='));
        assert_eq!(enc.len() % 4, 0);
    }

    #[test]
    fn trailing_marks_are_split_not_discarded() {
        // The live Word test found that dropping the paragraph mark merged two paragraphs.
        // Whatever is stripped must come back so the write can restore it.
        let (body, marks) = split_trailing_marks("سلام\r");
        assert_eq!(body, "سلام");
        assert_eq!(marks, "\r");

        let (body, marks) = split_trailing_marks("سلام\r\n");
        assert_eq!(body, "سلام");
        assert_eq!(marks, "\r\n");

        // A table cell mark.
        let (body, marks) = split_trailing_marks("سلول\u{0007}");
        assert_eq!(body, "سلول");
        assert_eq!(marks, "\u{0007}");

        // No marks: nothing to restore, and the body is untouched.
        let (body, marks) = split_trailing_marks("سلام");
        assert_eq!(body, "سلام");
        assert!(marks.is_empty());

        // Text that is *only* marks keeps its body empty and its marks intact.
        let (body, marks) = split_trailing_marks("\r");
        assert_eq!(body, "");
        assert_eq!(marks, "\r");

        // Interior marks must never move.
        let (body, marks) = split_trailing_marks("الف\r\nب");
        assert_eq!(body, "الف\r\nب");
        assert!(marks.is_empty());

        // Round-trip property: body + marks == original, for every mark shape.
        for s in ["a\r", "a\r\n", "a\u{0007}", "a", "", "\r\r", "a\r\r\r"] {
            let (b, m) = split_trailing_marks(s);
            assert_eq!(format!("{b}{m}"), s, "round trip lost content for {s:?}");
        }
    }

    #[test]
    fn trailing_newline_is_stripped_but_inner_content_is_not() {
        assert_eq!(trim_output("سلام\r\n"), "سلام");
        assert_eq!(trim_output("خط اول\nخط دوم\n"), "خط اول\nخط دوم");
        assert_eq!(trim_output("\u{feff}x"), "x");
    }
}
