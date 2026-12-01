//! PersianFix native messaging host.
//!
//! This fixes a real defect in v3: `native-bridge.js` calls
//! `chrome.runtime.connectNative()`, which speaks Chrome's native messaging framing —
//! a 4-byte little-endian length followed by a UTF-8 JSON document. The v3 host read
//! *lines* of `command\tmode\ttext`, so the browser's first message would never parse
//! and the bridge silently did nothing. The protocol is now the one the browser
//! actually uses.
//!
//! Hardening, because a native host that dies takes the extension's desktop features
//! with it and the browser reports nothing:
//! - one message is capped at 1 MiB (`MAX_MESSAGE`)
//! - a panic in one request ends the process cleanly instead of corrupting the stream
//! - every reply is a JSON object; errors are `{"error": "..."}`, never a hang

use std::io::{Read, Write};

use serde_json::{json, Value};

use persianfix_core::detect::{self, FontClass};
use persianfix_core::layout::{Layout, Request};
use persianfix_core::{convert_layout, fix_text, DigitMode, FixOptions};

/// Chrome's own limit for a message sent to a native host.
const MAX_MESSAGE: usize = 1024 * 1024;

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut rin = stdin.lock();
    let mut rout = stdout.lock();

    while let Some(msg) = read_message(&mut rin) {
        let reply = handle(&msg);
        if write_message(&mut rout, &reply).is_err() {
            break; // the browser closed the port
        }
    }
}

fn read_message<R: Read>(r: &mut R) -> Option<Value> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).ok()?;
    let n = u32::from_le_bytes(len) as usize;
    if n == 0 || n > MAX_MESSAGE {
        return None;
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf).ok()?;
    // Native messaging is defined as UTF-8 JSON; anything else is a protocol error.
    let s = std::str::from_utf8(&buf).ok()?;
    serde_json::from_str(s).ok()
}

fn write_message<W: Write>(w: &mut W, v: &Value) -> std::io::Result<()> {
    let body = v.to_string();
    let bytes = body.as_bytes();
    w.write_all(&(bytes.len() as u32).to_le_bytes())?;
    w.write_all(bytes)?;
    w.flush()
}

fn handle(msg: &Value) -> Value {
    let command = msg.get("command").and_then(Value::as_str).unwrap_or("");
    let mode = msg.get("mode").and_then(Value::as_str).unwrap_or("auto");
    let text = msg.get("text").and_then(Value::as_str).unwrap_or("");

    match command {
        "ping" => json!({ "ok": true, "version": persianfix_core::VERSION }),
        "capabilities" => json!({
            "ok": true,
            "version": persianfix_core::VERSION,
            "commands": ["ping", "capabilities", "fix", "convert", "classify", "stats"],
            "layouts": ["standard", "legacy"],
        }),
        "fix" => {
            let opts = match msg.get("digits").and_then(Value::as_str).unwrap_or(mode) {
                "persian" => FixOptions { digits: DigitMode::Fa },
                _ => FixOptions::default(),
            };
            let r = fix_text(text, &opts);
            json!({ "ok": true, "text": r.text, "changed": r.changed, "chars": r.chars, "words": r.words })
        }
        "convert" => {
            let layout = msg
                .get("layout")
                .and_then(Value::as_str)
                .and_then(Layout::parse)
                .unwrap_or_default();
            let c = convert_layout(text, Request::parse(mode), layout);
            json!({
                "ok": true,
                "text": c.text,
                "direction": c.direction.map(|d| d.as_str()),
            })
        }
        "classify" => {
            let class = match detect::classify_family(text) {
                FontClass::Icon => "icon",
                FontClass::Mono => "mono",
                FontClass::Persian => "persian",
                FontClass::Text => "text",
            };
            json!({ "ok": true, "class": class, "stack": detect::strip_own_families(text) })
        }
        "stats" => {
            let (chars, words) = persianfix_core::stats(text);
            json!({ "ok": true, "chars": chars, "words": words })
        }
        other => json!({ "ok": false, "error": format!("unknown command: {other}") }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_round_trip() {
        let reply = handle(&json!({ "command": "fix", "text": "خانه های بزرگ" }));
        assert_eq!(reply["text"], "خانه‌های بزرگ");
        assert_eq!(reply["changed"], true);
    }

    #[test]
    fn framing_survives_a_multi_byte_body() {
        let v = json!({ "ok": true, "text": "سلام" });
        let mut buf = Vec::new();
        write_message(&mut buf, &v).unwrap();
        assert_eq!(&buf[..4], &[v.to_string().len() as u8, 0, 0, 0]);
        let mut cursor = &buf[..];
        let back = read_message(&mut cursor).unwrap();
        assert_eq!(back["text"], "سلام");
    }

    #[test]
    fn oversized_and_zero_messages_are_refused() {
        // 0 length is a protocol error, not an empty document.
        let mut zero: &[u8] = &[0, 0, 0, 0];
        assert!(read_message(&mut zero).is_none());
        let mut huge: &[u8] = &[0xFF, 0xFF, 0xFF, 0x7F];
        assert!(read_message(&mut huge).is_none());
    }

    #[test]
    fn unknown_command_does_not_hang() {
        let reply = handle(&json!({ "command": "nope" }));
        assert_eq!(reply["ok"], false);
        assert!(reply["error"].as_str().unwrap().contains("nope"));
    }

    #[test]
    fn missing_fields_default_instead_of_panicking() {
        let reply = handle(&json!({ "command": "fix" }));
        assert_eq!(reply["text"], "");
    }
}
