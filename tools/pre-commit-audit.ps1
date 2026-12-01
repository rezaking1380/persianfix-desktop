$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath 'D:\PersianFix\PersianFix-v4'

$add = git add --dry-run -A 2>&1 | ForEach-Object { "$_" }
"files that would be added : $($add.Count)"

# Strip the leading `add '...'` wrapper without fighting PowerShell quoting.
$paths = $add | ForEach-Object {
    $m = [regex]::Match($_, "add '(.*)'`$")
    if ($m.Success) { $m.Groups[1].Value } else { $_ }
}

$patterns = @{
    'build/vendor leak' = 'node_modules|src-tauri[\\/]target|workspace[\\/]target|[\\/]dist[\\/]'
    'executable leak'   = '\.(exe|dll|ilk|pdb|lib|obj|o|a|so|dylib)$'
    'secret-looking'    = '\.env|secret|token|credential|\.pem$|id_rsa|auth\.json|\.npmrc|_key'
    'generated parity'  = 'tools[\\/]parity[\\/](cases|out-js|out-rs)\.tsv'
}

foreach ($k in $patterns.Keys) {
    $hits = $paths | Where-Object { $_ -match $patterns[$k] }
    if ($hits) {
        "PROBLEM [$k]: $($hits.Count) file(s)"
        $hits | Select-Object -First 10 | ForEach-Object { "    $_" }
    } else {
        "ok   [$k]"
    }
}

"`n--- size of what would be committed ---"
$total = 0
$sizes = foreach ($p in $paths) {
    if (Test-Path -LiteralPath $p -PathType Leaf) {
        $len = (Get-Item -LiteralPath $p).Length
        $total += $len
        [PSCustomObject]@{ KB = [math]::Round($len / 1KB, 1); Path = $p }
    }
}
$sizes | Sort-Object KB -Descending | Select-Object -First 14 | Format-Table -AutoSize
"TOTAL: $([math]::Round($total / 1MB, 2)) MB across $($paths.Count) files"

"`n--- binary assets (expected: fonts + icons only) ---"
$paths | Where-Object { $_ -match '\.(png|ico|icns|woff2|svg)$' } | Measure-Object | ForEach-Object { "  $($_.Count) image/font files" }

"`n--- every top-level entry ---"
$paths | ForEach-Object { ($_ -split '[\\/]')[0] } | Sort-Object -Unique | ForEach-Object { "  $_" }
