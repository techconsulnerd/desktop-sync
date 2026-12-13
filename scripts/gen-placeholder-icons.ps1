Add-Type -AssemblyName System.Drawing

$iconsDir = Join-Path $PSScriptRoot "..\src-tauri\icons"
New-Item -ItemType Directory -Force -Path $iconsDir | Out-Null

function New-Png {
    param([int]$Size, [string]$Path)
    $bmp = [System.Drawing.Bitmap]::new($Size, $Size)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $bg = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::FromArgb(255, 37, 99, 235))
    $fg = [System.Drawing.SolidBrush]::new([System.Drawing.Color]::White)
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.FillEllipse($bg, 2, 2, $Size - 4, $Size - 4)
    $font = [System.Drawing.Font]::new("Segoe UI", [float]($Size * 0.5), [System.Drawing.FontStyle]::Bold)
    $sf = [System.Drawing.StringFormat]::new()
    $sf.Alignment = [System.Drawing.StringAlignment]::Center
    $sf.LineAlignment = [System.Drawing.StringAlignment]::Center
    $rect = [System.Drawing.RectangleF]::new(0, 0, $Size, $Size)
    $g.DrawString("R", $font, $fg, $rect, $sf)
    $bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    $g.Dispose(); $bmp.Dispose()
}

function Save-Ico {
    param([int]$Size, [string]$Path)
    $tmp = [System.IO.Path]::GetTempFileName() + ".png"
    New-Png -Size $Size -Path $tmp
    $png = [System.IO.File]::ReadAllBytes($tmp)
    $ms = New-Object System.IO.MemoryStream
    $bw = New-Object System.IO.BinaryWriter($ms)
    $bw.Write([UInt16]0); $bw.Write([UInt16]1); $bw.Write([UInt16]1)
    $bw.Write([Byte]0); $bw.Write([Byte]0); $bw.Write([Byte]0); $bw.Write([Byte]0)
    $bw.Write([UInt16]1); $bw.Write([UInt16]32)
    $bw.Write([UInt32]$png.Length); $bw.Write([UInt32]22)
    $bw.Write($png)
    [System.IO.File]::WriteAllBytes($Path, $ms.ToArray())
    $bw.Dispose(); $ms.Dispose(); Remove-Item $tmp
}

New-Png -Size 32 -Path (Join-Path $iconsDir "32x32.png")
New-Png -Size 128 -Path (Join-Path $iconsDir "128x128.png")
New-Png -Size 256 -Path (Join-Path $iconsDir "128x128@2x.png")
New-Png -Size 512 -Path (Join-Path $iconsDir "icon.png")
Save-Ico -Size 256 -Path (Join-Path $iconsDir "icon.ico")

Write-Host "Icons written to $iconsDir"

