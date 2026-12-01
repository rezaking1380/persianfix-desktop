$ErrorActionPreference = 'Stop'
$word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
$doc = $word.ActiveDocument
$rows = @()
$rows += "paragraphs.AFTER : " + $doc.Paragraphs.Count + "   (was 3 before the fix)"
$rows += "--- every paragraph, its font and length ---"
foreach ($p in $doc.Paragraphs) {
    $t = $p.Range.Text
    $preview = $t.Replace("`r", "<CR>")
    if ($preview.Length -gt 70) { $preview = $preview.Substring(0, 70) + "..." }
    $rows += ("  len={0}  Name='{1}'  {2}" -f $t.Length, $p.Range.Font.Name, $preview)
}
$rows += "--- distinct fonts across paragraph 1, char by char ---"
$p1 = $doc.Paragraphs.Item(1).Range
$set = @{}
for ($i = 1; $i -le $p1.Text.Length; $i++) {
    $c = $p1.Characters.Item($i)
    $k = $c.Font.Name
    if (-not $set.ContainsKey($k)) { $set[$k] = 0 }
    $set[$k] = $set[$k] + 1
}
foreach ($k in $set.Keys) { $rows += "  '$k' -> $($set[$k]) chars" }
[System.IO.File]::WriteAllLines('D:\PersianFix\PersianFix-v4\tools\live\verify-final.txt', $rows, (New-Object System.Text.UTF8Encoding($false)))
"written"
