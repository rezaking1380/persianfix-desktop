//! A single global hotkey, registered on the service's message window.
//!
//! One hotkey is enough and it is the honest choice: `RegisterHotKey` is the only
//! system-wide key route that does not involve a hook DLL, and a hook DLL is exactly
//! what this project refuses to ship. Everything else — the per-app font, the clipboard
//! pass — runs without grabbing keys at all.
//!
//! Registration failure is normal, not fatal: another program may own the combination,
//! or the user may have changed it to something invalid. The service keeps running with
//! clipboard fixing enabled and reports the hotkey as unavailable.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};

/// Id passed to `RegisterHotKey`; only one hotkey exists today, but the WM_HOTKEY
/// handler matches on it so adding a second does not need a rewrite.
pub const FIX_SELECTION_ID: i32 = 0x5046;

/// Translate a policy's MOD_* bitmask into the windows-rs flag set.
fn modifiers(mask: u32) -> HOT_KEY_MODIFIERS {
    // MOD_ALT 0x1, MOD_CONTROL 0x2, MOD_SHIFT 0x4, MOD_WIN 0x8
    let mut m = HOT_KEY_MODIFIERS(0);
    if mask & 0x1 != 0 {
        m |= MOD_ALT;
    }
    if mask & 0x2 != 0 {
        m |= MOD_CONTROL;
    }
    if mask & 0x4 != 0 {
        m |= MOD_SHIFT;
    }
    if mask & 0x8 != 0 {
        m |= MOD_WIN;
    }
    // MOD_NOREPEAT stops auto-repeat from re-running the fix on a held key, which
    // would otherwise fight the user while they type.
    m | MOD_NOREPEAT
}

/// Register the fix hotkey. Returns Err with the Win32 reason for the status file.
pub fn register(hwnd: HWND, mods: u32, vk: u32) -> Result<(), String> {
    unsafe {
        RegisterHotKey(Some(hwnd), FIX_SELECTION_ID, modifiers(mods), vk)
            .map_err(|e| format!("RegisterHotKey: {e}"))
    }
}

pub fn unregister(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), FIX_SELECTION_ID);
    }
}

/// Human-readable form for the UI, e.g. `Ctrl+Alt+F`.
pub fn describe(mods: u32, vk: u32) -> String {
    let mut parts: Vec<String> = Vec::new();
    if mods & 0x2 != 0 {
        parts.push("Ctrl".into());
    }
    if mods & 0x8 != 0 {
        parts.push("Win".into());
    }
    if mods & 0x1 != 0 {
        parts.push("Alt".into());
    }
    if mods & 0x4 != 0 {
        parts.push("Shift".into());
    }
    parts.push(key_label(vk));
    parts.join("+")
}

/// Map a virtual-key code to the label a user would recognise.
pub fn key_label(vk: u32) -> String {
    if (0x41..=0x5A).contains(&vk) || (0x30..=0x39).contains(&vk) {
        return char::from_u32(vk).map(|c| c.to_string()).unwrap_or_default();
    }
    if (0x70..=0x87).contains(&vk) {
        return format!("F{}", vk - 0x6F);
    }
    match vk {
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        other => format!("vk{other:02X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_match_the_policy_defaults() {
        // Policy defaults are Ctrl+Alt+F.
        assert_eq!(key_label(0x46), "F");
        assert_eq!(describe(0x2 | 0x1, 0x46), "Ctrl+Alt+F");
        assert_eq!(describe(0x4, 0x41), "Shift+A");
        assert_eq!(key_label(0x71), "F2");
        assert_eq!(key_label(0x41), "A");
        assert_eq!(key_label(0x35), "5");
    }

    #[test]
    fn no_repeat_is_always_added() {
        let m = modifiers(0x2);
        assert!(m.contains(MOD_NOREPEAT));
        assert!(m.contains(MOD_CONTROL));
    }
}
