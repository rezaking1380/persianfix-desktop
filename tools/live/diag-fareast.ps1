$ErrorActionPreference = 'Continue'
$word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
$sel = $word.Selection
$f = $sel.Font
$rows = @()
$rows += "--- current ---"
$rows += "Name        : " + $f.Name
$rows += "NameAscii   : " + $f.NameAscii
$rows += "NameOther   : " + $f.NameOther
$rows += "NameFarEast : " + $f.NameFarEast
$rows += "Language    : " + $sel.Range.LanguageID
$rows += "--- try NameFarEast WITHOUT catch ---"
try {
    $f.NameFarEast = 'Vazirmatn'
    $rows += "assign OK, now = " + $f.NameFarEast
} catch {
    $rows += "THREW: " + $_.Exception.Message
    $rows += "HRESULT: 0x" + ('{0:X8}' -f $_.Exception.HResult)
}
$rows += "--- try the paragraph style route ---"
try {
    $st = $sel.Range.Style
    $rows += "style = " + $st.NameLocal
    $st.Font.NameFarEast = 'Vazirmatn'
    $st.Font.Name = 'Vazirmatn'
    $rows += "style fonts set; FarEast now = " + $sel.Range.Style.Font.NameFarEast
} catch {
    $rows += "STYLE THREW: " + $_.Exception.Message
}
$rows += "--- final selection state ---"
$rows += "Name        : " + $sel.Font.Name
$rows += "NameFarEast : " + $sel.Font.NameFarEast
$rows += "NameOther   : " + $sel.Font.NameOther
[System.IO.File]::WriteAllLines('D:\PersianFix\PersianFix-v4\tools\live\diag-fareast.txt', $rows, (New-Object System.Text.UTF8Encoding($false)))
$rows
