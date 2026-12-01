//! Small Win32 helpers shared by the other modules.
//!
//! Everything here exists to keep one rule true elsewhere: no call into another
//! process's address space. Window handles, messages and UI Automation are all
//! out-of-process by design.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
    GA_ROOTOWNER, GUITHREADINFO,
};

/// A NUL-terminated UTF-16 buffer that survives FFI calls.
pub struct WStr(Vec<u16>);

impl WStr {
    pub fn new(s: &str) -> Self {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.push(0);
        WStr(v)
    }

    pub fn pcwstr(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
}

/// Read a UTF-16 buffer back into a String, stopping at the first NUL.
pub fn from_wide(raw: &[u16]) -> String {
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..end])
}

/// The window that owns the keyboard focus, including dialogs owned by it.
pub fn foreground_window() -> Option<HWND> {
    let hw = unsafe { GetForegroundWindow() };
    if hw.0.is_null() {
        return None;
    }
    let root = unsafe { GetAncestor(hw, GA_ROOTOWNER) };
    Some(if root.0.is_null() { hw } else { root })
}

/// The control that actually has focus.
///
/// `GetGUIThreadInfo` is the documented way to ask this for another thread's window;
/// falling back to the top-level window keeps text fixing alive when it returns
/// nothing (which happens for some fullscreen and elevated windows).
pub fn focused_control() -> HWND {
    let Some(hw) = foreground_window() else { return HWND(std::ptr::null_mut()) };
    unsafe {
        let tid = GetWindowThreadProcessId(hw, None);
        let mut gti = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..std::mem::zeroed() };
        if tid != 0 && GetGUIThreadInfo(tid, &mut gti).is_ok() && !gti.hwndFocus.0.is_null() {
            return gti.hwndFocus;
        }
    }
    hw
}

/// The process id behind a window.
pub fn window_pid(hwnd: HWND) -> Option<u32> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        None
    } else {
        Some(pid)
    }
}

/// Executable name of a process. `PROCESS_QUERY_LIMITED_INFORMATION` is the least
/// privileged path that works across processes, so this does not need elevation.
pub fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len: u32 = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            h,
            PROCESS_NAME_FORMAT(PROCESS_NAME_WIN32.0),
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(h);
        if ok.is_err() {
            return None;
        }
        let full = from_wide(&buf[..len.min(buf.len() as u32) as usize]);
        let base = full.rsplit(['\\', '/']).next().unwrap_or(&full).to_lowercase();
        if base.is_empty() {
            None
        } else {
            Some(base)
        }
    }
}

/// Executable name of the foreground application — the key used for policy lookups.
pub fn foreground_exe() -> Option<String> {
    let hw = foreground_window()?;
    let pid = window_pid(hw)?;
    process_name(pid)
}

/// Class name of a window, used to recognise classic edit controls.
pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    if n <= 0 {
        return String::new();
    }
    from_wide(&buf[..n as usize])
}

/// The module handle needed to register a window class.
pub fn module() -> windows::Win32::Foundation::HMODULE {
    unsafe { GetModuleHandleW(PCWSTR::null()).unwrap_or_default() }
}

/// True for the control classes that accept `WM_SETFONT` meaningfully.
pub fn is_classic_text_control(class: &str) -> bool {
    matches!(
        class,
        "Edit" | "RICHEDIT50W" | "RICHEDIT" | "MsctlsRichEditControl" | "STATIC" | "Button" | "ComboBox" | "ComboBoxEx32"
    )
}
