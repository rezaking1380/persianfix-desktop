//! Per-application policy: which app, which door, which font.
//!
//! This table is the answer to "let the app touch *any* program I choose". It does not
//! pretend every program can be restyled. Each entry records the door that program
//! already publishes, and the engine refuses to do more than that door allows.
//!
//! Pure logic lives here so it can be tested without a desktop session.

use std::collections::BTreeMap;

use persianfix_core::detect::AppAccess;

/// What to do about text in one application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextMode {
    /// Do not touch this app at all.
    Off,
    /// Correct text as it passes through the clipboard.
    Clipboard,
    /// Clipboard, plus a hotkey that rewrites the current selection.
    Selection,
}

/// What to do about fonts in one application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FontMode {
    /// Leave fonts alone.
    Off,
    /// Office: set `Font.Name` / `Font.Size` through COM.
    Com,
    /// Browser: the extension injects CSS with the chosen family.
    Css,
    /// Classic controls: `WM_SETFONT` on the focused control.
    SetFont,
    /// Rewrite the app's own settings (VS Code `settings.json`, Discord scale, ...).
    OwnSettings,
    /// No safe door exists for fonts in this app.
    Unsupported,
}

/// One row of the policy table.
///
/// Eq is not derived because size is an 64; the values only ever come from JSON
/// and are compared for equality of policy resolution, where PartialEq is sufficient.
#[derive(Clone, Debug, PartialEq)]
pub struct AppRule {
    pub access: AppAccess,
    pub text: TextMode,
    pub font: FontMode,
    /// Font family to apply, when `font` is not `Off`/`Unsupported`.
    pub family: Option<String>,
    /// Point size (Office/Win32) or CSS px (browser).
    pub size: Option<f64>,
    /// Keyboard layout used when converting mistyped text here.
    pub kb_layout: String,
}

impl AppRule {
    fn new(access: AppAccess, text: TextMode, font: FontMode) -> Self {
        AppRule { access, text, font, family: None, size: None, kb_layout: "standard".into() }
    }
}

/// Built-in knowledge about common Windows applications.
///
/// Keys are lowercased executable names. Anything not listed falls back to
/// [`default_rule`].
pub fn known_apps() -> BTreeMap<String, AppRule> {
    let mut m: BTreeMap<String, AppRule> = BTreeMap::new();

    // Office: the only family of desktop apps with a real automation API.
    let office = [
        "winword.exe",
        "excel.exe",
        "powerpnt.exe",
        "outlook.exe",
        "onenote.exe",
        "msaccess.exe",
        "infopath.exe",
        "winproj.exe",
        "visio.exe",
    ];
    for exe in office {
        m.insert(exe.to_string(), AppRule::new(AppAccess::Com, TextMode::Selection, FontMode::Com));
    }
    // WPS mirrors the Office object model closely enough for font/text automation.
    m.insert(
        "wps.exe".into(),
        AppRule::new(AppAccess::Com, TextMode::Selection, FontMode::Com),
    );
    m.insert(
        "et.exe".into(),
        AppRule::new(AppAccess::Com, TextMode::Selection, FontMode::Com),
    );
    m.insert(
        "wpp.exe".into(),
        AppRule::new(AppAccess::Com, TextMode::Selection, FontMode::Com),
    );

    // Browsers: handled by the extension; the service only relays the chosen font.
    for exe in [
        "chrome.exe",
        "chrome_beta.exe",
        "msedge.exe",
        "brave_browser.exe",
        "opera.exe",
        "vivaldi.exe",
        "firefox.exe",
    ] {
        m.insert(exe.to_string(), AppRule::new(AppAccess::NativeHost, TextMode::Clipboard, FontMode::Css));
    }

    // Electron/Chromium desktop apps: UIA exposes their text, their own settings
    // expose their font. Guessing further would mean injection.
    for exe in [
        "telegram.exe",
        "whatsapp.exe",
        "discord.exe",
        "slack.exe",
        "teams.exe",
        "teams_hat.exe",
        "element.exe",
        "signal.exe",
        "skype.exe",
        "obsidian.exe",
        "notion.exe",
        "spotify.exe",
    ] {
        m.insert(exe.to_string(), AppRule::new(AppAccess::UIA, TextMode::Selection, FontMode::OwnSettings));
    }

    // VS Code family: an editable settings file is an official, stable door.
    for exe in ["code.exe", "codium.exe", "cursor.exe", "trae.exe", "windsurf.exe"] {
        m.insert(exe.to_string(), AppRule::new(AppAccess::OwnSettings, TextMode::Selection, FontMode::OwnSettings));
    }

    // Classic Win32 hosts: WM_SETFONT genuinely changes their control font.
    for exe in ["notepad.exe", "wordpad.exe", "charmap.exe", "mstsc.exe"] {
        m.insert(exe.to_string(), AppRule::new(AppAccess::Win32, TextMode::Selection, FontMode::SetFont));
    }

    // Terminals and IMEs where rewriting text would corrupt commands.
    for exe in [
        "cmd.exe",
        "powershell.exe",
        "pwsh.exe",
        "windowsterminal.exe",
        "wt.exe",
        "conhost.exe",
        "putty.exe",
    ] {
        m.insert(exe.to_string(), AppRule::new(AppAccess::UIA, TextMode::Off, FontMode::Off));
    }

    m
}

/// Applied to an executable that is not in [`known_apps`].
///
/// Clipboard fixing is on because it is invisible and reversible; automatic font
/// changes are off because changing an unknown program's appearance without asking is
/// not.
pub fn default_rule() -> AppRule {
    AppRule::new(AppAccess::UIA, TextMode::Clipboard, FontMode::Off)
}

/// Normalise a process path or name to the table key.
pub fn normalize_exe(raw: &str) -> String {
    let trimmed = raw.trim();
    let base = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .to_lowercase();
    // QueryFullProcessImageName gives no extension for some protected processes.
    if base.is_empty() {
        return String::new();
    }
    if base.contains('.') {
        base
    } else {
        format!("{base}.exe")
    }
}

/// The effective rules: built-in defaults, overridden by whatever the user saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Policy {
    pub global_enabled: bool,
    /// Persian font used when a rule asks for a font but names none.
    pub default_family: String,
    /// Hotkey modifiers/keys, stored as a Win32 MOD_* mask plus a virtual key.
    pub fix_hotkey_mods: u32,
    pub fix_hotkey_vk: u32,
    /// Turn ASCII digits into Persian digits everywhere the engine writes text.
    pub persian_digits: bool,
    pub apps: BTreeMap<String, AppRule>,
}

impl Policy {
    pub fn with_defaults() -> Policy {
        Policy {
            global_enabled: true,
            default_family: "Vazirmatn".into(),
            // Ctrl+Alt+F. Win32 masks: MOD_ALT 0x0001, MOD_CONTROL 0x0002, MOD_SHIFT 0x0004,
            // MOD_WIN 0x0008. Getting this wrong is not cosmetic — 0x0002|0x0008 is
            // Ctrl+Win+F, which Windows 11 reserves, so RegisterHotKey fails and the
            // hotkey silently does nothing. `defaults_to_ctrl_alt_f` pins the pair.
            fix_hotkey_mods: 0x0001 | 0x0002,
            fix_hotkey_vk: 0x46, // 'F'
            persian_digits: false,
            apps: known_apps(),
        }
    }

    /// The rule for a process, with the default font family filled in.
    pub fn rule_for(&self, exe: &str) -> AppRule {
        let key = normalize_exe(exe);
        let mut rule = self.apps.get(&key).cloned().unwrap_or_else(default_rule);
        if rule.family.is_none() && !matches!(rule.font, FontMode::Off | FontMode::Unsupported) {
            rule.family = Some(self.default_family.clone());
        }
        rule
    }

    /// Merge a user-authored JSON object over the defaults.
    ///
    /// Unknown exe names are added, not rejected — that is how "any app I choose"
    /// actually works: the user picks a running program and PersianFix adds a row.
    pub fn merged(&self, patch: &serde_json::Value) -> Policy {
        let mut out = self.clone();
        if let Some(on) = patch.get("enabled").and_then(|v| v.as_bool()) {
            out.global_enabled = on;
        }
        if let Some(f) = patch.get("defaultFamily").and_then(|v| v.as_str()) {
            if !f.trim().is_empty() {
                out.default_family = f.trim().to_string();
            }
        }
        if let Some(on) = patch.get("persianDigits").and_then(|v| v.as_bool()) {
            out.persian_digits = on;
        }
        let apps = match patch.get("apps") {
            Some(serde_json::Value::Object(map)) => map,
            _ => return out,
        };
        for (exe, spec) in apps {
            let key = normalize_exe(exe);
            if key.is_empty() {
                continue;
            }
            let mut rule = out.apps.get(&key).cloned().unwrap_or_else(default_rule);
            if let Some(a) = spec.get("access").and_then(|v| v.as_str()).and_then(AppAccess::parse) {
                rule.access = a;
            }
            if let Some(t) = spec.get("text").and_then(|v| v.as_str()) {
                rule.text = match t {
                    "off" => TextMode::Off,
                    "clipboard" => TextMode::Clipboard,
                    "selection" => TextMode::Selection,
                    _ => rule.text,
                };
            }
            if let Some(f) = spec.get("font").and_then(|v| v.as_str()) {
                rule.font = match f {
                    "off" => FontMode::Off,
                    "com" => FontMode::Com,
                    "css" => FontMode::Css,
                    "setFont" => FontMode::SetFont,
                    "ownSettings" => FontMode::OwnSettings,
                    "unsupported" => FontMode::Unsupported,
                    _ => rule.font,
                };
            }
            if let Some(v) = spec.get("family").and_then(|x| x.as_str()) {
                rule.family = Some(v.to_string());
            }
            if let Some(v) = spec.get("size").and_then(|x| x.as_f64()) {
                // A 0 or absurd size would make an app unreadable; clamp instead.
                rule.size = Some(v.clamp(4.0, 400.0));
            }
            if let Some(v) = spec.get("kbLayout").and_then(|x| x.as_str()) {
                if persianfix_core::Layout::parse(v).is_some() {
                    rule.kb_layout = v.to_string();
                }
            }
            out.apps.insert(key, rule);
        }
        out
    }

    /// Serialize back to the on-disk shape, omitting rows that still equal the default.
    pub fn to_json(&self) -> serde_json::Value {
        let base = Policy::with_defaults();
        let mut apps = serde_json::Map::new();
        for (exe, rule) in &self.apps {
            if base.apps.get(exe) == Some(rule) {
                continue;
            }
            apps.insert(
                exe.clone(),
                serde_json::json!({
                    "access": rule.access.as_str(),
                    "text": text_mode_str(rule.text),
                    "font": font_mode_str(rule.font),
                    "family": rule.family,
                    "size": rule.size,
                    "kbLayout": rule.kb_layout,
                }),
            );
        }
        serde_json::json!({
            "enabled": self.global_enabled,
            "defaultFamily": self.default_family,
            "persianDigits": self.persian_digits,
            "hotkey": { "mods": self.fix_hotkey_mods, "vk": self.fix_hotkey_vk },
            "apps": apps,
        })
    }
}

pub fn text_mode_str(m: TextMode) -> &'static str {
    match m {
        TextMode::Off => "off",
        TextMode::Clipboard => "clipboard",
        TextMode::Selection => "selection",
    }
}

pub fn font_mode_str(m: FontMode) -> &'static str {
    match m {
        FontMode::Off => "off",
        FontMode::Com => "com",
        FontMode::Css => "css",
        FontMode::SetFont => "setFont",
        FontMode::OwnSettings => "ownSettings",
        FontMode::Unsupported => "unsupported",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_paths_normalize_to_table_keys() {
        assert_eq!(normalize_exe(r"C:\Windows\System32\NOTEPAD.EXE"), "notepad.exe");
        assert_eq!(normalize_exe("  Telegram "), "telegram.exe");
        assert_eq!(normalize_exe(r"\\?\C:\x\chrome.exe"), "chrome.exe");
        assert_eq!(normalize_exe(""), "");
    }

    #[test]
    fn known_apps_answer_the_capability_question_honestly() {
        let p = Policy::with_defaults();
        // Office can be restyled for real.
        assert_eq!(p.rule_for("winword.exe").font, FontMode::Com);
        assert!(AppAccess::Com.can_set_font());
        // A chat app cannot, without injection — so the table says so.
        let tg = p.rule_for(r"C:\Users\x\AppData\Roaming\Telegram Desktop\Telegram.exe");
        assert_eq!(tg.access, AppAccess::UIA);
        assert_eq!(tg.font, FontMode::OwnSettings);
        assert!(AppAccess::UIA.can_fix_text());
        // Terminals are never rewritten.
        assert_eq!(p.rule_for("powershell.exe").text, TextMode::Off);
    }

    #[test]
    fn unknown_apps_get_clipboard_but_not_font() {
        let p = Policy::with_defaults();
        let r = p.rule_for("mystery-app.exe");
        assert_eq!(r.text, TextMode::Clipboard);
        assert_eq!(r.font, FontMode::Off);
        assert_eq!(r.family, None, "a font-less rule must not gain a family");
    }

    #[test]
    fn default_family_fills_in_only_when_a_font_door_exists() {
        let p = Policy::with_defaults();
        assert_eq!(p.rule_for("winword.exe").family.as_deref(), Some("Vazirmatn"));
        assert_eq!(p.rule_for("notepad.exe").family.as_deref(), Some("Vazirmatn"));
        assert_eq!(p.rule_for("unknown.exe").family, None);
    }

    #[test]
    fn patch_adds_new_apps_and_keeps_unmentioned_fields() {
        let base = Policy::with_defaults();
        let patch = serde_json::json!({
            "apps": {
                "MyTool.exe": { "text": "selection", "font": "setFont", "family": "Estedad", "size": 12 },
                "winword.exe": { "size": 14 }
            }
        });
        let merged = base.merged(&patch);
        let my = merged.rule_for("MyTool.exe");
        assert_eq!(my.text, TextMode::Selection);
        assert_eq!(my.font, FontMode::SetFont);
        assert_eq!(my.family.as_deref(), Some("Estedad"));
        assert_eq!(my.size, Some(12.0));
        // winword keeps COM font mode and gains only the size.
        let ww = merged.rule_for("winword.exe");
        assert_eq!(ww.font, FontMode::Com);
        assert_eq!(ww.size, Some(14.0));
        assert_eq!(ww.text, TextMode::Selection);
    }

    #[test]
    fn patch_rejects_junk_without_losing_the_rest() {
        let base = Policy::with_defaults();
        let merged = base.merged(&serde_json::json!({
            "defaultFamily": "   ",
            "apps": { "winword.exe": { "text": "nonsense", "font": 42, "size": 1e9 }, "": { "text": "selection" } }
        }));
        assert_eq!(merged.default_family, "Vazirmatn");
        let ww = merged.rule_for("winword.exe");
        assert_eq!(ww.text, TextMode::Selection, "bad value must keep the previous one");
        assert_eq!(ww.font, FontMode::Com);
        assert_eq!(ww.size, Some(400.0), "absurd sizes are clamped");
        assert!(!merged.apps.contains_key(""));
    }

    #[test]
    fn round_trip_through_json_keeps_only_deviations() {
        let base = Policy::with_defaults();
        assert_eq!(base.to_json()["apps"].as_object().unwrap().len(), 0, "defaults store nothing");
        let mut changed = base.clone();
        changed.apps.insert("winword.exe".into(), AppRule::new(AppAccess::Com, TextMode::Off, FontMode::Off));
        let json = changed.to_json();
        assert!(json["apps"].get("winword.exe").is_some());
        let revived = base.merged(&json);
        assert_eq!(revived.rule_for("winword.exe").text, TextMode::Off);
    }

    #[test]
    fn defaults_to_ctrl_alt_f() {
        // The live test caught this: the default was written as 0x0002|0x0008, which is
        // Ctrl+Win+F — reserved by Windows 11, so RegisterHotKey failed and the hotkey
        // did nothing while every unit test stayed green. The mask pair is pinned here
        // and cross-checked against the human-readable form the UI shows.
        let p = Policy::with_defaults();
        assert_eq!(p.fix_hotkey_mods, 0x0001 | 0x0002);
        assert_eq!(p.fix_hotkey_vk, 0x46);
        assert_eq!(
            crate::hotkey::describe(p.fix_hotkey_mods, p.fix_hotkey_vk),
            "Ctrl+Alt+F"
        );
        // Guard against the specific mistake rather than the general one.
        assert_ne!(p.fix_hotkey_mods & 0x0008, 0x0008, "MOD_WIN must not be in the default");
    }

    #[test]
    fn font_size_clamp_is_symmetric() {
        let base = Policy::with_defaults();
        let lo = base.merged(&serde_json::json!({ "apps": { "a.exe": { "size": -5 } } }));
        assert_eq!(lo.rule_for("a.exe").size, Some(4.0));
    }
}
