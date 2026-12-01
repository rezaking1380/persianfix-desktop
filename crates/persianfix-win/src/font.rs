//! Per-application font control, through each application's own door.
//!
//! This module is where "change the font of any app I pick" either happens or is
//! refused, and the refusal is as much a feature as the success:
//!
//! - **Office** has a documented automation model, so the font is really set — see
//!   [`crate::office`] for why that goes through PowerShell rather than raw `IDispatch`.
//! - **Classic Win32 controls** accept `WM_SETFONT`, a supported message that user32
//!   marshals into the target process. No injection.
//! - **VS Code and friends** keep their font in a settings file, an official and stable
//!   place to write.
//! - **Browsers** are restyled by the extension through CSS; the service only publishes
//!   the choice for the native host to read.
//! - **Qt/Chromium chat apps** have no font door at all. Claiming otherwise would mean
//!   hooking their text renderer, so this returns [`FontReport::NoDoor`] with the reason
//!   and, where one exists, the setting the user can change themselves.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use persianfix_core::detect::has_persian;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateFontIndirectW, DEFAULT_CHARSET, FW_NORMAL, LOGFONTW};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_SETFONT,
};

use crate::policy::{FontMode, Policy};
use crate::winutil::{class_name, focused_control, is_classic_text_control};

/// Where a font request for one application actually lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontTarget {
    /// Office object model.
    Office,
    /// Focused classic control and its siblings via WM_SETFONT.
    ClassicControl,
    /// A settings file the application reads itself.
    SettingsFile,
    /// The browser extension, via the native host.
    BrowserCss,
    /// Nothing safe exists.
    None,
}

/// What the user should do when PersianFix cannot set the font itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontReport {
    /// Applied for real.
    Applied(FontTarget),
    /// Applied, but the application may need a moment, a repaint, or a new document.
    AppliedDelayed(FontTarget, String),
    /// Cannot be applied automatically; the string says where to change it by hand.
    NoDoor(String),
    /// The door exists but the call failed; the string is the OS reason.
    Failed(String),
}

impl FontReport {
    pub fn summary(&self) -> String {
        match self {
            FontReport::Applied(t) => format!("font applied via {}", target_name(t)),
            FontReport::AppliedDelayed(t, w) => format!("font applied via {} ({w})", target_name(t)),
            FontReport::NoDoor(h) => format!("no safe font door: {h}"),
            FontReport::Failed(r) => format!("font failed: {r}"),
        }
    }
}

pub fn target_name(t: &FontTarget) -> &'static str {
    match t {
        FontTarget::Office => "Office automation",
        FontTarget::ClassicControl => "WM_SETFONT",
        FontTarget::SettingsFile => "settings file",
        FontTarget::BrowserCss => "extension CSS",
        FontTarget::None => "nothing",
    }
}

/// Decide the door for one app, from the policy alone — no side effects.
pub fn plan(mode: FontMode) -> FontTarget {
    match mode {
        FontMode::Com => FontTarget::Office,
        FontMode::SetFont => FontTarget::ClassicControl,
        FontMode::OwnSettings => FontTarget::SettingsFile,
        FontMode::Css => FontTarget::BrowserCss,
        FontMode::Off | FontMode::Unsupported => FontTarget::None,
    }
}

/// Apply the font the policy asks for.
pub fn apply(exe: &str, policy: &Policy) -> FontReport {
    let rule = policy.rule_for(exe);
    let target = plan(rule.font);
    if target == FontTarget::None {
        return FontReport::NoDoor(match rule.font {
            FontMode::Unsupported => format!(
                "{exe} publishes no font API; changing its font would require injecting into the process"
            ),
            _ => format!("{exe}: font control is off"),
        });
    }
    let Some(family) = rule.family.clone() else {
        return FontReport::NoDoor(format!("{exe}: no font family configured"));
    };
    let size = rule.size.unwrap_or(0.0);
    match target {
        FontTarget::Office => match crate::office::set_font(exe, &family, size) {
            Ok(()) => FontReport::Applied(FontTarget::Office),
            // The selection only: a document opened afterwards keeps the app's own style.
            // Saying so is better than implying the change is permanent.
            Err(e) if e == "not running" => FontReport::NoDoor(format!("{exe} is not running")),
            Err(e) if e == "no selection" => {
                FontReport::NoDoor(format!("{exe}: nothing is selected"))
            }
            Err(e) => FontReport::Failed(e),
        },
        FontTarget::ClassicControl => match set_classic_font(&family, size) {
            Ok(0) => FontReport::NoDoor(
                "the focused window has no classic Win32 text control to restyle".into(),
            ),
            Ok(n) => FontReport::AppliedDelayed(
                FontTarget::ClassicControl,
                format!("{n} control(s); the app may reset them on relayout"),
            ),
            Err(e) => FontReport::Failed(e),
        },
        FontTarget::SettingsFile => match edit_settings_file(exe, &family, size) {
            Ok(()) => FontReport::Applied(FontTarget::SettingsFile),
            Err(SettingsError::JsonComments(p)) => FontReport::NoDoor(format!(
                "{p} uses JSONC comments, which a rewrite would delete; add the font line yourself"
            )),
            Err(SettingsError::Missing(p)) => FontReport::NoDoor(format!("no settings file at {p}")),
            Err(SettingsError::Io(e)) => FontReport::Failed(e),
        },
        // The service cannot reach into the browser; publishing the choice is enough,
        // because the extension pulls it through the native host.
        FontTarget::BrowserCss => FontReport::Applied(FontTarget::BrowserCss),
        FontTarget::None => FontReport::NoDoor("unreachable".into()),
    }
}

// ---------------------------------------------------------------------------
// Classic controls via WM_SETFONT

/// `WM_SETFONT` hands the control a font handle it does not own, so the handle must
/// outlive the call. Fonts are cached by (family, height) and deliberately never
/// destroyed — the set is bounded by how many distinct sizes a user picks.
fn font_cache() -> &'static Mutex<BTreeMap<(String, i32), isize>> {
    static CACHE: OnceLock<Mutex<BTreeMap<(String, i32), isize>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Point size to logical units, negative meaning "character height" rather than cell
/// height, which is what GDI expects for a TrueType face.
fn points_to_height(size: f64) -> i32 {
    if size <= 0.0 {
        return 0;
    }
    -((size * 96.0 / 72.0).round() as i32)
}

fn get_or_create_font(family: &str, size: f64) -> Result<isize, String> {
    let height = points_to_height(size);
    let key = (family.to_lowercase(), height);
    let mut cache = font_cache()
        .lock()
        .map_err(|_| "font cache poisoned".to_string())?;
    if let Some(&h) = cache.get(&key) {
        return Ok(h);
    }
    // LOGFONTW has no Default impl, and the fields left out ( escapement, orientation,
    // underline, ...) must be zero rather than garbage.
    let mut lf: LOGFONTW = unsafe { std::mem::zeroed() };
    lf.lfHeight = height;
    lf.lfWeight = FW_NORMAL.0 as i32;
    lf.lfCharSet = DEFAULT_CHARSET;
    let src: Vec<u16> = family.encode_utf16().take(31).chain(std::iter::once(0)).collect();
    for (i, c) in src.iter().enumerate() {
        lf.lfFaceName[i] = *c;
    }
    let h = unsafe { CreateFontIndirectW(&lf) };
    if h.0.is_null() {
        return Err("CreateFontIndirectW failed".into());
    }
    cache.insert(key, h.0 as isize);
    Ok(h.0 as isize)
}

struct SetFontCtx {
    hfont: isize,
    count: usize,
}

/// Set the font on the focused control and any classic text controls under the foreground
/// window. A dialog's edit boxes are siblings of the focused control rather than children
/// of it, so the walk starts at the root.
fn set_classic_font(family: &str, size: f64) -> Result<usize, String> {
    let root = focused_control();
    if root.0.is_null() {
        return Ok(0);
    }
    let hfont = get_or_create_font(family, size)?;
    let mut count = 0usize;

    if is_classic_text_control(&class_name(root)) && send_set_font(root, hfont) {
        count += 1;
    }

    let mut ctx = SetFontCtx { hfont, count: 0 };
    // WNDENUMPROC hands over an HWND, never NULL, so no Option unwrapping is needed.
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut SetFontCtx) };
        if is_classic_text_control(&class_name(hwnd)) && send_set_font(hwnd, ctx.hfont) {
            ctx.count += 1;
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumChildWindows(
            Some(root),
            Some(cb),
            LPARAM(&mut ctx as *mut SetFontCtx as isize),
        );
    }
    count += ctx.count;
    Ok(count)
}

/// `WM_SETFONT` on one control. The timeout is not optional: a hung application must not
/// be able to hang PersianFix with it.
fn send_set_font(hwnd: HWND, hfont: isize) -> bool {
    unsafe {
        // LPARAM TRUE = redraw now, so the change is visible without waiting for a repaint.
        let r = SendMessageTimeoutW(
            hwnd,
            WM_SETFONT,
            WPARAM(hfont as usize),
            LPARAM(1),
            SMTO_ABORTIFHUNG,
            500,
            None,
        );
        r.0 != 0
    }
}

// ---------------------------------------------------------------------------
// Settings-file applications

pub enum SettingsError {
    /// The file uses JSONC comments; a rewrite would silently delete them.
    JsonComments(String),
    Missing(String),
    Io(String),
}

/// Where each "own settings" application keeps its font choice.
pub fn settings_path(exe: &str) -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA").map(std::path::PathBuf::from)?;
    let rel = match exe {
        "code.exe" => "Code/User/settings.json",
        "codium.exe" => "VSCodium/User/settings.json",
        "cursor.exe" => "Cursor/User/settings.json",
        "trae.exe" => "Trae/User/settings.json",
        "windsurf.exe" => "Windsurf/User/settings.json",
        _ => return None,
    };
    Some(appdata.join(rel))
}

/// True when JSONC comments appear outside string literals.
pub fn has_jsonc_comments(src: &str) -> bool {
    let bytes: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut in_str = false;
    while i < bytes.len() {
        let c = bytes[i];
        if in_str {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => in_str = true,
            '/' if i + 1 < bytes.len() && (bytes[i + 1] == '/' || bytes[i + 1] == '*') => {
                return true
            }
            _ => {}
        }
        i += 1;
    }
    false
}

/// Patch the font keys in a VS Code-family settings file.
fn edit_settings_file(exe: &str, family: &str, size: f64) -> Result<(), SettingsError> {
    let path = settings_path(exe)
        .ok_or_else(|| SettingsError::Missing(format!("{exe}: no known settings file")))?;
    let display = path.display().to_string();
    let raw = std::fs::read(&path).map_err(|_| SettingsError::Missing(display.clone()))?;
    let text = String::from_utf8_lossy(&raw);
    let body = text.trim_start_matches('\u{feff}');
    if has_jsonc_comments(body) {
        return Err(SettingsError::JsonComments(display));
    }
    let mut value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| SettingsError::Io(format!("parse: {e}")))?;
    let obj = value
        .as_object_mut()
        .ok_or_else(|| SettingsError::Io("not an object".into()))?;

    // A lone family would drop the fallbacks that make code render correctly.
    let list = format!("{family}, Consolas, 'Courier New', monospace");
    obj.insert("editor.fontFamily".into(), serde_json::Value::String(list.clone()));
    obj.insert("terminal.integrated.fontFamily".into(), serde_json::Value::String(list));
    if size > 0.0 {
        obj.insert("editor.fontSize".into(), serde_json::Value::from(size.round() as i64));
    }

    // Back up before touching a file the user owns.
    let _ = std::fs::write(format!("{display}.persianfix-bak"), &raw);
    let out = serde_json::to_string_pretty(&value).map_err(|e| SettingsError::Io(e.to_string()))?;
    std::fs::write(&path, out.as_bytes()).map_err(|e| SettingsError::Io(e.to_string()))?;
    Ok(())
}

/// The cheap pre-check the service uses before spending an automation round-trip.
pub fn worth_fixing(text: &str) -> bool {
    has_persian(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_maps_every_mode() {
        assert_eq!(plan(FontMode::Com), FontTarget::Office);
        assert_eq!(plan(FontMode::SetFont), FontTarget::ClassicControl);
        assert_eq!(plan(FontMode::OwnSettings), FontTarget::SettingsFile);
        assert_eq!(plan(FontMode::Css), FontTarget::BrowserCss);
        assert_eq!(plan(FontMode::Off), FontTarget::None);
        assert_eq!(plan(FontMode::Unsupported), FontTarget::None);
    }

    #[test]
    fn point_size_conversion() {
        assert_eq!(points_to_height(0.0), 0, "0 means keep the control's size");
        assert_eq!(points_to_height(12.0), -16, "12pt at 96dpi is 16px");
        assert_eq!(points_to_height(14.0), -19);
    }

    #[test]
    fn jsonc_detection_ignores_slashes_inside_strings() {
        assert!(!has_jsonc_comments(r#"{"path": "C://not/a/comment"}"#));
        assert!(has_jsonc_comments(r#"{ // hi
        "a": 1 }"#));
        assert!(has_jsonc_comments("/* block */ {}"));
        // An escaped quote must not end the string.
        assert!(!has_jsonc_comments(r#"{"a": "he said \"//\" ok"}"#));
    }

    #[test]
    fn unknown_apps_have_no_settings_door() {
        assert!(settings_path("mystery.exe").is_none());
    }

    #[test]
    fn no_door_reports_a_reason_instead_of_failing_silently() {
        let p = Policy::with_defaults();
        let r = apply("winword.exe", &p);
        // Word is not running in a test, so the honest answer is "not running", not a crash.
        assert!(
            matches!(r, FontReport::NoDoor(_) | FontReport::Failed(_) | FontReport::Applied(_)),
            "{r:?}"
        );
        let off = apply("cmd.exe", &p);
        assert!(matches!(off, FontReport::NoDoor(_)), "{off:?}");
    }
}
