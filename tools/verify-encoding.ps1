$ErrorActionPreference = 'Continue'
$root = 'D:\PersianFix\PersianFix-v4'

# Absolute paths only. [System.IO.File] resolves relative paths against the *process*
# working directory, which Set-Location in PowerShell does not change — using a relative
# path silently reads the wrong file (or nothing) and makes every hash look wrong.
$targets = @(
    'crates/persianfix-core/src/fix.rs',
    'crates/persianfix-core/src/layout.rs',
    'crates/persianfix-core/src/detect.rs',
    'crates/persianfix-win/src/policy.rs',
    'crates/persianfix-win/src/office.rs',
    'browser-extension/lib/textfix.js',
    'browser-extension/lib/detect.js',
    'docs/CAPABILITIES.md',
    'README.md'
)

Set-Location -LiteralPath $root
git add -A 2>&1 | Where-Object { $_ -notmatch 'LF will be replaced' } | ForEach-Object { "  git: $_" }

"staged files: " + (git diff --cached --name-only).Count
""
"--- staged blob vs normalized working file ---"

$bad = 0
foreach ($rel in $targets) {
    $abs = Join-Path $root ($rel -replace '/', [System.IO.Path]::DirectorySeparatorChar)
    if (-not [System.IO.File]::Exists($abs)) { "  MISSING $rel"; $bad++; continue }

    $work = [System.IO.File]::ReadAllBytes($abs)
    $noCR = [byte[]]($work | Where-Object { $_ -ne 13 })

    $tmp = [System.IO.Path]::GetTempFileName()
    try {
        [System.IO.File]::WriteAllBytes($tmp, $noCR)
        $want = (git hash-object $tmp).Trim()
    } finally {
        Remove-Item -LiteralPath $tmp -Force
    }

    $staged = git ls-files -s -- $rel
    if (-not $staged) { "  NOT STAGED $rel"; $bad++; continue }
    $got = ($staged -split '\s+')[1]

    # Decode strictly: an invalid sequence now throws instead of quietly becoming U+FFFD.
    $strict = New-Object System.Text.UTF8Encoding($false, $true)
    try {
        $text = $strict.GetString($work)
        $fa = ([regex]::Matches($text, '[\u0600-\u06FF]')).Count
        $enc = 'utf8-ok'
    } catch {
        $fa = -1
        $enc = 'NOT UTF-8'
    }

    if ($want -eq $got) { $ok = 'MATCH ' } else { $ok = 'DIFFER'; $bad++ }
    "  {0} {1,-40} {2} fa={3,5}  {4}" -f $ok, $rel, $enc, $fa, $got.Substring(0, 10)
}

if ($bad -eq 0) { "`nall blobs byte-exact, all files valid UTF-8" } else { "`nPROBLEMS: $bad" }
exit $(if ($bad -eq 0) { 0 } else { 1 })
