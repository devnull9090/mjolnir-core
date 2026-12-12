param(
    [Parameter(Mandatory = $true)][string]$InFile,
    [Parameter(Mandatory = $true)][string]$OutFile,
    [int]$MaxWidth = 800
)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
$bmp = New-Object System.Drawing.Bitmap($InFile)
try {
    $srcW = $bmp.Width; $srcH = $bmp.Height
    $out = $bmp
    if ($MaxWidth -gt 0 -and $srcW -gt $MaxWidth) {
        $scaledH = [int][math]::Round($srcH * ($MaxWidth / $srcW))
        $out = New-Object System.Drawing.Bitmap($MaxWidth, $scaledH)
        $g = [System.Drawing.Graphics]::FromImage($out)
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.DrawImage($bmp, 0, 0, $MaxWidth, $scaledH)
        $g.Dispose()
    }
    $dir = Split-Path -Parent $OutFile
    if ($dir -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null }
    $out.Save($OutFile, [System.Drawing.Imaging.ImageFormat]::Png)
    $w = $out.Width; $h = $out.Height
    if ($out -ne $bmp) { $out.Dispose() }
    ConvertTo-Json -Compress @{ ok = $true; width = $w; height = $h; source = "$srcW x $srcH"; path = $OutFile }
} finally {
    $bmp.Dispose()
}
