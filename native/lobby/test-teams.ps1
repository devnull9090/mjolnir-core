<# Build and run the lobby team and local controller routing tests. #>
param([string]$VcVars)
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$objDir = Join-Path $here "obj\teams-test"
New-Item -ItemType Directory -Force $objDir | Out-Null
if ($VcVars -or -not (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    if (-not $VcVars) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
        if (Test-Path $vswhere) {
            $install = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
            if ($install) { $VcVars = Join-Path $install "VC\Auxiliary\Build\vcvars64.bat" }
        }
    }
    if (-not $VcVars -or -not (Test-Path $VcVars)) { throw "MSVC x64 toolset not found" }
}
foreach ($suite in "teams", "split_pad") {
    $src = Join-Path $here "test_$suite.c"
    $exe = Join-Path $objDir "test_$suite.exe"
    $compile = "cl /nologo /std:c11 /O2 /W4 /WX /MD `"$src`" /Fo`"$objDir\\`" /Fe:`"$exe`" /link /NOLOGO /Brepro"
    if ($VcVars) { cmd /c "`"$VcVars`" >nul && $compile" } else { cmd /c $compile }
    if ($LASTEXITCODE -ne 0) { throw "$suite test build failed" }
    & $exe
    if ($LASTEXITCODE -ne 0) { throw "$suite tests failed" }
}
