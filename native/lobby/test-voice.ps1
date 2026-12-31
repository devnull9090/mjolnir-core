<# Test the portable fireteam policy and Party adapter without a game, microphone or network. #>
param([string]$VcVars)
$ErrorActionPreference = "Stop"
$objDir = Join-Path $PSScriptRoot "obj\voice-test"
$null = New-Item -ItemType Directory -Force -Path $objDir
$src = Join-Path $PSScriptRoot "test_voice.c"
$exe = Join-Path $objDir "test_voice.exe"
$compile = "cl /nologo /std:c11 /O2 /W4 /WX /MD ""$src"" /Fo""$objDir\test_voice.obj"" /Fe:""$exe"" /link /NOLOGO /Brepro"
if (-not $VcVars -and (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    cmd /c $compile
} else {
    if (-not $VcVars) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
        $install = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($install) { $VcVars = Join-Path $install "VC\Auxiliary\Build\vcvars64.bat" }
    }
    if (-not $VcVars -or -not (Test-Path -LiteralPath $VcVars)) { throw "MSVC x64 toolset not found" }
    cmd /c """$VcVars"" >nul && $compile"
}
if ($LASTEXITCODE -ne 0) { throw "Voice test build failed" }
& $exe
if ($LASTEXITCODE -ne 0) { throw "Voice tests failed" }
