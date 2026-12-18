Add-Type -AssemblyName System.Drawing

function New-RoundedRectPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $path.AddArc($x, $y, $d, $d, 180, 90)
    $path.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $path.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $path.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function Render-IconBitmap([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $s = $size / 256.0

    # Outer squircle background (Arke Burnt Orange gradient)
    $bgPath = New-RoundedRectPath (16*$s) (16*$s) (224*$s) (224*$s) (52*$s)
    $bgRect = New-Object System.Drawing.RectangleF(0, 0, $size, $size)
    $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $bgRect,
        [System.Drawing.Color]::FromArgb(255, 234, 88, 12),
        [System.Drawing.Color]::FromArgb(255, 154, 52, 18),
        [System.Drawing.Drawing2D.LinearGradientMode]::ForwardDiagonal
    )
    $g.FillPath($bgBrush, $bgPath)

    # Subtle inner highlight border
    $rimPath = New-RoundedRectPath (18*$s) (18*$s) (220*$s) (220*$s) (50*$s)
    $rimPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(65, 255, 255, 255), [Math]::Max(1.0, 2.5*$s))
    $g.DrawPath($rimPen, $rimPath)

    # Monitor screen body
    $scrPath = New-RoundedRectPath (46*$s) (56*$s) (164*$s) (114*$s) (18*$s)
    $scrRect = New-Object System.Drawing.RectangleF((46*$s), (56*$s), (164*$s), (114*$s))
    $scrBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $scrRect,
        [System.Drawing.Color]::FromArgb(255, 31, 32, 36),
        [System.Drawing.Color]::FromArgb(255, 20, 21, 24),
        [System.Drawing.Drawing2D.LinearGradientMode]::Vertical
    )
    $g.FillPath($scrBrush, $scrPath)
    $scrPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(242, 255, 247, 237), [Math]::Max(1.4, 8.5*$s))
    $g.DrawPath($scrPen, $scrPath)

    # Monitor stand & base
    $standBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(238, 255, 247, 237))
    $neckPath = New-RoundedRectPath (106*$s) (172*$s) (44*$s) (12*$s) (3*$s)
    $basePath = New-RoundedRectPath (82*$s) (186*$s) (92*$s) (12*$s) (6*$s)
    $g.FillPath($standBrush, $neckPath)
    $g.FillPath($standBrush, $basePath)

    # Chevron '>' in warm orange + prompt bar + green online dot
    $chevPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 251, 146, 60), [Math]::Max(1.5, 11.5*$s))
    $chevPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $chevPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $chevPen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    $pts = [System.Drawing.PointF[]]@(
        (New-Object System.Drawing.PointF((84*$s), (94*$s))),
        (New-Object System.Drawing.PointF((112*$s), (114*$s))),
        (New-Object System.Drawing.PointF((84*$s), (134*$s)))
    )
    $g.DrawLines($chevPen, $pts)

    $barPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(245, 255, 247, 237), [Math]::Max(1.5, 11.5*$s))
    $barPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $barPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $g.DrawLine($barPen, (124*$s), (134*$s), (156*$s), (134*$s))

    $dotBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 74, 222, 128))
    $g.FillEllipse($dotBrush, [float](167*$s), [float](76*$s), [float](18*$s), [float](18*$s))

    $g.Dispose()
    return $bmp
}

$assetsDir = "d:\zdf\远程桌面\crates\app\assets"
New-Item -ItemType Directory -Force -Path $assetsDir | Out-Null

# Save 256px PNG preview/logo
$bmp256 = Render-IconBitmap 256
$bmp256.Save("$assetsDir\arkerdp.png", [System.Drawing.Imaging.ImageFormat]::Png)
$bmp256.Dispose()

# Build multi-resolution PNG-encoded ICO (16, 32, 48, 64, 128, 256)
$sizes = @(16, 32, 48, 64, 128, 256)
$pngBlobs = @()
foreach ($sz in $sizes) {
    $b = Render-IconBitmap $sz
    $ms = New-Object System.IO.MemoryStream
    $b.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $pngBlobs += ,($ms.ToArray())
    $ms.Dispose()
    $b.Dispose()
}

$fs = [System.IO.File]::Create("$assetsDir\arkerdp.ico")
$bw = New-Object System.IO.BinaryWriter($fs)
# ICONDIR header: reserved=0, type=1 (icon), count=N
$bw.Write([uint16]0)
$bw.Write([uint16]1)
$bw.Write([uint16]$sizes.Count)

$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $sz = $sizes[$i]
    $blob = $pngBlobs[$i]
    $dim = if ($sz -ge 256) { [byte]0 } else { [byte]$sz }
    $bw.Write($dim)              # Width
    $bw.Write($dim)              # Height
    $bw.Write([byte]0)           # ColorCount
    $bw.Write([byte]0)           # Reserved
    $bw.Write([uint16]1)         # Planes
    $bw.Write([uint16]32)        # BitCount
    $bw.Write([uint32]$blob.Length)
    $bw.Write([uint32]$offset)
    $offset += $blob.Length
}
foreach ($blob in $pngBlobs) {
    $bw.Write($blob)
}
$bw.Close()
$fs.Close()
Write-Output "Generated arkerdp.png and arkerdp.ico successfully."
