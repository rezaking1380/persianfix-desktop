$ErrorActionPreference = 'Stop'
$txtPath = 'D:\PersianFix\PersianFix-v4\tools\live\scratch-fa.txt'
$text = [System.IO.File]::ReadAllText($txtPath, [System.Text.Encoding]::UTF8)

$word = New-Object -ComObject Word.Application
$word.Visible = $true
$doc = $word.Documents.Add()
$doc.Content.Text = $text

# Select the first paragraph so the font command has a real target.
$para = $doc.Paragraphs.Item(1)
$range = $para.Range
$range.Select()

$sel = $word.Selection
"DOC      : " + $doc.Name
"PARA1    : " + ($range.Text -replace "`r", '<CR>')
"FONT.BEFORE.Name      : " + $sel.Font.Name
"FONT.BEFORE.NameFarEast: " + $sel.Font.NameFarEast
"FONT.BEFORE.NameOther  : " + $sel.Font.NameOther
"FONT.BEFORE.Size       : " + $sel.Font.Size
"SEL.LENGTH           : " + $sel.Start + "-" + $sel.End
