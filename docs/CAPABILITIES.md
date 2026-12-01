# What PersianFix can and cannot do to another application

The request was: *let the app change the format and font of any application I choose.*
On Windows that splits into two different problems with two different answers, and the
honest answer is the useful one.

## Text — yes, everywhere, by one of three doors

| Door | Works in | How | Side effects |
|---|---|---|---|
| **UI Automation `ValuePattern`** | Win32 `EDIT`, WPF, WinForms, WinUI, Chromium `<input>` | read the field, rewrite it | none; no keystrokes, no clipboard |
| **`WM_SETTEXT`** | classic Win32 controls | user32 marshals the string into the target process | raises `EN_CHANGE` like a real edit |
| **Clipboard** | every application that supports paste | read the copy, fix it, write it back | the clipboard changes; suppressed-echo guard prevents a loop |

Chromium **contenteditable** regions (the chat box in most web apps, and this very
application) expose `TextPattern` rather than `ValuePattern`, and windows-rs does not
generate `ITextRangeProvider::SetText`. So for those, the clipboard route is the answer.
That is a fact about the platform, not a shortcut.

## Font — only where the application publishes a door

| Application | Font | Door | Verified on this machine |
|---|---|---|---|
| Word / Excel / PowerPoint / Outlook | **yes** | COM automation via PowerShell | mechanism and the "not running" path; the live write needs Word open |
| Chrome / Edge / Brave / Vivaldi / Opera / Firefox | **yes** | extension CSS, configured through the native host | policy resolution |
| Notepad / WordPad / classic dialogs | **yes** | `WM_SETFONT` on the focused control | compile + control-class detection |
| VS Code / Cursor / Trae / Windsurf | **yes** | their `settings.json` (refused if the file uses JSONC comments) | path resolution, JSONC guard |
| Telegram / WhatsApp / Discord / Slack / Teams / Element / Signal / Obsidian / Notion | **no** | — | `--probe telegram.exe` returns an explicit refusal |
| Games, Java apps, custom-drawn UIs | **no** | — | refused |

### Why the "no" row says no

Changing the font of a process you do not own requires hooking its text renderer —
`CreateRemoteThread` + a injected DLL + detours on GDI/DirectWrite. That is what MacType
does, and it works. It also:

- breaks on Windows feature updates and on app updates,
- gets flagged by antivirus and SmartScreen,
- can crash the host application while it is holding unsaved work,
- cannot be uninstalled cleanly if the target refuses to restart.

The user asked for the safe path. So `persianfix-win` refuses, and the refusal is
reported through the same `FontReport::NoDoor` channel as a success — the UI shows *why*
instead of showing a spinner that never finishes.

## What was verified live, and what was not

The live pass ran against a real Word instance and a real resident service on this
machine. It found **four bugs that no unit test had caught** — which is the whole reason
for doing it.

### Verified live

| claim | evidence |
|---|---|
| Foreground process + window class detection | `qwenwork.exe` / `chrome.exe` / `Word` reported correctly as focus moved |
| UIA `CurrentIsPassword` on a real focused control | returned `false` through the full `CoCreateInstance → GetFocusedElement` chain |
| Policy resolution across every running app | 12 visible apps classified; `chrome`/`msedge` → `canFont=true`, `telegram` → `canFont=false` |
| Refusal without a door | `--probe telegram.exe` → `no safe font door: … no known settings file` |
| **Font applied to a real Word selection** | `Font.Name` and `Font.NameOther` became `Vazirmatn`; per-character scan of all 81 characters returned `Vazirmatn` |
| **Text corrected inside a real Word document** | paragraph 1 read back from Word: `خانه‌های بزرگ‌تر … «مثال» …` |
| **Document structure preserved** | `Paragraphs.Count` 3 → 3 |
| **Clipboard auto-fix by the running service** | `Set-Clipboard` with `این ١٢٣ مورد … صبر کن...` → clipboard became `این ۱۲۳ مورد … صبر کن…` with no direct call |
| **Global hotkey registration** | `status.json` → `registered: true`, `combo: Ctrl+Alt+F` |
| `WM_COPYDATA` control channel | `--stop` → `service stopped`, process gone |

### Bugs the live pass found

1. **`NameFarEast` is not the Persian font slot.** The code assumed it was and swallowed
   the failure in a `try/catch`. Word rejects it for Arabic-script runs
   (`0x800A16D4`, `LanguageID = msoLanguageIDMixed`). The comment is now corrected;
   `Name` + `NameOther` are what work.
2. **Paragraph marks were destroyed on write-back.** `strip_trailing_marks` dropped the
   `\r` and never re-appended it, so fixing one paragraph **merged it with the next**.
   Silent document corruption. Now `Target.marks` is captured and re-appended, with a
   round-trip unit test over seven mark shapes.
3. **The default hotkey was Ctrl+Win+F, not Ctrl+Alt+F.** `0x0002|0x0008` is
   `MOD_CONTROL|MOD_WIN`, and Windows 11 reserves Win+F, so `RegisterHotKey` failed and
   the hotkey did nothing. The unit test asserted the *intent* (`0x1|0x2`) rather than the
   constant, so it stayed green. Pinned now by `defaults_to_ctrl_alt_f`.
4. **`--stop` never worked.** The payload included its terminating NUL, JSON parsing
   rejected the trailing control character, and the command was dropped — while the tool
   printed `stop requested` regardless. The NUL is now trimmed and the exit is *verified*
   before it is reported.

Also corrected: the reported number is now **rules fired**, not the character-count delta.
A نیم‌فاصله replaces a space, so "fixed (0 chars)" was being shown for a real fix.

### Still not exercised

- `WM_SETFONT` on a classic control. WordPad was removed from this Windows build and no
  other classic-text app was focused, so the door is compile-verified only.
- Fixing a **Chromium contenteditable** region through the hotkey. UIA exposes
  `TextPattern` there and windows-rs does not generate `SetText`, so the clipboard route
  is what runs; that fallback is verified, but the in-place rewrite for web fields is not.
- Excel / PowerPoint / Outlook property paths (only Word was driven).
