# Native messaging registration

`persianfix-host` is the bridge between the browser extension and the Rust engine. It
lets the extension use the same rules as the desktop app and the service, instead of
keeping a second copy of the logic in JavaScript.

## Protocol

Chrome's `runtime.connectNative()` frames every message as **a 4-byte little-endian
length, then a UTF-8 JSON document**. The host speaks exactly that.

> v3.0.0 shipped a host that read `command\tmode\ttext` *lines*. That is not the native
> messaging format, so the browser's first message never parsed and `native-bridge.js`
> silently resolved `null` on every request. v4 fixes the framing.

Requests:

| command    | fields              | reply                                              |
|------------|---------------------|----------------------------------------------------|
| `ping`     | –                   | `{"ok":true,"version":"4.0.0"}`                    |
| `fix`      | `text`, `digits?`   | `{"ok":true,"text":…,"changed":…,"chars":…,"words":…}` |
| `convert`  | `text`, `mode`, `layout?` | `{"ok":true,"text":…,"direction":"toFa"\|"toEn"\|null}` |
| `classify` | `text` (font stack) | `{"ok":true,"class":"icon\|mono\|persian\|text","clean":…}` |
| `stats`    | `text`              | `{"ok":true,"chars":…,"words":…}`                  |

One message is capped at 1 MiB and a bad message returns `{"ok":false,"error":…}` rather
than closing the port.

## Build

```sh
cargo build --release -p persianfix-host
```

The binary lands in `target/release/persianfix-host.exe` on Windows.

## Register

Write a manifest whose `path` is the **absolute** host path and whose `allowed_origins`
carries the extension ID. The ID only exists after the browser loads the extension, so
fill it in last.

Windows locations:

- Chrome: `%LOCALAPPDATA%\Google\Chrome\User Data\NativeMessagingHosts\`
- Edge: `%LOCALAPPDATA%\Microsoft\Edge\NativeMessagingHosts\`
- Brave: `%LOCALAPPDATA%\BraveSoftware\Brave-Browser\User Data\NativeMessagingHosts\`

Linux: `~/.config/google-chrome/NativeMessagingHosts/`
macOS: `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/`

See `com.persianfix.host.example.json` for the file itself. Firefox uses
`native_manifest.json` naming and a `allowed_extensions` key instead.

## Trust boundary

The host receives text from a web page and returns text. It has no network access, writes
nothing to disk, and the engine it calls is pure string-to-string. It is still worth
remembering that a malicious page can make it process arbitrary input — which is why
`fix_persian` is linear in the input size and refuses text with no Arabic-script letter
before doing any work.
