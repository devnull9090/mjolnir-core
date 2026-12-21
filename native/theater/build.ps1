<#
.SYNOPSIS
    Build the MJOLNIR Theater native DLL and run the C11 theater_core unit tests.

.DESCRIPTION
    Compiles native/theater/mjolnir_theater.c into mods\MJOLNIRTheater\native\
    with MSVC (/W4 /WX /MD /LD /Brepro) and runs test_theater.exe.
    Requires stable x64 MSVC Rust for the shared CU5 archive reader.
#>
param(
    [string]$VcVars
)

$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = Resolve-Path (Join-Path $here "..\..")
$outDir = Join-Path $repo "mods\MJOLNIRTheater\native"
$objDir = Join-Path $here "obj"
New-Item -ItemType Directory -Force $outDir | Out-Null
New-Item -ItemType Directory -Force $objDir | Out-Null

$src = Join-Path $here "mjolnir_theater.c"
$dll = Join-Path $outDir "mjolnir_theater.dll"
$testSrc = Join-Path $here "test_theater.c"
$testExe = Join-Path $objDir "test_theater.exe"

$target = Join-Path $repo "target"
cargo build --locked --release -p mjolnir-film --features native --manifest-path "$repo\Cargo.toml" --target-dir "$target"
if ($LASTEXITCODE -ne 0) { throw "mjolnir-film build failed" }
$film = Join-Path $target "release\mjolnir_film.lib"
# Rust std uses WaitOnAddress and WakeByAddress* on newer MSVC toolchains.
$compileDll = "cl /nologo /std:c11 /O2 /W4 /WX /MD /LD `"$src`" /Fo`"$objDir\\`" /Fe:`"$dll`" `"$film`" winhttp.lib bcrypt.lib ntdll.lib userenv.lib ws2_32.lib dbghelp.lib synchronization.lib /link /NOLOGO /Brepro /IMPLIB:`"$objDir\mjolnir_theater.lib`""
$compileTest = "cl /nologo /std:c11 /O2 /W4 /WX /MD `"$testSrc`" /Fo`"$objDir\\`" /Fe:`"$testExe`" /link /NOLOGO"

if (-not $VcVars -and (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    Write-Host "using cl from PATH: $((Get-Command cl.exe).Source)"
    cmd /c "$compileDll && $compileTest"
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
    cmd /c "`"$VcVars`" >nul && $compileDll && $compileTest"
}
if ($LASTEXITCODE -ne 0) { throw "cl failed with exit code $LASTEXITCODE" }

& $testExe
if ($LASTEXITCODE -ne 0) { throw "test_theater.exe failed with exit code $LASTEXITCODE" }

$hash = (Get-FileHash $dll -Algorithm SHA256).Hash.ToLower()
Write-Host "built $dll"
Write-Host "sha256 $hash"
