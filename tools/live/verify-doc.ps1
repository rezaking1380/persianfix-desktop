$ErrorActionPreference = 'Stop'
$word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
$doc = $word.ActiveDocument
$rows = @()
$rows += "=== document text (read back independently) ==="
$rows += $doc.Content.Text.Replace("`r", "<CR>").Replace("`a", "<CELL>")
$rows += ""
$rows += "=== per-run font of paragraph 1 ==="
$p1 = $doc.Paragraphs.Item(1)
$rows += "p1 font Name      : " + $p1.Range.Font.Name
$rows += "p1 font NameOther : " + $p1.Range.Font.NameOther
$rows += "p1 language       : " + $p1.Range.LanguageID
$rows += "p2 font Name      : " + $doc.Paragraphs.Item(2).Range.Font.Name
[System.IO.File]::WriteAllLines('D:\PersianFix\PersianFix-v4\tools\live\verify-doc.txt', $rows, (New-Object System.Text.UTF8Encoding($false)))
"written"
