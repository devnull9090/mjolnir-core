<# Exercise the native content watcher on a synthetic installation. #>
param([string]$VcVars)
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$objDir = Join-Path $here "obj\content-watch-test"
New-Item -ItemType Directory -Force $objDir | Out-Null
$src = Join-Path $here "test_content_watch.c"
$bin = Join-Path $objDir "Binaries\Win64"
foreach ($path in @("$objDir\Content\Paks", "$bin\ue4ss\Mods", "$bin\ue4ss\MJOLNIRMaps")) {
    New-Item -ItemType Directory -Force $path | Out-Null
}
$exe = Join-Path $bin "test_content_watch.exe"
$compile = "cl /nologo /std:c11 /O2 /W4 /WX /MD `"$src`" /Fo`"$objDir\\`" /Fe:`"$exe`" /link /NOLOGO /Brepro"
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
if ($LASTEXITCODE -ne 0) { throw "Content watch test build failed" }
Push-Location $objDir
try {
    & $exe
    if ($LASTEXITCODE -ne 0) { throw "Content watch tests failed" }
} finally {
    Pop-Location
}
