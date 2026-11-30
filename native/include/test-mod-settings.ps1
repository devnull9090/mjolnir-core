param(
    [string]$VcVars
)

$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$objDir = Join-Path $here "obj"
New-Item -ItemType Directory -Force $objDir | Out-Null

$src = Join-Path $here "test_mod_settings.c"
$exe = Join-Path $objDir "test_mod_settings.exe"
$compile = "cl /nologo /O2 /W4 /WX /D_CRT_SECURE_NO_WARNINGS `"$src`" /Fo`"$objDir\\`" /Fe:`"$exe`""

if (-not $VcVars -and (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    cmd /c $compile
} else {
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
        throw "no MSVC x64 toolset found; pass -VcVars"
    }
    cmd /c "`"$VcVars`" >nul && $compile"
}
if ($LASTEXITCODE -ne 0) { throw "cl failed with exit code $LASTEXITCODE" }

& $exe
if ($LASTEXITCODE -ne 0) { throw "test_mod_settings.exe failed with exit code $LASTEXITCODE" }
