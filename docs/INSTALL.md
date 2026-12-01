# Installing and testing PersianFix 4.0.0

Everything below was run on this machine before writing it. Steps marked **verified**
produced the stated output here.

## The installer

```
desktop\src-tauri\target\release\bundle\nsis\PersianFix_4.0.0_x64-setup.exe   (4.32 MB)
```

It installs five files side by side, which is what the app depends on:

| file | role | version info |
|---|---|---|
| `persianfix-app.exe` | the desktop UI | PersianFix 4.0.0 |
| `persianfix-service.exe` | cross-app engine (clipboard, hotkey, fonts) | PersianFix 4.0.0 |
| `persianfix-host.exe` | browser native messaging host | PersianFix 4.0.0 |
| `persianfix.exe` | command line | PersianFix 4.0.0 |
| `WebView2Loader.dll` | WebView2 bootstrap | 1.0.3800.47 |

Install mode is `currentUser`, so **no admin prompt** and it does not touch the v3
install in `D:\PersianFix` unless you choose that folder yourself.

## Install

1. Double-click `PersianFix_4.0.0_x64-setup.exe`, or install silently to a folder:

   ```powershell
   .\PersianFix_4.0.0_x64-setup.exe /S /D=D:\PersianFix4
   ```

   `/D=` must be the **last** argument and must not be quoted.

2. Uninstall from *Settings → Apps*, or:

   ```powershell
   & "<install dir>\uninstall.exe" /S
   ```

   The uninstaller runs asynchronously. Wait a few seconds before checking, otherwise
   the registry entry looks like it survived.

## Test checklist

Run these from the install directory. Each line is what the output should look like.

### 1. Engine self-check — no GUI needed

```powershell
.\persianfix.exe selftest
```

**verified** → `selftest: ok (11 checks)`

### 2. Fix a file

```powershell
.\persianfix.exe fix --json note.txt
```

**verified** → `{"text":"خانه‌های بزرگ‌تر …","changed":true,"corrections":2,…}`

> **PowerShell encoding warning.** If the Persian text looks like `╪«╪º┘å` you have *not*
> broken anything — PowerShell 5.1 decodes the child process's UTF-8 with the console
> codepage and `Out-File` then corrupts it again. Proven on this machine: the raw stdout
> was 60 bytes of valid UTF-8 while `Out-File` produced mojibake. Fix it with either:
>
> ```powershell
> [Console]::OutputEncoding = [System.Text.Encoding]::UTF8   # then output is correct
> cmd /c ".\persianfix.exe fix note.txt > out.txt"           # raw bytes, no re-encoding
> ```
>
> Never use `>` in PowerShell to capture engine output.

### 3. Cross-app awareness

```powershell
.\persianfix-service.exe --once
```

**verified** → prints the foreground app, its window class, whether the focused field is
a password box, whether UIA can read its value, and every visible application with its
resolved capability:

```
foreground app : qwenwork.exe
focused class  : Chrome_WidgetWin_1
password field : false
uia value      : 143 chars
clipboard      : unchanged
visible apps   : 13
```

### 4. What can it do to a specific app

```powershell
.\persianfix-service.exe --probe telegram.exe
.\persianfix-service.exe --probe winword.exe
.\persianfix-service.exe --probe chrome.exe
```

**verified** — the answers differ per app and the refusals are explicit:

```
telegram → result: no safe font door: … no known settings file
chrome   → result: font applied via extension CSS
winword  → result: font applied via Office automation   (needs Word running)
```

### 5. Clipboard auto-fix (the resident pipeline)

```powershell
Start-Process .\persianfix-service.exe -ArgumentList "--run" -WindowStyle Hidden
Set-Clipboard "این ١٢٣ مورد باید اصلاح شود و صبر کن..."
Start-Sleep 3
.\persianfix-service.exe --status
Get-Clipboard
```

**verified** → `--status` shows `"lastEvent": "fixed (2 corrections)"` and the clipboard
comes back as `این ۱۲۳ مورد باید اصلاح شود و صبر کن…` — with no direct call to the engine.

Stop it with:

```powershell
.\persianfix-service.exe --stop      # prints "service stopped" only after verifying
```

### 6. The global hotkey

`Ctrl+Alt+F` fixes the focused field or the paragraph under the cursor.

**Verified**: registration succeeds (`status.json → "registered": true, "combo":
"Ctrl+Alt+F"`), and the handler it triggers is the same one `--fix` runs, which is
verified against a real Word document.

**Not verified**: the physical keypress. It was deliberately not pressed here, because
whatever window is in the foreground is what gets edited — and that was this chat. Press
it yourself with Word or Notepad focused, on a document you do not mind changing.

> Earlier builds registered `Ctrl+Win+F`, which Windows 11 reserves, so the key silently
> did nothing. If your hotkey seems dead, check `--status`.

### 7. Word, end to end

1. Open Word, put Persian text in it, select a paragraph.
2. `.\persianfix-service.exe --probe winword.exe` → font becomes Vazirmatn.
3. Press `Ctrl+Alt+F` → the paragraph is corrected in place.

**Verified on this machine**: `Font.Name` and `Font.NameOther` became `Vazirmatn` across
all 81 characters of the selection, the text came back corrected, and `Paragraphs.Count`
stayed 3.

### 8. Browser

1. Load `browser-extension\` unpacked in `chrome://extensions` (Developer mode).
2. Copy the extension ID.
3. Register the native host — the desktop app has a **ثبت host** action, or call it with
   the ID you just copied. It writes `com.persianfix.host.json` for Chrome, Edge and
   Brave, pointing at the installed `persianfix-host.exe`.
4. Reload the extension.

Without step 3 the extension still works; it just falls back to its own JavaScript engine
instead of the Rust one.

## If you want a portable copy instead of an installer

Copy these five files from `target\release\` plus `WebView2Loader.dll` into any folder.
The app looks for the service and host next to itself first, then in the resource
directory, so a flat folder works.

## WebView2

The app needs the Microsoft Edge WebView2 runtime. It is already present on this machine
(detected at `v1.0.3800.47`), and it ships with Windows 11. On an older machine, install
*Evergreen Runtime* from Microsoft before first launch.
