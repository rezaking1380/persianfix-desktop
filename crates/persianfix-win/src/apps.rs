//! Enumerate the applications the user can actually pick.
//!
//! The list is built from top-level *visible* windows, not from the process list. That
//! distinction matters: a running process with no window (a background helper, a
//! scheduled task) has nothing for PersianFix to talk to, and showing it would only let
//! the user configure a rule that can never fire.

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, GA_ROOT,
};

use crate::policy::Policy;
use crate::winutil::{from_wide, process_name};

/// One pickable application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppInfo {
    pub exe: String,
    pub title: String,
    pub class: String,
    /// Window handle, exposed so the UI can ask for a font change on this exact window.
    pub hwnd: usize,
}

impl AppInfo {
    /// The JSON row the UI renders. Includes the capability answer, not just the name —
    /// the user needs to see *before* choosing that an app's font cannot be changed.
    pub fn describe(&self, policy: &Policy) -> serde_json::Value {
        let rule = policy.rule_for(&self.exe);
        let door = crate::font::plan(rule.font);
        serde_json::json!({
            "exe": self.exe,
            "title": self.title,
            "class": self.class,
            "hwnd": self.hwnd,
            "access": rule.access.as_str(),
            "text": crate::policy::text_mode_str(rule.text),
            "font": crate::policy::font_mode_str(rule.font),
            "family": rule.family,
            "size": rule.size,
            "kbLayout": rule.kb_layout,
            "canFixText": rule.access.can_fix_text(),
            "canSetFont": rule.access.can_set_font() && door != crate::font::FontTarget::None,
            "how": rule.access.describe(),
            "known": policy.apps.contains_key(&self.exe),
        })
    }
}

struct Ctx {
    out: Vec<AppInfo>,
}

/// All visible top-level windows with a title, deduplicated by executable.
pub fn running() -> Vec<AppInfo> {
    let mut ctx = Ctx { out: Vec::new() };
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut Ctx) };
        if let Some(info) = inspect(hwnd) {
            ctx.out.push(info);
        }
        windows::core::BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    // Keep the window with the longest title per executable: a document window beats its
    // hidden helper or its tooltip shell.
    let mut best: std::collections::HashMap<String, AppInfo> = std::collections::HashMap::new();
    for info in ctx.out {
        if info.exe.is_empty() {
            continue;
        }
        match best.get(&info.exe) {
            Some(prev) if prev.title.len() >= info.title.len() => {}
            _ => {
                best.insert(info.exe.clone(), info);
            }
        }
    }
    let mut v: Vec<AppInfo> = best.into_values().collect();
    v.sort_by(|a, b| a.exe.cmp(&b.exe));
    v
}

fn inspect(hwnd: HWND) -> Option<AppInfo> {
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return None;
    }
    // Skip tool windows and owned dialogs; the root is what the user sees in the taskbar.
    if unsafe { GetAncestor(hwnd, GA_ROOT) } != hwnd {
        return None;
    }
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return None;
    }
    let mut title = vec![0u16; (len as usize) + 1];
    let n = unsafe { GetWindowTextW(hwnd, &mut title) };
    if n <= 0 {
        return None;
    }
    let mut cls = [0u16; 128];
    let cn = unsafe { GetClassNameW(hwnd, &mut cls) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let exe = process_name(pid).unwrap_or_default();
    if exe.is_empty() {
        return None;
    }
    Some(AppInfo {
        exe,
        title: from_wide(&title[..n as usize]),
        class: if cn > 0 { from_wide(&cls[..cn as usize]) } else { String::new() },
        hwnd: hwnd.0 as usize,
    })
}

/// The application that currently has focus, described the same way as the list.
pub fn foreground(policy: &Policy) -> Option<serde_json::Value> {
    let info = crate::winutil::foreground_window().and_then(|h| inspect(h))?;
    Some(info.describe(policy))
}
