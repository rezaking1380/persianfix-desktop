# PersianFix v4

Persian typography for Windows: one engine, four frontends.

```
crates/persianfix-core   the engine — pure Rust, zero dependencies
crates/persianfix-cli    persianfix.exe        fix / convert / stats / font / parity / selftest
crates/persianfix-host   persianfix-host.exe   browser native messaging host
crates/persianfix-win    persianfix-service.exe  cross-app engine: clipboard, UIA, hotkey, fonts
desktop/                 the Tauri application
browser-extension/       the v2 extension, unchanged, still the reference implementation
```

## Why this version exists

The installed 3.0.0 was built from a Rust core that had been rewritten from scratch
instead of ported. It lost نیم‌فاصله, guillemets, ellipsis, single-kashida removal, the
Shift/Caps keys (`آ`, `ژ`) and correct direction detection — and the desktop app did not
even use that core, carrying a third, weaker copy of the rules inside `src-tauri/src/lib.rs`.
Its test suite was red (`cargo test` asserted `سلام` types as `slam`; on the Persian
layout it is `sghl`), yet the release shipped anyway.

v4 has **one** engine and proves it matches the behaviour that v2 established:

| check | result |
|---|---|
| v2 JavaScript regression suite | 35 / 35 pass |
| Rust unit tests (core + win + host + app) | 69 pass |
| JavaScript ↔ Rust parity corpus | **325 / 325 identical** |
| negative control (one corrupted result) | harness fails, exit 1 |
| `persianfix selftest` on the release binary | 11 / 11 |
| live pass against real Word + real service | font and text applied, 4 bugs found and fixed |

The live pass is documented in [docs/CAPABILITIES.md](docs/CAPABILITIES.md), including the
paragraph-merge bug it caught — a defect that made every unit test greener than the code
deserved.

## Build

Everything builds offline against the local cargo registry.

```sh
cargo build --release                       # engine, CLI, host, service
cargo test  --release                       # 67 tests
node tools/parity/gen.mjs                   # 325 cases
node tools/parity/js-run.mjs                # v2 JavaScript as the oracle
cargo run --release -p persianfix -- parity tools/parity/cases.tsv tools/parity/out-rs.tsv
node tools/parity/diff.mjs                  # exit 0 when the port is faithful

cd desktop && npm run build                 # frontend
cargo build --release --manifest-path desktop/src-tauri/Cargo.toml
```

The desktop app is deliberately **outside** the cargo workspace: its `Cargo.lock` pins
`async-executor 1.14.0`, which is yanked. A fresh resolution cannot select a yanked crate,
so joining the workspace would make the offline build impossible. Keeping its lock intact
is what lets `--offline` work.

## Use

```sh
# one-shot text work
persianfix fix < note.txt
persianfix convert toFa --layout legacy < typed.txt
persianfix font 'Font Awesome, Vazirmatn'        # -> icon

# cross-app engine
persianfix-service --once                        # what can I do to the focused app?
persianfix-service --probe telegram.exe          # font door report
persianfix-service --run                         # resident: clipboard + Ctrl+Alt+F
persianfix-service --install                     # start at logon (schtasks)
persianfix-service --stop
```

State lives in `%APPDATA%\PersianFix\` — `apps.json` (policy) and `status.json`
(published by the service for the UI). No registry writes, no network.

## The one design rule worth knowing

`persianfix-win` never injects into another process. Every capability comes from a door
the target application already publishes — UI Automation, `WM_SETFONT`, COM, a settings
file, or the clipboard. Where no such door exists for fonts (Telegram, Discord, games),
the engine says so instead of doing something reckless behind your back. The full matrix,
including what was verified live on this machine and what was not, is in
[docs/CAPABILITIES.md](docs/CAPABILITIES.md).
