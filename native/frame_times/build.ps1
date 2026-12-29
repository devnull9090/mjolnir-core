<#
.SYNOPSIS
    Build the MJOLNIR frame times native DLL with MSVC.

.DESCRIPTION
    Compiles mjolnir_frame_times.c into mods\MJOLNIRHud\native\ so the
    HUD's bench, objective markers and feed can load it with package.loadlib.
    Runs the stand-alone tests for the native HUD readers and widget updates.

    Finds the compiler three ways, in order: `cl` already on PATH (a Developer
    PowerShell, or CI after msvc-dev-cmd), vswhere, then the Community
    edition's default location. Needs the x64 C++ toolset from Visual Studio
    2022 or the Build Tools.

    The link is reproducible (/Brepro): the same source and toolset give the
    same bytes, so a reviewer can rebuild the artifact CI shipped and compare
    hashes.

.PARAMETER VcVars
    Path to vcvars64.bat, if the automatic search should be skipped.

.EXAMPLE
    .\native\frame_times\build.ps1
#>
param(
    [string]$VcVars
)

$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = Resolve-Path (Join-Path $here "..\..")
$outDir = Join-Path $repo "mods\MJOLNIRHud\native"
$objDir = Join-Path $here "obj"
New-Item -ItemType Directory -Force $outDir | Out-Null
New-Item -ItemType Directory -Force $objDir | Out-Null

$src = Join-Path $here "mjolnir_frame_times.c"
$dll = Join-Path $outDir "mjolnir_frame_times.dll"
$testSrc = Join-Path $repo "tools\tests\test_hud_view.c"
$testExe = Join-Path $objDir "test_hud_view.exe"

# /MD: share the process's ucrtbase, the same CRT the simulation DLL uses.
$compile = "cl /nologo /O2 /W4 /WX /MD /LD `"$src`" /Fo`"$objDir\\`" /Fe:`"$dll`" /link /NOLOGO /Brepro /IMPLIB:`"$objDir\mjolnir_frame_times.lib`""

$test = "cl /nologo /std:c11 /O2 /W4 /WX /MD `"$testSrc`" /Fo`"$objDir\\`" /Fe:`"$testExe`" /link /NOLOGO /Brepro"
if (-not $VcVars -and (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    Write-Host "using cl from PATH: $((Get-Command cl.exe).Source)"
    cmd /c "$compile && $test"
}
else {
    if (-not $VcVars) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
        if (Test-Path $vswhere) {
            $install = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
            if ($install) { $VcVars = Join-Path $install "VC\Auxiliary\Build\vcvars64.bat" }
        }
    }
    if (-not $VcVars) {
        $VcVars = "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
    }
    if (-not (Test-Path $VcVars)) {
        throw "no MSVC x64 toolset found (looked for cl on PATH, vswhere, and $VcVars); pass -VcVars"
    }
    Write-Host "using $VcVars"
    cmd /c "`"$VcVars`" >nul && $compile && $test"
}
if ($LASTEXITCODE -ne 0) { throw "cl failed with exit code $LASTEXITCODE" }
& $testExe
if ($LASTEXITCODE -ne 0) { throw "HUD view tests failed ($LASTEXITCODE)" }

$hash = (Get-FileHash $dll -Algorithm SHA256).Hash.ToLower()
Write-Host "built $dll"
Write-Host "sha256 $hash"
