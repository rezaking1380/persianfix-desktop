//! PersianFix cross-app engine for Windows.
//!
//! ## What this is
//!
//! A resident service that applies the PersianFix engine to *whichever application the
//! user selects*, using only doors those applications already publish:
//!
//! | Door | Text | Font | Mechanism |
//! |---|---|---|---|
//! | Office (`winword.exe`, …) | yes | yes | COM automation (`IDispatch`) |
//! | Browsers | yes | yes | extension + native host CSS |
//! | Electron/Qt chat apps | yes | no | UI Automation; font only via their own settings |
//! | Classic Win32 (`notepad.exe`, …) | yes | yes | UI Automation + `WM_SETFONT` |
//! | VS Code family | yes | yes | their `settings.json` |
//!
//! ## What this deliberately is not
//!
//! No `CreateRemoteThread`, no `DLL` injection, no `SetWindowsHookEx` global hook, no
//! GDI/DirectWrite detours. That is the approach MacType takes and it is the only way to
//! restyle an arbitrary process, but it also breaks on Windows feature updates, trips
//! antivirus, and can crash the target app. The user asked for the safe path, so where
//! an app has no safe door for fonts this engine says so instead of doing something
//! reckless behind the scenes. See [`policy::known_apps`] for the per-app truth table.
//!
//! ## Structure
//!
//! [`policy`] is pure and unit-tested. [`clipboard`], [`uia`], [`font`] and [`hotkey`]
//! wrap Win32; [`service`] owns the message loop that ties them together and is the
//! only place that touches the foreground window.

pub mod policy;

#[cfg(windows)]
pub mod apps;
#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod font;
#[cfg(windows)]
pub mod hotkey;
#[cfg(windows)]
pub mod service;
#[cfg(windows)]
pub mod uia;
#[cfg(windows)]
pub mod winutil;

/// Office automation. Pure enough to test anywhere, so it is not behind `cfg(windows)`.
pub mod office;

#[cfg(not(windows))]
/// So the workspace still builds (and its tests still run) on a non-Windows CI box.
pub fn supported() -> bool {
    false
}

#[cfg(windows)]
pub fn supported() -> bool {
    true
}

/// Where the service keeps its state. One directory, no registry writes.
pub fn config_dir() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    base.join("PersianFix")
}

/// The single file the UI and the service share.
pub fn policy_path() -> std::path::PathBuf {
    config_dir().join("apps.json")
}

/// Load the user's policy, falling back to defaults on any problem. A corrupt config
/// must not take the engine down.
pub fn load_policy() -> policy::Policy {
    let base = policy::Policy::with_defaults();
    let raw = match std::fs::read(policy_path()) {
        Ok(b) => b,
        Err(_) => return base,
    };
    let text = String::from_utf8_lossy(&raw);
    match serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')) {
        Ok(v) => base.merged(&v),
        Err(_) => base,
    }
}

pub fn save_policy(p: &policy::Policy) -> std::io::Result<()> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)?;
    let json = p.to_json();
    let pretty = serde_json::to_string_pretty(&json).unwrap_or_else(|_| "{}".into());
    std::fs::write(policy_path(), pretty.as_bytes())
}
