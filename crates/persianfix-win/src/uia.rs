//! UI Automation: read and rewrite the focused control of another application.
//!
//! UIA is the supported cross-process text API in Windows. It gives the *content* of a
//! control, never its font — which is precisely the boundary this project agrees to
//! respect. Everything here is out-of-process: `IUIAutomation` lives in *our* process and
//! marshals calls into the target through the OS.
//!
//! Capability varies by toolkit, and the differences are real rather than hypothetical:
//! - Win32 `EDIT`, WPF, WinForms, WinUI: `ValuePattern` works, so a field can be
//!   rewritten in one call with no keystrokes.
//! - Chromium/Electron (Discord, VS Code, Teams): `ValuePattern` on the editable root.
//! - Qt (Telegram Desktop): often exposes names but not an editable `ValuePattern`; the
//!   caller falls back to the clipboard route in [`crate::clipboard`].
//! - Custom-drawn (games, Java, some IMEs): nothing; the service reports "unsupported"
//!   instead of guessing.

use std::cell::RefCell;

use persianfix_core::layout::{Request, Layout};
use persianfix_core::{convert_layout, fix_text, DigitMode, FixOptions};
use windows::core::{BSTR, GUID};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern,
    UIA_ValuePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_SETTEXT,
};

use crate::policy::{AppRule, Policy, TextMode};
use crate::winutil::{focused_control, foreground_exe};

// The automation instance is apartment-affine, so it is cached per thread.
thread_local! {
    static AUTOMATION: RefCell<Option<IUIAutomation>> = const { RefCell::new(None) };
}

fn automation() -> Option<IUIAutomation> {
    AUTOMATION.with(|slot| {
        if let Some(a) = slot.borrow().as_ref() {
            return Some(a.clone());
        }
        let created = unsafe {
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        };
        match created {
            Ok(a) => {
                *slot.borrow_mut() = Some(a.clone());
                Some(a)
            }
            Err(_) => None,
        }
    })
}

fn focused_element() -> Option<IUIAutomationElement> {
    let a = automation()?;
    // `GetFocusedElement` returns the *deep* node — the actual editable region inside a
    // Chromium or Qt widget. `ElementFromHandle` only ever returns the element that owns
    // the HWND, which for those toolkits is the top-level frame and exposes nothing.
    // So: ask UIA first, and use the handle only as a fallback for classic controls.
    if let Ok(el) = unsafe { a.GetFocusedElement() } {
        if value_pattern(&el).is_some() {
            return Some(el);
        }
    }
    let hwnd = focused_control();
    if !hwnd.0.is_null() {
        if let Ok(el) = unsafe { a.ElementFromHandle(hwnd) } {
            return Some(el);
        }
    }
    unsafe { a.GetFocusedElement() }.ok()
}

fn value_pattern(el: &IUIAutomationElement) -> Option<IUIAutomationValuePattern> {
    unsafe { el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }.ok()
}

/// Whether the focused control reports itself as a password box.
/// `None` means "could not ask", which callers must treat as unknown, not as false.
pub fn focused_is_password() -> Option<bool> {
    let el = focused_element()?;
    unsafe { el.CurrentIsPassword() }.ok().map(|b| b.as_bool())
}

/// Read the focused field's value.
pub fn focused_value() -> Option<String> {
    let el = focused_element()?;
    let vp = value_pattern(&el)?;
    let bstr = unsafe { vp.CurrentValue() }.ok()?;
    let s = bstr_to_string(&bstr);
    if s.is_empty() {
        // An empty field is a legitimate answer, but a failed read also lands here.
        return Some(String::new());
    }
    Some(s)
}

fn bstr_to_string(b: &BSTR) -> String {
    // BSTR renders as its own contents; an empty or NUL-prefixed string is handled by
    // truncating at the first NUL, which is what the Win32 callers guarantee anyway.
    let s = b.to_string();
    match s.find('\u{0}') {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

/// Write the focused field's value, when the control allows it.
pub fn set_focused_value(text: &str) -> Result<(), String> {
    let el = focused_element().ok_or("no focused UIA element")?;
    let vp = value_pattern(&el).ok_or("control has no ValuePattern")?;
    if unsafe { vp.CurrentIsReadOnly() }.map(|b| b.as_bool()).unwrap_or(true) {
        return Err("control is read-only".into());
    }
    let b = BSTR::from(text);
    unsafe { vp.SetValue(&b) }.map_err(|e| format!("SetValue: {e}"))
}

/// Write a classic edit control through `WM_SETTEXT`.
///
/// user32 marshals the string into the target process, so this needs no injection.
/// `WM_SETTEXT` also raises `EN_CHANGE`, which is what makes the host app notice.
pub fn set_control_text(hwnd: windows::Win32::Foundation::HWND, text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let res = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_SETTEXT,
            WPARAM(0),
            LPARAM(wide.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            500,
            None,
        )
    };
    res.0 != 0
}

/// The outcome of a "fix the field the user is in" request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FixOutcome {
    /// Rewrote the whole field through UIA.
    FieldFixed(usize),
    /// Rewrote a classic control through WM_SETTEXT.
    ControlFixed(usize),
    /// Rewrote the Word/Office range through its object model. The bool is true when the
    /// paragraph under the cursor was used because nothing was selected.
    OfficeFixed(usize, bool),
    /// The text was already correct.
    NoChange,
    /// Could not reach the text; the caller should use the clipboard route.
    NeedsClipboard(String),
    /// Refused: password field.
    RefusedPassword,
    /// This app's policy says do not touch text.
    Off(String),
}

impl FixOutcome {
    pub fn summary(&self) -> String {
        match self {
            FixOutcome::FieldFixed(n) => format!("field fixed ({n} corrections)"),
            FixOutcome::ControlFixed(n) => format!("control fixed ({n} corrections)"),
            FixOutcome::OfficeFixed(n, para) => format!(
                "{} fixed ({n} corrections)",
                if *para { "paragraph" } else { "selection" }
            ),
            FixOutcome::NoChange => "unchanged".into(),
            FixOutcome::NeedsClipboard(why) => format!("falling back to clipboard: {why}"),
            FixOutcome::RefusedPassword => "refused: password field".into(),
            FixOutcome::Off(app) => format!("{app}: text off"),
        }
    }

    /// Whether this outcome counted as a real correction, for the status counter.
    pub fn is_fix(&self) -> bool {
        matches!(self, FixOutcome::FieldFixed(_) | FixOutcome::ControlFixed(_) | FixOutcome::OfficeFixed(_, _))
    }
}

/// Fix the focused field in place.
///
/// Also converts a run that was typed with the wrong keyboard layout, which is the
/// second half of what users of this app actually want: `سلام lkdhl` should become
/// `سلام سلام`-style Persian, not stay mixed.
pub fn fix_focused_field(policy: &Policy) -> FixOutcome {
    let Some(exe) = foreground_exe() else {
        return FixOutcome::NeedsClipboard("no foreground app".into());
    };
    let rule: AppRule = policy.rule_for(&exe);
    if rule.text == TextMode::Off {
        return FixOutcome::Off(exe);
    }
    if crate::clipboard::is_password_field() {
        return FixOutcome::RefusedPassword;
    }

    let layout = persianfix_core::Layout::parse(&rule.kb_layout).unwrap_or_default();
    let opts = FixOptions {
        digits: if policy.persian_digits { DigitMode::Fa } else { DigitMode::Keep },
    };

    // Office first, and deliberately before UIA: Word's document area exposes a
    // TextPattern that windows-rs cannot write to, so the UIA path would fall through to
    // the clipboard and "fix" the wrong thing. The object model can write the real range.
    if rule.access == persianfix_core::detect::AppAccess::Com {
        return match crate::office::read_target(&exe) {
            Ok(target) => {
                if target.text.trim().is_empty() {
                    return FixOutcome::NoChange;
                }
                let r = apply(&target.text, &opts, layout);
                if !r.changed {
                    return FixOutcome::NoChange;
                }
                let n = r.corrections;
                match crate::office::write_target(&exe, &r.text, &target.marks) {
                    Ok(()) => FixOutcome::OfficeFixed(n, target.scope == crate::office::Scope::Paragraph),
                    Err(e) => FixOutcome::NeedsClipboard(format!("office write: {e}")),
                }
            }
            // Word is open but not reachable through the object model; the clipboard pass
            // still helps the next paste, so report rather than give up.
            Err(e) => FixOutcome::NeedsClipboard(format!("office read: {e}")),
        };
    }

    if let Some(current) = focused_value() {
        let r = apply(&current, &opts, layout);
        if !r.changed {
            return FixOutcome::NoChange;
        }
        return match set_focused_value(&r.text) {
            Ok(()) => FixOutcome::FieldFixed(r.corrections),
            Err(e) => FixOutcome::NeedsClipboard(e),
        };
    }

    let hwnd = focused_control();
    if !hwnd.0.is_null() {
        if let Some(current) = crate::clipboard::control_text(hwnd) {
            let r = apply(&current, &opts, layout);
            if !r.changed {
                return FixOutcome::NoChange;
            }
            if set_control_text(hwnd, &r.text) {
                return FixOutcome::ControlFixed(r.corrections);
            }
            return FixOutcome::NeedsClipboard("WM_SETTEXT refused".into());
        }
    }
    FixOutcome::NeedsClipboard("no UIA value and no classic control".into())
}

/// Proofread, then convert a trailing mistyped run if one exists.
///
/// Returns the full `FixResult` so callers get the correction count for free instead of
/// recomputing the pass just to report it.
fn apply(text: &str, opts: &FixOptions, layout: Layout) -> persianfix_core::FixResult {
    let mut result = fix_text(text, opts);
    // A field that is *entirely* Latin but Persian-shaped (typed with the wrong layout)
    // is converted wholesale; mixed content is left alone so real English survives.
    let latin_only = !persianfix_core::detect::has_persian(&result.text)
        && result.text.chars().any(|c| c.is_ascii_alphabetic());
    if latin_only && looks_like_persian_typing(&result.text) {
        let converted = convert_layout(&result.text, Request::ToFa, layout).text;
        if converted != result.text {
            result.corrections += 1;
            result.text = converted;
        }
    }
    result.changed = result.text != text;
    result
}

/// Heuristic gate for the wholesale conversion above.
///
/// Converting every Latin string would destroy real English, so this only accepts
/// strings whose characters all live on the Persian layout's letter row and that
/// contain no common English word.
fn looks_like_persian_typing(s: &str) -> bool {
    const ENGLISH: [&str; 12] = ["the", "and", "you", "are", "for", "not", "with", "this", "have", "from", "http", "www"];
    let lower = s.to_lowercase();
    if ENGLISH.iter().any(|w| lower.contains(w)) {
        return false;
    }
    // Every alphabetic character must map to a Persian letter.
    s.chars().filter(|c| c.is_ascii_alphabetic()).all(|c| {
        convert_layout(&c.to_string(), Request::ToFa, Layout::Standard).text != c.to_string()
    })
}

/// The GUID is re-exported for the Office module's convenience.
#[allow(dead_code)]
type Clsid = GUID;
