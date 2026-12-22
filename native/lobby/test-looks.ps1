<# Test the look pictures (mjolnir_look_render, mjolnir_hub_upload) in the DLL build.ps1 made: a stand-in for UE4SS, a hub of our own on 127.0.0.1. #>
param([string]$VcVars, [string]$Python = "python")
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = (Resolve-Path (Join-Path $here "..\..")).Path
$objDir = Join-Path $here "obj\looks-test"
# As installed: the looks folder is found from where the DLL is.
$native = Join-Path $objDir "ue4ss\Mods\MJOLNIRLobby\native"
New-Item -ItemType Directory -Force $native | Out-Null
$dll = Join-Path $repo "mods\MJOLNIRLobby\native\mjolnir_lobby.dll"
if (-not (Test-Path $dll)) { throw "build the DLL first: native\lobby\build.ps1" }
Copy-Item -Force $dll $native
$src = Join-Path $here "test_lua_channel_fake.cpp"
$fake = Join-Path $objDir "UE4SS.dll"
$compile = "cl /nologo /std:c++17 /EHsc /O2 /W4 /WX /MD /LD `"$src`" /Fo`"$objDir\\`" /Fe:`"$fake`" /link /NOLOGO /IMPLIB:`"$objDir\fake_ue4ss.lib`" /Brepro"
if (-not $VcVars -and (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    cmd /c $compile
} else {
    if (-not $VcVars) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
        if (Test-Path $vswhere) {
            $install = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
            if ($install) { $VcVars = Join-Path $install "VC\Auxiliary\Build\vcvars64.bat" }
        }
    }
    if (-not $VcVars -or -not (Test-Path $VcVars)) { throw "MSVC x64 toolset not found" }
    cmd /c "`"$VcVars`" >nul && $compile"
}
if ($LASTEXITCODE -ne 0) { throw "Look picture test build failed" }
& $Python (Join-Path $repo "tools\tests\test_hub_upload.py") $objDir
if ($LASTEXITCODE -ne 0) { throw "Look picture tests failed" }

# The colour survives an export whose alpha is zero.
Add-Type -AssemblyName System.Drawing
foreach ($name in @("full.jpg", "thumb.jpg")) {
    $picture = [System.Drawing.Bitmap]::new((Join-Path $objDir "ue4ss\MJOLNIRMaps\_looks\$name"))
    $c = $picture.GetPixel(300, 200)
    $picture.Dispose()
    if ([Math]::Abs($c.R - 220) -gt 4 -or [Math]::Abs($c.G - 120) -gt 4 -or [Math]::Abs($c.B - 40) -gt 4) {
        throw "$name is $($c.R),$($c.G),$($c.B), not the 220,120,40 of its source"
    }
}
Write-Host "look pictures: colours kept"
