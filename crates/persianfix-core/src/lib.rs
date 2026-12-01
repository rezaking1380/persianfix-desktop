//! PersianFix core — the Persian typography engine.
//!
//! This is a faithful port of the behaviour that `browser-extension/lib/textfix.js`
//! and `browser-extension/lib/detect.js` established in v2, which is the only
//! implementation that ever had a passing regression suite. The port is
//! deliberately *behaviour-identical* rather than "improved": every step keeps the
//! original order and the original regex semantics, because a proofreading engine
//! is only trustworthy when its output is predictable.
//!
//! Design rules:
//! - **Zero dependencies.** Same claim the original core made, so it builds on
//!   Windows, Linux and macOS with nothing but a Rust toolchain, and can be linked
//!   into the Tauri app, the CLI, the native host and the cross-app service
//!   without pulling a dependency graph into each of them.
//! - **No lookahead-free-regex shortcuts.** The v2 rules use lookaheads
//!   (`(?!\d)`, `(?=W)`, `(?=$|[^L])`); the `regex` crate cannot express those, so
//!   each rule is an explicit scan. That is also what makes the backtracking of
//!   `ن?می` and the ordered suffix list observable instead of accidental.
//! - **Char indices, not byte offsets.** `find_run_before` mirrors the JS helper,
//!   which works on string indices; here every offset is a `char` index so callers
//!   never slice through a multi-byte Persian letter.

pub mod chars;
pub mod detect;
pub mod fix;
pub mod layout;

pub use chars::{AR_DIGITS, FA_DIGITS, KASHIDA, ZWNJ};
pub use detect::{AppPolicy, FontClass, Settings};
pub use fix::{DigitMode, FixOptions, FixResult, fix_persian, stats, to_english_digits, to_persian_digits};
pub use layout::{Conversion, Direction, Layout, Request, Script, char_class, convert_layout,
                 dominant_script, find_run_before};

/// Library version, kept in step with the workspace version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// One-call convenience used by every frontend: fix the text and report what
/// happened, so a UI can show "3 corrections" without re-scanning.
pub fn fix_text(text: &str, opts: &FixOptions) -> FixResult {
    FixResult::new(text, opts)
}
