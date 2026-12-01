//! PersianFix desktop — commands exposed to the webview.
//!
//! There is no text logic in this file. v3 kept a second, weaker copy of the rules here
//! (no نیم‌فاصله, no guillemets, a broken Shift/Caps mapping, and a direction test that
//! counted "contains any Persian char" instead of measuring which script dominates), which
//! is why the installed 3.0.0 produced worse output than the browser extension. Everything
//! now delegates to `persianfix-core`, the same engine the CLI, the browser host and the
//! cross-app service use.

use serde_json::{json, Value};
use tauri::Manager;

use persianfix_core::detect;
use persianfix_core::fix::{DigitMode, FixOptions};
use persianfix_core::layout::{self, Layout, Request};
use persianfix_core::{fix_text, stats};

fn options(persian_digits: bool) -> FixOptions {
    FixOptions { digits: if persian_digits { DigitMode::Fa } else { DigitMode::Keep } }
}

#[tauri::command]
fn fix_persian(text: String, persian_digits: bool) -> String {
    fix_text(&text, &options(persian_digits)).text
}

#[tauri::command]
fn fix_report(text: String, persian_digits: bool) -> Value {
    let r = persianfix_core::fix_text(&text, &options(persian_digits));
    json!({ "text": r.text, "changed": r.changed, "corrections": r.corrections, "chars": r.chars, "words": r.words })
}

#[tauri::command]
fn convert_layout(text: String, direction: String, layout: Option<String>) -> Value {
    let lay = layout.as_deref().and_then(Layout::parse).unwrap_or_default();
    let c = layout::convert_layout(&text, Request::parse(&direction), lay);
    json!({
        "text": c.text,
        "direction": c.direction.map(|d| d.as_str()),
        "dominant": dominant_name(&text),
    })
}

fn dominant_name(text: &str) -> &'static str {
    match persianfix_core::dominant_script(text) {
        Some(persianfix_core::Script::Fa) => "fa",
        Some(persianfix_core::Script::En) => "en",
        None => "none",
    }
}

#[tauri::command]
fn text_stats(text: String) -> Value {
    let (chars, words) = stats(&text);
    json!({ "chars": chars, "words": words, "persian": detect::has_persian(&text) })
}

#[tauri::command]
fn classify_font(stack: String) -> Value {
    let class = match detect::classify_family(&stack) {
        detect::FontClass::Icon => "icon",
        detect::FontClass::Mono => "mono",
        detect::FontClass::Persian => "persian",
        detect::FontClass::Text => "text",
    };
    json!({ "class": class, "clean": detect::strip_own_families(&stack) })
}

// ---------------------------------------------------------------------------
// Cross-app control

#[tauri::command]
fn list_apps() -> Value {
    #[cfg(windows)]
    {
        let policy = persianfix_win::load_policy();
        let rows: Vec<Value> = persianfix_win::apps::running().iter().map(|a| a.describe(&policy)).collect();
        json!({ "ok": true, "apps": rows, "foreground": persianfix_win::apps::foreground(&policy) })
    }
    #[cfg(not(windows))]
    json!({ "ok": false, "error": "cross-app control is Windows-only", "apps": [] })
}

#[tauri::command]
fn get_policy() -> Value {
    let p = persianfix_win::load_policy();
    json!({ "ok": true, "policy": p.to_json(), "path": persianfix_win::policy_path().display().to_string() })
}

#[tauri::command]
fn save_policy(patch: Value) -> Value {
    let base = persianfix_win::policy::Policy::with_defaults();
    let merged = base.merged(&patch);
    match persianfix_win::save_policy(&merged) {
        Ok(()) => json!({ "ok": true, "policy": merged.to_json() }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

#[tauri::command]
fn apply_font(exe: String) -> Value {
    #[cfg(windows)]
    {
        let policy = persianfix_win::load_policy();
        let report = persianfix_win::font::apply(&exe, &policy);
        json!({ "ok": !matches!(report, persianfix_win::font::FontReport::Failed(_)), "report": report.summary() })
    }
    #[cfg(not(windows))]
    json!({ "ok": false, "report": "cross-app control is Windows-only" })
}

#[tauri::command]
fn fix_focused() -> Value {
    #[cfg(windows)]
    {
        let policy = persianfix_win::load_policy();
        let out = persianfix_win::uia::fix_focused_field(&policy);
        // UIA could not reach the field, so fall back to the clipboard pass, which works
        // in every application that supports paste.
        let (primary, fallback) = match &out {
            persianfix_win::uia::FixOutcome::NeedsClipboard(_) => {
                let c = persianfix_win::clipboard::auto_fix(&policy);
                (out.summary(), Some(c.summary()))
            }
            _ => (out.summary(), None),
        };
        json!({ "ok": true, "report": primary, "clipboard": fallback })
    }
    #[cfg(not(windows))]
    json!({ "ok": false, "report": "cross-app control is Windows-only" })
}

#[tauri::command]
fn service_status() -> Value {
    #[cfg(windows)]
    {
        let path = persianfix_win::config_dir().join("status.json");
        match std::fs::read_to_string(&path) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| json!({ "ok": false, "error": e.to_string() })),
            Err(_) => json!({ "running": false }),
        }
    }
    #[cfg(not(windows))]
    json!({ "running": false })
}

/// Where the service binary can be, in the order a real install can produce it.
///
/// The NSIS bundler decides where `bundle.resources` actually lands, and that differs
/// between an unpacked dev build and an installed one. Guessing one path is how an
/// installer ships an app whose buttons do nothing, so every plausible location is
/// tried and the first existing one wins.
fn sibling_binary(app: &tauri::AppHandle, name: &str) -> Option<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            dirs.push(d.to_path_buf());
        }
    }
    if let Ok(rd) = app.path().resource_dir() {
        dirs.push(rd.clone());
        dirs.push(rd.join("resources"));
    }
    // `cargo run` from the workspace root, and `npm run tauri dev`.
    dirs.push(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/release"));
    for d in dirs {
        let p = d.join(name);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// Launch the resident service if it is not already up.
///
/// It is a separate process on purpose: the clipboard listener and the hotkey must
/// outlive the window, and a crash in cross-app code must not take the editor with it.
#[tauri::command]
fn start_service(app: tauri::AppHandle) -> Value {
    let service = match sibling_binary(&app, "persianfix-service.exe") {
        Some(p) => p,
        None => {
            return json!({
                "ok": false,
                "error": "persianfix-service.exe was not found next to the app or in the resource directory"
            })
        }
    };
    // AlreadyRunning is checked by the service itself, so double-launch is harmless.
    match std::process::Command::new(&service).spawn() {
        Ok(_) => json!({ "ok": true, "path": service.display().to_string() }),
        Err(e) => json!({ "ok": false, "error": e.to_string() }),
    }
}

/// Write the browser native-messaging manifest so the extension can reach the Rust host.
///
/// `allowed_origins` needs the extension ID, which only exists after the browser has
/// loaded the unpacked extension. Without it the manifest is still written, with the
/// placeholder visible in the result, so the UI can tell the user exactly what to re-run.
#[tauri::command]
fn register_native_host(app: tauri::AppHandle, extension_id: Option<String>) -> Value {
    let host = match sibling_binary(&app, "persianfix-host.exe") {
        Some(p) => p,
        None => {
            return json!({ "ok": false, "error": "persianfix-host.exe was not found" })
        }
    };
    let id = extension_id
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "PASTE_EXTENSION_ID_HERE".to_string());
    let manifest = json!({
        "name": "com.persianfix.host",
        "description": "PersianFix Rust native messaging host",
        "path": host.display().to_string(),
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{id}/")],
    });
    let body = serde_json::to_string_pretty(&manifest).unwrap_or_else(|_| "{}".into());

    let local = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
    let mut written: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    if let Some(base) = local {
        // Chrome, Edge and Brave each read their own per-user host directory.
        for rel in [
            "Google/Chrome/User Data/NativeMessagingHosts",
            "Microsoft/Edge/NativeMessagingHosts",
            "BraveSoftware/Brave-Browser/User Data/NativeMessagingHosts",
        ] {
            let dir = base.join(rel);
            let file = dir.join("com.persianfix.host.json");
            match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, body.as_bytes())) {
                Ok(()) => written.push(file.display().to_string()),
                // A browser that is not installed simply has no directory to create;
                // that is not a failure worth blocking the others over.
                Err(e) => errors.push(format!("{}: {e}", dir.display())),
            }
        }
    }
    json!({
        "ok": !written.is_empty(),
        "host": host.display().to_string(),
        "extensionId": id,
        "placeholder": id == "PASTE_EXTENSION_ID_HERE",
        "written": written,
        "skipped": errors,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            fix_persian,
            fix_report,
            convert_layout,
            text_stats,
            classify_font,
            list_apps,
            get_policy,
            save_policy,
            apply_font,
            fix_focused,
            service_status,
            start_service,
            register_native_host
        ])
        .setup(|_app| Ok(()))
        .run(tauri::generate_context!())
        .expect("error while running application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_delegate_to_the_engine() {
        // The behaviour lives in the core; the command layer must not alter it.
        assert_eq!(fix_persian("خانه های بزرگ".into(), false), "خانه‌های بزرگ");
        let r = convert_layout("sghl".into(), "auto".into(), None);
        assert_eq!(r["text"], "سلام");
        assert_eq!(r["direction"], "toFa");
        assert_eq!(r["dominant"], "en");
    }

    #[test]
    fn the_old_direction_bug_is_gone() {
        // v3 answered "contains any Persian char", so a mostly-English string with one
        // Persian letter flipped direction. The core measures the dominant script.
        let r = convert_layout("سلام lkdhl world".into(), "auto".into(), None);
        assert_eq!(r["dominant"], "en");
    }

    #[test]
    fn stats_and_classification_are_exposed() {
        assert_eq!(text_stats("می‌توانم".into())["words"], 1);
        assert_eq!(classify_font("Font Awesome".into())["class"], "icon");
    }
}
