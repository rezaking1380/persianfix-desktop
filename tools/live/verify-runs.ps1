$ErrorActionPreference = 'Stop'
$word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
$p1 = $word.ActiveDocument.Paragraphs.Item(1)
$rng = $p1.Range
$rows = @()
$rows += "chars in p1: " + $rng.Text.Length
$rows += "--- font per character (first 40) ---"
$seen = @{}
for ($i = 1; $i -le [Math]::Min(40, $rng.Text.Length); $i++) {
    $c = $rng.Characters.Item($i)
    $ch = $c.Text
    $fn = $c.Font.Name
    $fo = $c.Font.NameOther
    $key = "$fn|$fo"
    if (-not $seen.ContainsKey($key)) { $seen[$key] = @() }
    $seen[$key] += $ch
    if ($i -le 40) { $rows += ("  [{0}] '{1}' Name={2} Other={3}" -f $i, $ch, $fn, $fo) }
}
$rows += ""
$rows += "--- distinct font groups ---"
foreach ($k in $seen.Keys) {
    $parts = $k.Split('|')
    $chars = ($seen[$k] -join '')
    $rows += ("  Name='{0}' Other='{1}'  -> chars: {2}" -f $parts[0], $parts[1], $chars)
}
[System.IO.File]::WriteAllLines('D:\PersianFix\PersianFix-v4\tools\live\verify-runs.txt', $rows, (New-Object System.Text.UTF8Encoding($false)))
"written"
