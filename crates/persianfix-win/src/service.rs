//! The resident service: one message-only window that owns the clipboard listener, the
//! hotkey and a policy-reload timer.
//!
//! Message-only (`HWND_MESSAGE`) rather than hidden-but-real, so it never appears in the
//! alt-tab list and no application can enumerate it as a top-level window.
//!
//! ## How the UI talks to it
//!
//! Commands arrive as `WM_COPYDATA` — a documented, cross-process, no-port, no-pipe
//! message — and results are published to `status.json`, which the UI reads. That is
//! deliberate: it keeps the attack surface to a single window class owned by this user's
//! desktop session, instead of a network or named-pipe endpoint that other local programs
//! could reach.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener, COPYDATASTRUCT,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
    PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage, MSG, WM_CLIPBOARDUPDATE,
    WM_COPYDATA, WM_DESTROY, WM_HOTKEY, WM_TIMER, HWND_MESSAGE, WNDCLASSW,
};

use crate::clipboard;
use crate::font;
use crate::hotkey;
use crate::policy::Policy;
use crate::winutil::{foreground_exe, module, WStr};

/// Window class name. Kept stable because the UI finds the service by it.
pub const CLASS_NAME: &str = "PersianFixService_v4";
/// Timer id for the policy-file check.
const RELOAD_TIMER: usize = 0x5047;
/// Timer resolution. Two seconds is invisible to the user and cheap enough to run forever.
const RELOAD_MS: u32 = 2000;

static RUNNING: AtomicBool = AtomicBool::new(false);

/// Everything the loop remembers between messages.
struct State {
    policy: Policy,
    policy_mtime: Option<std::time::SystemTime>,
    last_event: String,
    hotkey_ok: bool,
    fixes: u64,
    font_applied: Option<String>,
}

/// Start the service. Blocks until [`request_stop`] is called or the session ends.
pub fn run() -> Result<(), String> {
    unsafe {
        // Office COM needs an apartment; STA is what the Office object model expects.
        // Disabling OLE1DDE removes a legacy transport we never want to listen on.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }

    let hwnd = create_window().ok_or("could not create the service window")?;
    unsafe {
        if AddClipboardFormatListener(hwnd).is_err() {
            destroy(hwnd);
            return Err("could not listen to the clipboard".into());
        }
    }

    let policy = crate::load_policy();
    let hotkey_ok = hotkey::register(hwnd, policy.fix_hotkey_mods, policy.fix_hotkey_vk).is_ok();
    let mut state = State {
        policy: policy.clone(),
        policy_mtime: policy_mtime(),
        last_event: "started".into(),
        hotkey_ok,
        fixes: 0,
        font_applied: None,
    };
    RUNNING.store(true, Ordering::SeqCst);
    write_status(&state, hwnd);

    unsafe {
        let _ = SetTimer(Some(hwnd), RELOAD_TIMER, RELOAD_MS, None);
    }

    let mut msg = MSG::default();
    loop {
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // The window procedure cannot return data to us, so it queues events into a
        // thread-local that the loop drains after each dispatch.
        while let Some(evt) = take_pending_event() {
            apply_event(&mut state, evt, hwnd);
        }
        if !RUNNING.load(Ordering::SeqCst) {
            break;
        }
    }

    unsafe {
        let _ = KillTimer(Some(hwnd), RELOAD_TIMER);
        let _ = RemoveClipboardFormatListener(hwnd);
        hotkey::unregister(hwnd);
        DestroyWindow(hwnd).ok();
    }
    Ok(())
}

fn destroy(hwnd: HWND) {
    unsafe {
        DestroyWindow(hwnd).ok();
    }
}

pub fn request_stop() {
    RUNNING.store(false, Ordering::SeqCst);
    unsafe {
        PostQuitMessage(0);
    }
}

fn create_window() -> Option<HWND> {
    let class = WStr::new(CLASS_NAME);
    // WNDCLASSW has no Default impl and its unused fields must be zero.
    let mut wc: WNDCLASSW = unsafe { std::mem::zeroed() };
    wc.lpfnWndProc = Some(wndproc);
    wc.hInstance = HINSTANCE(module().0);
    wc.lpszClassName = PCWSTR(class.pcwstr().0);
    // A second registration of the same class fails; that is how a duplicate service
    // instance notices it should not be running.
    let atom = unsafe { RegisterClassW(&wc) };
    if atom == 0 {
        return None;
    }
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(class.pcwstr().0),
            PCWSTR(class.pcwstr().0),
            Default::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
        .ok()
    }?;
    Some(hwnd)
}

/// Events the window procedure hands up to the loop.
enum Event {
    Clipboard,
    Hotkey,
    Reload,
    ApplyFont(String),
    FixNow,
    Stop,
}

thread_local! {
    static PENDING: std::cell::RefCell<Vec<Event>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn push_event(e: Event) {
    PENDING.with(|p| p.borrow_mut().push(e));
}

fn take_pending_event() -> Option<Event> {
    PENDING.with(|p| p.borrow_mut().pop())
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            if clipboard::suppressed_by_self_write() {
                return LRESULT(1);
            }
            push_event(Event::Clipboard);
            LRESULT(1)
        }
        WM_HOTKEY => {
            if w.0 as i32 == hotkey::FIX_SELECTION_ID {
                push_event(Event::Hotkey);
                return LRESULT(1);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if w.0 == RELOAD_TIMER {
                push_event(Event::Reload);
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            let cd = &*(l.0 as *const COPYDATASTRUCT);
            let units = (cd.cbData as usize) / 2;
            if cd.lpData.is_null() || units == 0 {
                return LRESULT(0);
            }
            let slice = std::slice::from_raw_parts(cd.lpData as *const u16, units);
            // Senders commonly include the terminating NUL in cbData. JSON parsers reject
            // a trailing control character, so cut at it first — without this, `--stop`
            // parsed as nothing and the service ignored every quit request.
            let body = crate::winutil::from_wide(slice);
            if let Some(e) = handle_command(&body, hwnd) {
                push_event(e);
            }
            LRESULT(1)
        }
        WM_DESTROY => {
            RUNNING.store(false, Ordering::SeqCst);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

/// Commands the UI can send. Kept tiny on purpose; anything that needs a decision belongs
/// in the UI, not in a message handler.
fn handle_command(body: &str, _hwnd: HWND) -> Option<Event> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    match v.get("cmd").and_then(|c| c.as_str()).unwrap_or("") {
        "quit" => Some(Event::Stop),
        "fix" => Some(Event::FixNow),
        "reload" => Some(Event::Reload),
        "applyFont" => v
            .get("exe")
            .and_then(|e| e.as_str())
            .map(|e| Event::ApplyFont(e.to_string())),
        _ => None,
    }
}

fn apply_event(state: &mut State, e: Event, hwnd: HWND) {
    match e {
        Event::Clipboard => {
            let out = clipboard::auto_fix(&state.policy);
            if matches!(out, clipboard::Outcome::Fixed(_)) {
                state.fixes += 1;
            }
            state.last_event = out.summary();
            write_status(state, hwnd);
        }
        Event::Hotkey | Event::FixNow => {
            let out = crate::uia::fix_focused_field(&state.policy);
            // UIA could not reach the text, so fall back to the clipboard route: read the
            // copy the user is about to make, fix it, paste it back.
            if matches!(out, crate::uia::FixOutcome::NeedsClipboard(_)) {
                let clip = clipboard::auto_fix(&state.policy);
                state.last_event = format!("{} / {}", out.summary(), clip.summary());
                if matches!(clip, clipboard::Outcome::Fixed(_)) {
                    state.fixes += 1;
                }
            } else {
                if out.is_fix() {
                    state.fixes += 1
                }
                state.last_event = out.summary();
            }
            write_status(state, hwnd);
        }
        Event::Reload => {
            let Some(mtime) = policy_mtime() else { return };
            if Some(mtime) == state.policy_mtime {
                return;
            }
            state.policy_mtime = Some(mtime);
            state.policy = crate::load_policy();
            // A changed hotkey needs re-registration; failure is reported, not fatal.
            hotkey::unregister(hwnd);
            state.hotkey_ok =
                hotkey::register(hwnd, state.policy.fix_hotkey_mods, state.policy.fix_hotkey_vk).is_ok();
            state.last_event = "policy reloaded".into();
            write_status(state, hwnd);
        }
        Event::ApplyFont(exe) => {
            let report = font::apply(&exe, &state.policy);
            state.font_applied = Some(report.summary());
            state.last_event = format!("font for {exe}");
            write_status(state, hwnd);
        }
        Event::Stop => {
            RUNNING.store(false, Ordering::SeqCst);
            unsafe { PostQuitMessage(0) };
        }
    }
}

fn policy_mtime() -> Option<std::time::SystemTime> {
    std::fs::metadata(crate::policy_path()).ok().and_then(|m| m.modified().ok())
}

/// Published for the UI to read. Contains no user text — only counters and reasons.
fn write_status(state: &State, hwnd: HWND) {
    let exe = foreground_exe().unwrap_or_default();
    let rule = state.policy.rule_for(&exe);
    let json = serde_json::json!({
        "running": RUNNING.load(Ordering::SeqCst),
        "fixes": state.fixes,
        "lastEvent": state.last_event,
        "hotkey": {
            "registered": state.hotkey_ok,
            "combo": hotkey::describe(state.policy.fix_hotkey_mods, state.policy.fix_hotkey_vk),
        },
        "foreground": {
            "exe": exe,
            "access": rule.access.as_str(),
            "text": crate::policy::text_mode_str(rule.text),
            "font": crate::policy::font_mode_str(rule.font),
            "canFixText": rule.access.can_fix_text(),
            "canSetFont": rule.access.can_set_font(),
            "how": rule.access.describe(),
        },
        "fontApplied": state.font_applied,
        "window": hwnd.0 as usize,
    });
    if let Ok(s) = serde_json::to_string_pretty(&json) {
        let _ = std::fs::create_dir_all(crate::config_dir());
        let _ = std::fs::write(crate::config_dir().join("status.json"), s.as_bytes());
    }
}
