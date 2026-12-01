$ErrorActionPreference = 'Stop'
$word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
$sel = $word.Selection
$rows = @()
$rows += "FONT.AFTER.Name        : " + $sel.Font.Name
$rows += "FONT.AFTER.NameFarEast : " + $sel.Font.NameFarEast
$rows += "FONT.AFTER.NameOther   : " + $sel.Font.NameOther
$rows += "FONT.AFTER.Size        : " + $sel.Font.Size
$rows += "SEL.TEXT               : " + ($sel.Text -replace "`r", '<CR>')
[System.IO.File]::WriteAllLines('D:\PersianFix\PersianFix-v4\tools\live\verify-font.txt', $rows, (New-Object System.Text.UTF8Encoding($false)))
$rows
