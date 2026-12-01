$ErrorActionPreference = 'Stop'
$text = [System.IO.File]::ReadAllText('D:\PersianFix\PersianFix-v4\tools\live\scratch-fa.txt', [System.Text.Encoding]::UTF8)

$word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
# Close any scratch doc left from the previous attempt so the counts are unambiguous.
foreach ($d in @($word.Documents)) {
    if ($d.Name -like 'Document*') { $d.Close(0) }
}
$doc = $word.Documents.Add()
$doc.Content.Text = $text
$doc.Paragraphs.Item(1).Range.Select()

$rows = @()
$rows += "doc            : " + $doc.Name
$rows += "paragraphs.BEFORE : " + $doc.Paragraphs.Count
$rows += "p1 chars          : " + $doc.Paragraphs.Item(1).Range.Text.Length
$rows += "p1 font Name      : " + $doc.Paragraphs.Item(1).Range.Font.Name
[System.IO.File]::WriteAllLines('D:\PersianFix\PersianFix-v4\tools\live\setup2.txt', $rows, (New-Object System.Text.UTF8Encoding($false)))
$rows
