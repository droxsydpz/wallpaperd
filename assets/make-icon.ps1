# Draws assets\icon.ico (16-256 px) from the same shapes as assets\icon.svg.
# Run it again if you change the icon: .\assets\make-icon.ps1
Add-Type -AssemblyName System.Drawing
$out = Join-Path $PSScriptRoot "icon.ico"
$sizes = 16, 20, 24, 32, 40, 48, 64, 128, 256

function New-IconImage([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = "AntiAlias"
    $g.PixelOffsetMode = "HighQuality"
    $g.ScaleTransform($size / 256.0, $size / 256.0)

    # Rounded square with the purple gradient.
    $r = 60.0; $d = $r * 2
    $tile = New-Object System.Drawing.Drawing2D.GraphicsPath
    $tile.AddArc(0, 0, $d, $d, 180, 90); $tile.AddArc(256 - $d, 0, $d, $d, 270, 90)
    $tile.AddArc(256 - $d, 256 - $d, $d, $d, 0, 90); $tile.AddArc(0, 256 - $d, $d, $d, 90, 90)
    $tile.CloseFigure()
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.PointF 0, 0), (New-Object System.Drawing.PointF 256, 256), ([System.Drawing.ColorTranslator]::FromHtml("#6d5dfc")), ([System.Drawing.ColorTranslator]::FromHtml("#c04bff"))
    $g.FillPath($brush, $tile)

    # "wd" in white strokes.
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::White), 20
    $pen.StartCap = "Round"; $pen.EndCap = "Round"; $pen.LineJoin = "Round"
    $w = [System.Drawing.PointF[]]@(
        (New-Object System.Drawing.PointF 44, 92), (New-Object System.Drawing.PointF 64, 172),
        (New-Object System.Drawing.PointF 88, 116), (New-Object System.Drawing.PointF 112, 172),
        (New-Object System.Drawing.PointF 132, 92))
    $g.DrawLines($pen, $w)
    $g.DrawEllipse($pen, 146, 116, 60, 60)
    $g.DrawLine($pen, 206, 72, 206, 176)

    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    if ($size -ge 256) {
        # The big one as PNG keeps the file small.
        $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    } else {
        # Small sizes as classic 32-bit bitmaps, which every reader understands:
        # BITMAPINFOHEADER, bottom-up BGRA rows, then an all-zero 1-bit AND mask.
        $bw = New-Object System.IO.BinaryWriter $ms
        $bw.Write([UInt32]40); $bw.Write([Int32]$size); $bw.Write([Int32]($size * 2))
        $bw.Write([UInt16]1); $bw.Write([UInt16]32); $bw.Write([UInt32]0)
        $bw.Write([UInt32]($size * $size * 4)); $bw.Write([Int32]0); $bw.Write([Int32]0)
        $bw.Write([UInt32]0); $bw.Write([UInt32]0)
        $rect = New-Object System.Drawing.Rectangle 0, 0, $size, $size
        $bits = $bmp.LockBits($rect, "ReadOnly", ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb))
        $row = New-Object byte[] ($size * 4)
        for ($y = $size - 1; $y -ge 0; $y--) {
            [System.Runtime.InteropServices.Marshal]::Copy([IntPtr]($bits.Scan0.ToInt64() + $y * $bits.Stride), $row, 0, $row.Length)
            $bw.Write($row)
        }
        $bmp.UnlockBits($bits)
        $maskRow = [int]([math]::Ceiling($size / 32.0) * 4)
        $bw.Write((New-Object byte[] ($maskRow * $size)))
        $bw.Flush()
    }
    $bmp.Dispose()
    , $ms.ToArray()
}

# ICO container: bitmaps for the small sizes, PNG for 256 px.
$images = foreach ($s in $sizes) { , (New-IconImage $s) }
$fs = [System.IO.File]::Create($out)
$bw = New-Object System.IO.BinaryWriter $fs
$bw.Write([UInt16]0); $bw.Write([UInt16]1); $bw.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]; $data = $images[$i]
    $dim = if ($s -ge 256) { 0 } else { $s }
    $bw.Write([byte]$dim); $bw.Write([byte]$dim); $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([UInt16]1); $bw.Write([UInt16]32)
    $bw.Write([UInt32]$data.Length); $bw.Write([UInt32]$offset)
    $offset += $data.Length
}
foreach ($data in $images) { $bw.Write($data) }
$bw.Close()
"wrote $out ($((Get-Item $out).Length) bytes, sizes $($sizes -join ', '))"
