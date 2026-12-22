<#
.SYNOPSIS
    Build the MJOLNIR Map Registry native DLL with MSVC.

.DESCRIPTION
    Compiles mjolnir_map_registry.c into mods\MJOLNIRLevelLoader\native\ so the
    Lua mod next to it can load it with package.loadlib.

    Finds the compiler three ways, in order: `cl` already on PATH (a Developer
    PowerShell, or CI after msvc-dev-cmd), vswhere, then the Community
    edition's default location. Needs the x64 C++ toolset from Visual Studio
    2022 or the Build Tools.

    The link is reproducible (/Brepro): the same source and toolset give the
    same bytes, so a reviewer can rebuild the artifact CI shipped and compare
    hashes.

    Then runs test-helmet.ps1 on the built DLL. A failure fails the build.

.PARAMETER VcVars
    Path to vcvars64.bat, if the automatic search should be skipped.

.PARAMETER Simulation
    Passed on to test-helmet.ps1: the game's simulation DLL, to run the helmet
    hooks on the shipped code. Needed before a release; CI does not have it.

.EXAMPLE
    .\native\map_registry\build.ps1
#>
param(
    [string]$VcVars,
    [string]$Simulation
)

$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = Resolve-Path (Join-Path $here "..\..")
$outDir = Join-Path $repo "mods\MJOLNIRLevelLoader\native"
$objDir = Join-Path $here "obj"
New-Item -ItemType Directory -Force $outDir | Out-Null
New-Item -ItemType Directory -Force $objDir | Out-Null

$src = Join-Path $here "mjolnir_map_registry.c"
$dll = Join-Path $outDir "mjolnir_map_registry.dll"

# The .mglo validator (crates/mjolnir-mglo-cabi, over blam-megalo — the one
# grammar source) linked into the staging guard. Built here so a single
# `.\build.ps1` produces the whole DLL; needs the Rust toolchain on PATH.
Write-Host "building the mjolnir-mglo-cabi validator staticlib"
Push-Location $repo
try { & cargo build -p mjolnir-mglo-cabi --release } finally { Pop-Location }
if ($LASTEXITCODE -ne 0) { throw "cargo build of mjolnir-mglo-cabi failed ($LASTEXITCODE)" }
$mgloLib = Join-Path $repo "target\release\mjolnir_mglo_cabi.lib"
if (-not (Test-Path $mgloLib)) { throw "validator staticlib not found at $mgloLib" }

# /MD: share the process's ucrtbase, the same CRT the simulation DLL uses.
# The validator staticlib needs these system libraries (rustc --print
# native-static-libs); kernel32 and the CRT already come from /MD.
# synchronization.lib: Rust std from 1.9x waits with WaitOnAddress (Windows 8+).
$compile = "cl /nologo /O2 /W4 /WX /MD /LD `"$src`" /Fo`"$objDir\\`" /Fe:`"$dll`" /link /NOLOGO /Brepro /IMPLIB:`"$objDir\mjolnir_map_registry.lib`" `"$mgloLib`" ntdll.lib userenv.lib ws2_32.lib dbghelp.lib synchronization.lib"

if (-not $VcVars -and (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    Write-Host "using cl from PATH: $((Get-Command cl.exe).Source)"
    cmd /c $compile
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
    cmd /c "`"$VcVars`" >nul && $compile"
}
if ($LASTEXITCODE -ne 0) { throw "cl failed with exit code $LASTEXITCODE" }

& (Join-Path $here "test-helmet.ps1") -VcVars $VcVars -Simulation $Simulation

$hash = (Get-FileHash $dll -Algorithm SHA256).Hash.ToLower()
Write-Host "built $dll"
Write-Host "sha256 $hash"
