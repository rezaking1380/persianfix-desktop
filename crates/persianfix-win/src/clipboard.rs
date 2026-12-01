//! Clipboard-mediated text fixing.
//!
//! This is the widest-reaching door in the whole design: every application supports the
//! clipboard, so intercepting a copy covers programs whose internals are otherwise
//! opaque — Qt and Chromium chat clients, remote desktops, Java apps.
//!
//! Two hazards are handled explicitly:
//!
//! 1. **Echo.** Writing the corrected text back fires another `WM_CLIPBOARDUPDATE`.
//!    Without a guard the service would loop on itself, so the clipboard *sequence
//!    number* recorded at write time is compared on every notification
//!    ([`suppressed_by_self_write`]).
//! 2. **Secrets.** A password box must never be rewritten and its content must never be
//!    logged. [`is_password_field`] checks the UIA property *and* the classic
//!    `EM_GETPASSWORDCHAR`, because an app can expose either one.

use std::sync::atomic::{AtomicU64, Ordering};

use persianfix_core::detect::has_persian;
use persianfix_core::{fix_text, DigitMode, FixOptions};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Controls::EM_GETPASSWORDCHAR;
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_GETTEXT, WM_GETTEXTLENGTH,
};

use crate::policy::{Policy, TextMode};
use crate::winutil::{class_name, focused_control, foreground_exe, from_wide, is_classic_text_control};

/// CF_UNICODETEXT.
const CF_UNICODETEXT: u32 = 13;

/// Refuse to read absurd clipboard sizes; a 10 MB "copy" is not a message.
const MAX_CLIPBOARD_CHARS: usize = 2_000_000;

/// Sequence number of the last clipboard write this service performed.
static LAST_SELF_WRITE: AtomicU64 = AtomicU64::new(u64::MAX);

/// What a clipboard pass did, so the service can log it and the UI can show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing to do, with the reason.
    Ignored(String),
    /// Clipboard text was already correct.
    NoChange,
    /// Text was corrected; the number is how many rules fired.
    Fixed(usize),
    /// A password field had focus; refused on purpose.
    RefusedPassword,
    /// The clipboard was busy or held no text.
    Unavailable,
}

impl Outcome {
    /// One-line summary for the status file and the log. Never includes text content.
    pub fn summary(&self) -> String {
        match self {
            Outcome::Ignored(r) => format!("ignored: {r}"),
            Outcome::NoChange => "unchanged".into(),
            Outcome::Fixed(n) => format!("fixed ({n} corrections)"),
            Outcome::RefusedPassword => "refused: password field".into(),
            Outcome::Unavailable => "clipboard unavailable".into(),
        }
    }
}

fn note_self_write() {
    let seq = unsafe { GetClipboardSequenceNumber() };
    LAST_SELF_WRITE.store(seq as u64, Ordering::Relaxed);
}

/// True when this notification is the echo of our own write.
pub fn suppressed_by_self_write() -> bool {
    let seq = unsafe { GetClipboardSequenceNumber() } as u64;
    LAST_SELF_WRITE.load(Ordering::Relaxed) == seq
}

/// Read `CF_UNICODETEXT`, if present and readable.
pub fn read_text() -> Option<String> {
    unsafe {
        // NULL owner = "associate with the current thread", which is what a reader wants.
        if OpenClipboard(None).is_err() {
            return None;
        }
        let result = read_text_locked();
        let _ = CloseClipboard();
        result
    }
}

unsafe fn read_text_locked() -> Option<String> {
    let h = GetClipboardData(CF_UNICODETEXT).ok()?;
    let hg = HGLOBAL(h.0);
    let size = GlobalSize(hg);
    if size == 0 || size / 2 > MAX_CLIPBOARD_CHARS {
        return None;
    }
    let ptr = GlobalLock(hg);
    if ptr.is_null() {
        return None;
    }
    let units = size / std::mem::size_of::<u16>();
    let slice = std::slice::from_raw_parts(ptr as *const u16, units);
    let text = from_wide(slice);
    let _ = GlobalUnlock(hg);
    Some(text)
}

/// Write `CF_UNICODETEXT`. On success the clipboard owns the block.
pub fn write_text(s: &str) -> Result<(), String> {
    let utf16: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = utf16.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(None).is_err() {
            return Err("clipboard busy".into());
        }
        let done = (|| -> Result<(), String> {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|_| "GlobalAlloc failed")?;
            let dst = GlobalLock(h);
            if dst.is_null() {
                let _ = GlobalUnlock(h);
                return Err("GlobalLock failed".into());
            }
            std::ptr::copy_nonoverlapping(utf16.as_ptr() as *const u8, dst as *mut u8, bytes);
            let _ = GlobalUnlock(h);
            EmptyClipboard().map_err(|_| "EmptyClipboard failed")?;
            // SetClipboardData takes ownership on success; on failure free it here.
            if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(h.0))).is_err() {
                // windows-rs 0.62 does not expose GlobalFree, so the block leaks on this
                // single failure path. It is bounded by how often the clipboard refuses a
                // write, which is rare; the alternative is a hand-written kernel32 import.
                return Err("SetClipboardData failed".into());
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        done?;
    }
    note_self_write();
    Ok(())
}

/// True when the focused control is a password box.
pub fn is_password_field() -> bool {
    let hwnd = focused_control();
    if hwnd.0.is_null() {
        return false;
    }
    if is_classic_text_control(&class_name(hwnd)) {
        // EM_GETPASSWORDCHAR returns the echo character, or 0 when none is set.
        let echo = unsafe {
            SendMessageTimeoutW(hwnd, EM_GETPASSWORDCHAR, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 250, None)
        };
        if echo.0 != 0 {
            return true;
        }
    }
    crate::uia::focused_is_password() == Some(true)
}

/// What the clipboard pass *would* do, without touching the clipboard.
///
/// This exists so `--once` and the UI's "test this app" button can show a real answer
/// without overwriting whatever the user currently has copied.
pub fn preview(policy: &Policy) -> (Outcome, Option<String>) {
    if !policy.global_enabled {
        return (Outcome::Ignored("global off".into()), None);
    }
    let Some(exe) = foreground_exe() else {
        return (Outcome::Ignored("no foreground app".into()), None);
    };
    let rule = policy.rule_for(&exe);
    if rule.text == TextMode::Off {
        return (Outcome::Ignored(format!("{exe}: text off")), None);
    }
    if is_password_field() {
        return (Outcome::RefusedPassword, None);
    }
    let Some(text) = read_text() else {
        return (Outcome::Unavailable, None);
    };
    if text.trim().is_empty() || !has_persian(&text) {
        return (Outcome::NoChange, None);
    }
    let opts = FixOptions {
        digits: if policy.persian_digits { DigitMode::Fa } else { DigitMode::Keep },
    };
    let result = fix_text(&text, &opts);
    if !result.changed {
        return (Outcome::NoChange, None);
    }
    let n = result.corrections;
    (Outcome::Fixed(n), Some(format!("{exe}: would fix {n} rules")))
}

/// The clipboard pass: policy check, safety check, fix, write back.
pub fn auto_fix(policy: &Policy) -> Outcome {
    if !policy.global_enabled {
        return Outcome::Ignored("global off".into());
    }
    let Some(exe) = foreground_exe() else {
        return Outcome::Ignored("no foreground app".into());
    };
    let rule = policy.rule_for(&exe);
    if rule.text == TextMode::Off {
        return Outcome::Ignored(format!("{exe}: text off"));
    }
    if is_password_field() {
        return Outcome::RefusedPassword;
    }
    let Some(text) = read_text() else {
        return Outcome::Unavailable;
    };
    if text.trim().is_empty() || !has_persian(&text) {
        return Outcome::NoChange;
    }
    let opts = FixOptions {
        digits: if policy.persian_digits { DigitMode::Fa } else { DigitMode::Keep },
    };
    let result = fix_text(&text, &opts);
    if !result.changed {
        return Outcome::NoChange;
    }
    let n = result.corrections;
    match write_text(&result.text) {
        Ok(()) => Outcome::Fixed(n),
        Err(e) => Outcome::Ignored(format!("write failed: {e}")),
    }
}

/// Read a classic control's text across processes.
///
/// `WM_GETTEXT` is the supported way: user32 marshals the buffer into the target's
/// address space for us, so no injection is involved. `SMTO_ABORTIFHUNG` keeps a
/// wedged application from wedging PersianFix.
pub fn control_text(hwnd: HWND) -> Option<String> {
    unsafe {
        let len = SendMessageTimeoutW(
            hwnd,
            WM_GETTEXTLENGTH,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            250,
            None,
        );
        if len.0 <= 0 || len.0 as usize > MAX_CLIPBOARD_CHARS {
            return None;
        }
        let n = len.0 as usize + 1;
        let mut buf = vec![0u16; n];
        let got = SendMessageTimeoutW(
            hwnd,
            WM_GETTEXT,
            WPARAM(n),
            LPARAM(buf.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            250,
            None,
        );
        if got.0 <= 0 {
            return None;
        }
        Some(from_wide(&buf))
    }
}
