//! Font-family classification, host matching and settings — the pure half of
//! `detect.js`, plus the per-application shape the cross-app engine needs.
//!
//! This module is what makes "change the font of the app I pick" a *safe* feature:
//! instead of injecting into other processes, PersianFix keeps a policy table
//! (which app, which font, which rules) and applies it through each app's own
//! supported door — COM for Office, CSS for browsers, the app's own settings for
//! chat clients, window messages for classic Win32 controls.

use crate::chars::{is_ar_letter, is_latin_letter, is_rtl_char};

/// A font is *generic*, *monospace*, an *icon* font, or a real text face. Icon fonts
/// must never be restyled: turning a glyph into a letter is a visible corruption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontClass {
    Text,
    Mono,
    Icon,
    /// Already a Persian face, so restyling it would only fight the author's choice.
    Persian,
}

/// Names that mean "this site already ships a Persian font". Copied verbatim from
/// detect.js — v3's core dropped this list, which is why it kept re-styling pages
/// that were already correct.
pub const KNOWN_PERSIAN_FONTS: &[&str] = &[
    "vazir", "vazirmatn", "shabnam", "sahel", "samim", "tanha", "parastoo", "gandom", "nahid",
    "mikhak", "iransans", "iranyekan", "iraniansans", "yekan", "yekanbakh", "estedad", "peyda",
    "morabba", "kalameh", "anjoman", "dana", "lalezar", "bnazanin", "btitr", "bmitra", "blotus",
    "byekan", "bkoodak", "broya", "xbroya", "xbniloofar", "xbzar", "nazanin", "notonaskharabic",
    "notosansarabic", "notokufiarabic", "notonastaliqurdu", "markazitext", "amiri", "harmattan",
    "scheherazade", "ibmplexsansarabic",
];

/// `norm(s)`: case-folded, with whitespace/underscore/hyphen runs removed.
pub fn norm_family(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if !(c == ' ' || c == '_' || c == '-' || c == '\t' || c == '\n' || c == '\r') {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// Split a CSS `font-family` value into family names, dropping quotes.
pub fn split_families(f: &str) -> Vec<String> {
    f.split(',')
        .map(|s| {
            let t = s.trim();
            let t = t.strip_prefix(['\'', '"']).unwrap_or(t);
            let t = t.strip_suffix(['\'', '"']).unwrap_or(t);
            t.to_string()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// The families PersianFix itself installs, which must be stripped before reading a
/// page's real font stack.
const OWN_FAMILIES: [&str; 3] = ["PF Vazirmatn", "PF Vazirmatn Digits", "PFUserFont"];

pub fn is_own_family(f: &str) -> bool {
    let l = f.to_lowercase();
    OWN_FAMILIES.iter().any(|o| l == o.to_lowercase())
}

/// Remove our own families and re-quote what needs it.
pub fn strip_own_families(f: &str) -> String {
    split_families(f)
        .into_iter()
        .filter(|x| !is_own_family(x))
        .map(|x| {
            let bare = x.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
            if bare {
                x
            } else {
                format!("\"{}\"", x.replace('"', ""))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `[\s-]?` — at most one space or hyphen between two literal parts.
fn contains_opt_sep(hay: &str, a: &str, b: &str) -> bool {
    let mut from = 0;
    while let Some(pos) = hay[from..].find(a) {
        let after = pos + a.len() + from;
        // direct concatenation
        if hay[after..].starts_with(b) {
            return true;
        }
        // exactly one separator character
        if let Some(next) = hay[after..].chars().next() {
            if (next == ' ' || next == '-') && hay[after + next.len_utf8()..].starts_with(b) {
                return true;
            }
        }
        from = pos + 1;
    }
    false
}

/// JS `\b` around an ASCII word char, evaluated against the lowercased family name.
fn word_boundary_at(hay: &[char], idx: usize) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let before = idx > 0 && word(hay[idx - 1]);
    let after = idx < hay.len() && word(hay[idx]);
    before != after
}

/// `\bmono(space)?\b`
fn mono_word(hay: &str) -> bool {
    let v: Vec<char> = hay.chars().collect();
    let lit = |at: usize, w: &str| -> bool {
        let wc: Vec<char> = w.chars().collect();
        at + wc.len() <= v.len() && wc.iter().enumerate().all(|(k, c)| v[at + k] == *c)
    };
    let mut i = 0;
    while i < v.len() {
        if lit(i, "mono") && word_boundary_at(&v, i) {
            let after_mono = i + 4;
            if lit(after_mono, "space") && word_boundary_at(&v, after_mono + 5) {
                return true;
            }
            if word_boundary_at(&v, after_mono) {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// `isIconFamily`: matches ANY family in the chain — deliberately fail-closed.
pub fn is_icon_family(f: &str) -> bool {
    split_families(f).into_iter().any(|fam| {
        let h = fam.to_lowercase();
        contains_opt_sep(&h, "font", "awesome")
            || contains_opt_sep(&h, "material", "icon")
            || contains_opt_sep(&h, "material", "symbol")
            || contains_opt_sep(&h, "bootstrap", "icon")
            || h.contains("glyphicon")
            || h.contains("flaticon")
            || h.contains("icomoon")
            || starts_with_icon_variant(&h)
            || contains_opt_sep(&h, "icon", "font")
            || starts_with_named_icon(&h)
            || h.contains("dashicon")
            || h.contains("codicon")
            || h == "icon"
            || h == "icons"
    })
}

/// `^fa[\s-]?(solid|regular|light|thin|brands|duotone)`
fn starts_with_icon_variant(h: &str) -> bool {
    if !h.starts_with("fa") {
        return false;
    }
    let rest = &h[2..];
    ["solid", "regular", "light", "thin", "brands", "duotone"]
        .iter()
        .any(|v| rest.starts_with(v))
        || rest
            .strip_prefix([' ', '-'])
            .map(|r| ["solid", "regular", "light", "thin", "brands", "duotone"].iter().any(|v| r.starts_with(v)))
            .unwrap_or(false)
}

/// `^(remix|ion|feather|tabler|line)[\s-]?icons?`
fn starts_with_named_icon(h: &str) -> bool {
    ["remix", "ion", "feather", "tabler", "line"]
        .iter()
        .any(|p| h.starts_with(p) && contains_opt_sep(h, p, "icon"))
}

/// `isMonoFamily`: only the *first* family decides, so a `monospace` fallback at the
/// end of a chain does not make the text mono.
pub fn is_mono_family(f: &str) -> bool {
    let first = match split_families(f).into_iter().next() {
        Some(x) => x,
        None => return false,
    };
    let h = first.to_lowercase();
    if h == "monospace" {
        return true;
    }
    mono_word(&h)
        || h.contains("courier")
        || h.contains("consolas")
        || h.contains("menlo")
        || h.contains("monaco")
        || contains_opt_sep(&h, "lucida", "console")
        || contains_opt_sep(&h, "source", "code")
        || contains_opt_sep(&h, "fira", "code")
        || h.contains("jetbrains")
        || h.contains("cascadia")
        || h.contains("sfmono")
        || h.ends_with("mono")
}

/// `hasKnownPersianFamily`: normalized exact match, or prefix match for names long
/// enough that a prefix cannot be an accident.
pub fn has_known_persian_family(f: &str) -> bool {
    split_families(f).into_iter().any(|fam| {
        let n = norm_family(&fam);
        KNOWN_PERSIAN_FONTS.iter().any(|k| n == *k || (k.chars().count() >= 5 && n.starts_with(k)))
    })
}

/// Classify a font stack the way the v2 content script does, in the same priority
/// order: icon, then mono, then already-Persian, then ordinary text.
pub fn classify_family(f: &str) -> FontClass {
    if is_icon_family(f) {
        FontClass::Icon
    } else if is_mono_family(f) {
        FontClass::Mono
    } else if has_known_persian_family(f) {
        FontClass::Persian
    } else {
        FontClass::Text
    }
}

// ---------------------------------------------------------------------------
// Script detection

pub fn has_persian(t: &str) -> bool {
    t.chars().any(is_ar_letter)
}

pub fn has_rtl(t: &str) -> bool {
    t.chars().any(is_rtl_char)
}

/// The direction implied by the first strongly directional character.
/// JS: `RTL_REGEX.test(ch)` first, then `[A-Za-z\u00C0-\u024F\u0370-\u03FF\u0400-\u04FF]`.
pub fn first_strong(text: &str) -> Option<&'static str> {
    for c in text.chars() {
        if is_rtl_char(c) {
            return Some("rtl");
        }
        if matches!(
            c,
            'A'..='Z'
                | 'a'..='z'
                | '\u{00C0}'..='\u{024F}'
                | '\u{0370}'..='\u{03FF}'
                | '\u{0400}'..='\u{04FF}'
        ) {
            return Some("ltr");
        }
    }
    None
}

/// `isPersianDominant`: used by "smart digits" so numbers inside an English sentence
/// stay Latin.
pub fn is_persian_dominant(text: &str) -> bool {
    let (mut fa, mut en) = (0usize, 0usize);
    for c in text.chars() {
        if is_ar_letter(c) {
            fa += 1;
        } else if is_latin_letter(c) {
            en += 1;
        }
    }
    fa > 0 && en <= fa / 4
}

// ---------------------------------------------------------------------------
// Host matching

pub fn normalize_domain(d: &str) -> String {
    let mut n = d.trim().to_lowercase();
    if n.ends_with('.') {
        n.pop();
    }
    if let Some(stripped) = n.strip_prefix("www.") {
        n = stripped.to_string();
    }
    n
}

/// Match a host against a pattern, where `*.example.com` covers subdomains.
pub fn host_matches(d: &str, p: &str) -> bool {
    if d.is_empty() || p.is_empty() {
        return false;
    }
    let nd = normalize_domain(d);
    let np = normalize_domain(p);
    if np == nd {
        return true;
    }
    if let Some(b) = np.strip_prefix("*.") {
        // normalize_domain strips `www.` from patterns too, so re-check the raw form.
        let raw = p.trim().to_lowercase();
        let base = raw.strip_prefix("*.").unwrap_or(b);
        let base = normalize_domain(base);
        return nd == base || nd.ends_with(&format!(".{base}"));
    }
    false
}

/// Ordered key/value table; insertion order decides which pattern wins.
pub type HostMap<V> = Vec<(String, V)>;

pub fn lookup_host<'a, V>(map: &'a HostMap<V>, host: &str) -> Option<&'a V> {
    let n = normalize_domain(host);
    for (p, v) in map {
        if normalize_domain(p) == n {
            return Some(v);
        }
    }
    for (p, v) in map {
        if host_matches(&n, p) {
            return Some(v);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Settings

/// The v2 defaults, kept as the single source of truth for every frontend.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub master_enabled: bool,
    /// `auto` | `smart` | `persian`
    pub digit_mode: String,
    pub exclusion_list: Vec<String>,
    /// host -> enabled
    pub site_overrides: HostMap<bool>,
    /// host -> `vazirmatn` | `custom`
    pub site_fonts: HostMap<String>,
    pub use_custom_font: bool,
    /// 80..=150, applied as `size-adjust` to Persian glyphs only.
    pub font_scale: i32,
    /// 0 = site default, otherwise 1.0..=3.0.
    pub line_height: f64,
    pub style_inputs: bool,
    pub editor_enabled: bool,
    /// `standard` | `legacy`
    pub kb_layout: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            master_enabled: true,
            digit_mode: "auto".into(),
            exclusion_list: Vec::new(),
            site_overrides: Vec::new(),
            site_fonts: Vec::new(),
            use_custom_font: false,
            font_scale: 100,
            line_height: 0.0,
            style_inputs: true,
            editor_enabled: true,
            kb_layout: "standard".into(),
        }
    }
}

fn valid_host(h: &str) -> bool {
    let t = h.trim();
    if t.is_empty() {
        return false;
    }
    let body = t.strip_prefix("*.").unwrap_or(t);
    if body.is_empty() {
        return false;
    }
    body.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

impl Settings {
    /// `isSiteEnabled`
    pub fn is_site_allowed(&self, d: &str) -> bool {
        if let Some(v) = lookup_host(&self.site_overrides, d) {
            return *v;
        }
        !self.exclusion_list.iter().any(|p| host_matches(d, p))
    }

    pub fn is_site_enabled(&self, d: &str) -> bool {
        self.master_enabled && self.is_site_allowed(d)
    }

    /// `siteFontFor`
    pub fn site_font_for(&self, d: &str) -> &str {
        lookup_host(&self.site_fonts, d).map(|s| s.as_str()).unwrap_or("auto")
    }

    /// `sanitize`: clamp and drop junk from imported/stored settings.
    pub fn sanitize(raw: Option<&Settings>) -> Settings {
        // The JS version accepts arbitrary JSON; the Rust boundary does that mapping
        // in the consumer crate, so here `None` means "defaults".
        let Some(raw) = raw else { return Settings::default() };
        let mut s = Settings::default();
        s.master_enabled = raw.master_enabled;
        s.use_custom_font = raw.use_custom_font;
        s.style_inputs = raw.style_inputs;
        s.editor_enabled = raw.editor_enabled;
        if ["auto", "smart", "persian"].contains(&raw.digit_mode.as_str()) {
            s.digit_mode = raw.digit_mode.clone();
        }
        if ["standard", "legacy"].contains(&raw.kb_layout.as_str()) {
            s.kb_layout = raw.kb_layout.clone();
        }
        s.font_scale = raw.font_scale.clamp(80, 150);
        s.line_height = if raw.line_height == 0.0 { 0.0 } else { raw.line_height.clamp(1.0, 3.0) };
        s.exclusion_list = {
            let mut out: Vec<String> = Vec::new();
            for h in &raw.exclusion_list {
                if valid_host(h) {
                    let n = normalize_domain(h);
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
            out
        };
        for (h, v) in &raw.site_overrides {
            if valid_host(h) {
                s.site_overrides.push((normalize_domain(h), *v));
            }
        }
        for (h, v) in &raw.site_fonts {
            if valid_host(h) && ["vazirmatn", "custom"].contains(&v.as_str()) {
                s.site_fonts.push((normalize_domain(h), v.clone()));
            }
        }
        s
    }
}

// ---------------------------------------------------------------------------
// Per-application policy — the cross-app half

/// How PersianFix may legitimately touch one application. Every variant is a door the
/// target application already has; none of them is code injection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppAccess {
    /// Office: full control of text *and* font through COM.
    Com,
    /// Browsers: text and font through the extension + native host.
    NativeHost,
    /// Chat/desktop apps: text via UI Automation, font only via their own settings.
    UIA,
    /// Classic Win32 edit controls: text via UIA, font via WM_SETFONT.
    Win32,
    /// The app exposes its own settings (file or UI) that PersianFix can drive.
    OwnSettings,
    /// Nothing safe is possible; the app is read-only for PersianFix.
    None,
}

impl AppAccess {
    /// Whether text can be corrected in this kind of app without injection.
    pub fn can_fix_text(self) -> bool {
        !matches!(self, AppAccess::None)
    }

    /// Whether the *font of the application itself* can be changed without injection.
    /// This is the honest answer to "any app I choose": only apps that publish a door.
    pub fn can_set_font(self) -> bool {
        matches!(self, AppAccess::Com | AppAccess::NativeHost | AppAccess::Win32 | AppAccess::OwnSettings)
    }

    /// One-line description of the mechanism, for the UI and for `--explain`.
    pub fn describe(self) -> &'static str {
        match self {
            AppAccess::Com => "COM automation: text and font, full control",
            AppAccess::NativeHost => "extension + native host: page text and CSS font",
            AppAccess::UIA => "UI Automation: text only; font via the app's own settings",
            AppAccess::Win32 => "UI Automation for text, WM_SETFONT for classic controls",
            AppAccess::OwnSettings => "the app's own settings file is edited",
            AppAccess::None => "no safe door; read-only",
        }
    }

    pub fn parse(s: &str) -> Option<AppAccess> {
        match s {
            "com" => Some(AppAccess::Com),
            "native-host" => Some(AppAccess::NativeHost),
            "uia" => Some(AppAccess::UIA),
            "win32" => Some(AppAccess::Win32),
            "own-settings" => Some(AppAccess::OwnSettings),
            "none" => Some(AppAccess::None),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AppAccess::Com => "com",
            AppAccess::NativeHost => "native-host",
            AppAccess::UIA => "uia",
            AppAccess::Win32 => "win32",
            AppAccess::OwnSettings => "own-settings",
            AppAccess::None => "none",
        }
    }
}

/// A rule for one application.
#[derive(Clone, Debug, PartialEq)]
pub struct AppPolicy {
    /// Executable name, lowercased, e.g. `telegram.exe`.
    pub exe: String,
    pub access: AppAccess,
    /// Fix text on copy/clipboard.
    pub fix_clipboard: bool,
    /// Offer a "fix selection" hotkey in this app.
    pub hotkey_enabled: bool,
    /// Force a font, where the app's own door allows it.
    pub font: Option<String>,
    pub font_size: Option<f64>,
    /// KB layout used when converting mistyped text in this app.
    pub kb_layout: String,
}

impl Default for AppPolicy {
    fn default() -> Self {
        AppPolicy {
            exe: String::new(),
            access: AppAccess::UIA,
            fix_clipboard: true,
            hotkey_enabled: true,
            font: None,
            font_size: None,
            kb_layout: "standard".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLAUDE_CHAIN: &str = "Styrene B, Styrene A, ui-sans-serif, system-ui, -apple-system, \"Segoe UI\", Roboto, Helvetica, Arial, sans-serif";

    #[test]
    fn claude_fallback_chain_is_not_persian() {
        assert!(!has_known_persian_family(CLAUDE_CHAIN));
    }

    #[test]
    fn generic_system_chain_is_not_persian() {
        assert!(!has_known_persian_family(
            "-apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, sans-serif"
        ));
    }

    #[test]
    fn persian_primaries_are_detected() {
        for chain in ["Vazirmatn, sans-serif", "\"IRANSansX\", Arial", "B Nazanin", "Estedad", "Noto Naskh Arabic"] {
            assert!(has_known_persian_family(chain), "{chain}");
        }
    }

    #[test]
    fn tahoma_is_generic_by_contract() {
        assert!(!has_known_persian_family("Tahoma"));
    }

    #[test]
    fn normalized_matching() {
        assert!(has_known_persian_family("Iran Sans Web"));
        assert!(has_known_persian_family("IRANYekan"));
    }

    #[test]
    fn no_substring_false_positive() {
        assert!(!has_known_persian_family("DurantLight, Arial"));
        assert!(has_known_persian_family("Sahel Black"));
    }

    #[test]
    fn mono_only_when_primary() {
        assert!(!is_mono_family("MySiteFont, monospace"));
        assert!(is_mono_family("Consolas, monospace"));
        assert!(is_mono_family("monospace"));
        assert!(is_mono_family("JetBrains Mono"));
    }

    #[test]
    fn icon_fonts_anywhere_in_chain() {
        assert!(is_icon_family("Font Awesome 6 Free, sans-serif"));
        assert!(is_icon_family("Material Symbols Outlined"));
        assert!(is_icon_family("MyFont, \"Font Awesome 6 Free\""));
    }

    #[test]
    fn script_detection() {
        assert!(has_persian("سلام"));
        assert!(!has_persian("hello"));
        assert!(!has_persian(""));
        assert_eq!(first_strong("سلام hello"), Some("rtl"));
        assert_eq!(first_strong("hello سلام"), Some("ltr"));
        assert_eq!(first_strong("123"), None);
        assert!(is_persian_dominant("سلام ۱۲۳"));
        assert!(!is_persian_dominant("this is mostly english متن"));
    }

    #[test]
    fn site_enablement() {
        let mut s = Settings::default();
        s.master_enabled = false;
        assert!(!s.is_site_enabled("example.com"));

        let mut s = Settings::default();
        s.site_overrides.push(("claude.ai".into(), true));
        s.exclusion_list.push("claude.ai".into());
        assert!(s.is_site_enabled("claude.ai"));

        let mut s = Settings::default();
        s.site_overrides.push(("claude.ai".into(), false));
        assert!(!s.is_site_enabled("claude.ai"));

        let mut s = Settings::default();
        s.site_overrides.push(("*.example.com".into(), true));
        assert!(s.is_site_enabled("a.example.com"));
        assert!(s.is_site_enabled("other.com"));
        s.master_enabled = false;
        assert!(!s.is_site_enabled("a.example.com"));

        let mut s = Settings::default();
        s.exclusion_list.push("claude.ai".into());
        assert!(!s.is_site_enabled("www.claude.ai"));
    }

    #[test]
    fn sanitize_clamps() {
        let mut raw = Settings::default();
        raw.font_scale = 999;
        raw.digit_mode = "h4x".into();
        raw.line_height = 99.0;
        let s = Settings::sanitize(Some(&raw));
        assert_eq!(s.font_scale, 150);
        assert_eq!(s.digit_mode, "auto");
        assert_eq!(s.line_height, 3.0);
        assert_eq!(Settings::sanitize(None), Settings::default());
    }

    #[test]
    fn sanitize_filters_bad_hosts() {
        let mut raw = Settings::default();
        raw.site_overrides.push(("ok.com".into(), true));
        raw.site_overrides.push(("bad host!".into(), false));
        let s = Settings::sanitize(Some(&raw));
        assert_eq!(s.site_overrides, vec![("ok.com".to_string(), true)]);
    }

    #[test]
    fn own_families_are_stripped() {
        assert_eq!(strip_own_families("PF Vazirmatn, Tahoma"), "Tahoma");
        assert_eq!(strip_own_families("PF Vazirmatn Digits, \"Segoe UI\""), "\"Segoe UI\"");
    }

    #[test]
    fn classify_priority() {
        assert_eq!(classify_family("Font Awesome"), FontClass::Icon);
        assert_eq!(classify_family("Consolas, monospace"), FontClass::Mono);
        assert_eq!(classify_family("Vazirmatn, sans-serif"), FontClass::Persian);
        assert_eq!(classify_family("Arial"), FontClass::Text);
    }
}
