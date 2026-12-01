//! `persianfix-service` — the resident cross-app engine.
//!
//!   persianfix-service                 run in the foreground (what the tray launcher uses)
//!   persianfix-service --once          fix the clipboard once and exit (for testing)
//!   persianfix-service --status        print the status file the running service wrote
//!   persianfix-service --stop          tell a running service to exit
//!   persianfix-service --fix           run the hotkey action on the focused field\n//!   persianfix-service --probe EXE     report the font door for one application\n//!   persianfix-service --install       register as a per-user startup task
//!   persianfix-service --uninstall     remove it

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = args.first().map(String::as_str).unwrap_or("");
    match arg {
        "" | "--run" => real_main(),
        "--once" => once(),
        "--status" => status(),
        "--stop" => stop(),
        "--install" => install(),
        "--uninstall" => uninstall(),
        // Runs the same code path as the global hotkey, so the behaviour can be verified
        // without the hotkey being registered or a key physically pressed.
        "--fix" => fix_now(),
        "--fix-office" => match args.get(1) {
            Some(exe) => fix_office(exe),
            None => {
                eprintln!("usage: persianfix-service --fix-office <application.exe>");
                std::process::exit(2);
            }
        },
        "--probe" => match args.get(1) {
            Some(exe) => probe(exe),
            None => {
                eprintln!("usage: persianfix-service --probe <application.exe>");
                std::process::exit(2);
            }
        },
        other => {
            eprintln!("unknown option: {other}");
            eprintln!("usage: persianfix-service [--run|--once|--status|--stop|--install|--uninstall|--probe EXE|--fix]");
            std::process::exit(2);
        }
    }
}

#[cfg(windows)]
fn real_main() {
    if already_running() {
        println!("a PersianFix service is already running on this desktop");
        return;
    }
    match persianfix_win::service::run() {
        Ok(()) => println!("PersianFix service stopped"),
        Err(e) => {
            eprintln!("PersianFix service failed: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
fn real_main() {
    eprintln!("the cross-app engine is Windows-only; the CLI and browser host still work here");
    std::process::exit(3);
}

/// A second copy would double-fix every clipboard write, so it must not start.
/// `FindWindowW` on the service's class name is the cheapest correct check.
#[cfg(windows)]
fn already_running() -> bool {
    use persianfix_win::service::CLASS_NAME;
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    let wide: Vec<u16> = CLASS_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    // FindWindowW returns Err for "not found" in windows-rs 0.62 rather than a null HWND.
    match unsafe { FindWindowW(PCWSTR(wide.as_ptr()), PCWSTR::null()) } {
        Ok(h) => !h.0.is_null(),
        Err(_) => false,
    }
}

#[cfg(not(windows))]
fn already_running() -> bool {
    false
}

#[cfg(windows)]
fn once() {
    use persianfix_win::clipboard;
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let p = persianfix_win::load_policy();
    println!("foreground app : {:?}", persianfix_win::winutil::foreground_exe());
    println!("focused class  : {:?}", persianfix_win::winutil::class_name(persianfix_win::winutil::focused_control()));
    println!("password field : {}", clipboard::is_password_field());
    // Read-only UIA probe: `None` means the toolkit exposes no ValuePattern here, which
    // is a fact about the application, not a PersianFix failure.
    match persianfix_win::uia::focused_value() {
        Some(v) => println!("uia value      : {} chars", v.chars().count()),
        None => println!("uia value      : not exposed"),
    }
    // Preview, not auto_fix: a diagnostic must never overwrite what the user has copied.
    let (outcome, note) = clipboard::preview(&p);
    println!("clipboard      : {}", outcome.summary());
    if let Some(n) = note {
        println!("               {n}");
    }
    let running = persianfix_win::apps::running();
    println!("visible apps   : {}", running.len());
    for a in running.iter().take(12) {
        let row = a.describe(&p);
        println!(
            "  {:<28} text={:<9} font={:<11} canFont={}",
            a.exe,
            row["text"].as_str().unwrap_or("?"),
            row["font"].as_str().unwrap_or("?"),
            row["canSetFont"].as_bool().unwrap_or(false)
        );
    }
}

#[cfg(not(windows))]
fn once() {
    eprintln!("not supported on this platform");
}

/// Report what PersianFix would do for one application, and do it.
///
///   persianfix-service --probe notepad.exe
#[cfg(windows)]
fn probe(exe: &str) {
    use persianfix_win::{font, policy};
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let p = persianfix_win::load_policy();
    let rule = p.rule_for(exe);
    println!("exe            : {exe}");
    println!("access         : {}", rule.access.as_str());
    println!("text           : {}", policy::text_mode_str(rule.text));
    println!("font mode      : {}", policy::font_mode_str(rule.font));
    println!("planned door   : {}", font::target_name(&font::plan(rule.font)));
    println!("family         : {:?}", rule.family.as_deref());
    println!("known app      : {}", p.apps.contains_key(&policy::normalize_exe(exe)));
    let report = font::apply(exe, &p);
    println!("result         : {}", report.summary());
}

#[cfg(not(windows))]
fn probe(_exe: &str) {
    eprintln!("not supported on this platform");
}

/// The hotkey action, invoked directly.
#[cfg(windows)]
fn fix_now() {
    use persianfix_win::{clipboard, uia};
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let p = persianfix_win::load_policy();
    println!("foreground app : {:?}", persianfix_win::winutil::foreground_exe());
    let out = uia::fix_focused_field(&p);
    println!("uia/object     : {}", out.summary());
    if matches!(out, uia::FixOutcome::NeedsClipboard(_)) {
        println!("clipboard      : {}", clipboard::auto_fix(&p).summary());
    }
}

#[cfg(not(windows))]
fn fix_now() {
    eprintln!("not supported on this platform");
}

/// Fix an Office document directly, without going through the foreground window.
///
/// The hotkey path must know *which* application to serve, but COM addresses a specific
/// running instance, so this route is deterministic — useful for testing and for the UI's
/// per-app "fix now" button.
#[cfg(windows)]
fn fix_office(exe: &str) {
    use persianfix_core::detect::AppAccess;
    use persianfix_core::{fix_text, DigitMode, FixOptions};
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
    }
    let p = persianfix_win::load_policy();
    let rule = p.rule_for(exe);
    if rule.access != AppAccess::Com {
        println!("{exe}: not an Office-class app (access = {})", rule.access.as_str());
        std::process::exit(2);
    }
    let target = match persianfix_win::office::read_target(exe) {
        Ok(t) => t,
        Err(e) => {
            println!("read failed: {e}");
            std::process::exit(1);
        }
    };
    println!("scope   : {:?}", target.scope);
    println!("marks   : {:?} ({} code points)", target.marks.replace('\r', "\\r").replace('\u{0007}', "\\a"), target.marks.chars().count());
    println!("chars   : {}", target.text.chars().count());
    println!("before  : {}", target.text.replace('\r', "\\r").replace('\u{0007}', "\\a"));
    let opts = FixOptions {
        digits: if p.persian_digits { DigitMode::Fa } else { DigitMode::Keep },
    };
    let fixed = fix_text(&target.text, &opts).text;
    if fixed == target.text {
        println!("result  : unchanged");
        return;
    }
    println!("after   : {}", fixed.replace('\r', "\\r").replace('\u{0007}', "\\a"));
    match persianfix_win::office::write_target(exe, &fixed, &target.marks) {
        Ok(()) => println!("result  : written to the document"),
        Err(e) => {
            println!("result  : WRITE FAILED: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
fn fix_office(_exe: &str) {
    eprintln!("not supported on this platform");
}

fn status() {
    let path = status_path();
    match std::fs::read_to_string(&path) {
        Ok(s) => println!("{s}"),
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            std::process::exit(1);
        }
    }
}

fn status_path() -> PathBuf {
    // The same location the service writes, resolved without depending on the
    // Windows-only module so `--status` works even when the service never started.
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("PersianFix").join("status.json")
}

#[cfg(windows)]
fn stop() {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SendMessageW, WM_COPYDATA};

    let class: Vec<u16> =
        persianfix_win::service::CLASS_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    let hwnd = match unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null()) } {
        Ok(h) if !h.0.is_null() => h,
        _ => {
            println!("no service is running");
            return;
        }
    };
    let body: Vec<u16> = "{\"cmd\":\"quit\"}".encode_utf16().chain(std::iter::once(0)).collect();
    let mut cds = COPYDATASTRUCT {
        dwData: 0,
        cbData: (body.len() * 2) as u32,
        lpData: body.as_ptr() as *mut core::ffi::c_void,
    };
    unsafe {
        SendMessageW(hwnd, WM_COPYDATA, Some(WPARAM(0)), Some(LPARAM(&mut cds as *mut _ as isize)));
    }
    // Confirm it actually went away. Reporting "stop requested" for a service that is
    // still running would be a lie, and the earlier version of this code printed exactly
    // that while the quit message was being silently dropped.
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if !window_exists() {
            println!("service stopped");
            return;
        }
    }
    eprintln!("the service did not exit within 5 seconds; it is still running");
    std::process::exit(1);
}

/// Is the service window still present?
#[cfg(windows)]
fn window_exists() -> bool {
    use persianfix_win::service::CLASS_NAME;
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    let wide: Vec<u16> = CLASS_NAME.encode_utf16().chain(std::iter::once(0)).collect();
    matches!(unsafe { FindWindowW(PCWSTR(wide.as_ptr()), PCWSTR::null()) }, Ok(h) if !h.0.is_null())
}

#[cfg(not(windows))]
fn stop() {
    eprintln!("not supported on this platform");
}

/// Startup is registered with `schtasks`, the supported per-user mechanism. Writing a
/// Run key would work too but is harder for the user to find and remove.
#[cfg(windows)]
fn install() {
    let exe = std::env::current_exe().unwrap_or_default();
    let task = "PersianFix";
    let out = run_cmd(
        "schtasks",
        &[
            "/Create",
            "/F",
            "/TN",
            task,
            "/TR",
            &format!("\"{}\"", exe.display()),
            "/SC",
            "ONLOGON",
        ],
    );
    match out {
        Ok(_) => println!("registered {task} to start at logon: {}", exe.display()),
        Err(e) => {
            eprintln!("could not register the startup task: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(windows)]
fn uninstall() {
    match run_cmd("schtasks", &["/Delete", "/F", "/TN", "PersianFix"]) {
        Ok(_) => println!("removed the PersianFix startup task"),
        Err(e) => eprintln!("could not remove the startup task: {e}"),
    }
}

#[cfg(not(windows))]
fn install() {
    eprintln!("not supported on this platform");
}

#[cfg(not(windows))]
fn uninstall() {
    eprintln!("not supported on this platform");
}

#[cfg(windows)]
fn run_cmd(program: &str, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if output.status.success() {
        Ok(format!("{stdout}{stderr}"))
    } else {
        Err(format!("{stderr}{stdout}").trim().to_string())
    }
}
