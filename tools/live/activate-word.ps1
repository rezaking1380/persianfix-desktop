$ErrorActionPreference = 'Stop'
$word = [Runtime.InteropServices.Marshal]::GetActiveObject('Word.Application')
$word.Activate()
$doc = $word.ActiveDocument
$doc.Paragraphs.Item(1).Range.Select()
Start-Sleep -Milliseconds 300
$fg = [IntPtr]::Zero
$rows = @()
$rows += "word active window: " + $word.ActiveWindow.Caption
$rows += "window state      : " + $word.ActiveWindow.WindowState
[System.IO.File]::WriteAllLines('D:\PersianFix\PersianFix-v4\tools\live\activate.txt', $rows, (New-Object System.Text.UTF8Encoding($false)))
$rows
