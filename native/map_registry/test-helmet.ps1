<#
.SYNOPSIS
    Build and run the shield reader and helmet tests. The helmet exports
    of the DLL build.ps1 made are called through a stand-in for UE4SS.

.PARAMETER Simulation
    The game's HaloSimulation_tag_release.dll (CU5 1174353). With it the hooks
    are also run on the shipped code, mapped into the test process without
    being started. The file is only read.
#>
param([string]$VcVars, [string]$Simulation)
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$repo = (Resolve-Path (Join-Path $here "..\..")).Path
$objDir = Join-Path $here "obj\helmet-test"
$other = Join-Path $objDir "other"
New-Item -ItemType Directory -Force $other | Out-Null
$dll = Join-Path $repo "mods\MJOLNIRLevelLoader\native\mjolnir_map_registry.dll"
if (-not (Test-Path $dll)) { throw "build the DLL first: native\map_registry\build.ps1" }
# A copy: the DLL writes its log beside itself.
Copy-Item -Force $dll $objDir
$dll = Join-Path $objDir "mjolnir_map_registry.dll"
$fakeSrc = Join-Path $repo "native\lobby\test_lua_channel_fake.cpp"
$fake = Join-Path $objDir "UE4SS.dll"
$src = Join-Path $repo "tools\tests\test_helmet_core.c"
$exe = Join-Path $objDir "test_helmet_core.exe"
$shieldSrc = Join-Path $repo "tools\tests\test_shield_reader.c"
$shieldExe = Join-Path $objDir "test_shield_reader.exe"
$compileFake = "cl /nologo /std:c++17 /EHsc /O2 /W4 /WX /MD /LD `"$fakeSrc`" /Fo`"$objDir\\`" /Fe:`"$fake`" /link /NOLOGO /IMPLIB:`"$objDir\fake_ue4ss.lib`" /Brepro"
function Get-TestCompileCommand([string]$Source, [string]$Output) {
    "cl /nologo /std:c11 /O2 /W4 /WX /MD `"$Source`" /Fo`"$objDir\\`" /Fe:`"$Output`" /link /NOLOGO /Brepro"
}
if (-not $VcVars -and -not (Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $install = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($install) { $VcVars = Join-Path $install "VC\Auxiliary\Build\vcvars64.bat" }
    }
    if (-not $VcVars -or -not (Test-Path $VcVars)) { throw "MSVC x64 toolset not found" }
}
$compileTest = Get-TestCompileCommand $src $exe
$compileShield = Get-TestCompileCommand $shieldSrc $shieldExe
foreach ($compile in @($compileFake, $compileTest, $compileShield)) {
    if ($VcVars) { cmd /c "`"$VcVars`" >nul && $compile" } else { cmd /c $compile }
    if ($LASTEXITCODE -ne 0) { throw "Map registry test build failed" }
}
& $shieldExe
if ($LASTEXITCODE -ne 0) { throw "Shield reader tests failed ($LASTEXITCODE)" }
# A module of the simulation's name and another build's stamp.
$wrong = Join-Path $other "HaloSimulation_tag_release.dll"
Copy-Item -Force $fake $wrong
$runs = @(@(), @("exports", $dll, $fake, "none"), @("exports", $dll, $fake, "wrong", $wrong))
if ($Simulation) {
    $runs += , @("exports", $dll, $fake, "changed", $Simulation)
    foreach ($mode in @("sim", "armor", "foreign")) { $runs += , @("exports", $dll, $fake, $mode, $Simulation) }
}
foreach ($run in $runs) {
    & $exe @run
    if ($LASTEXITCODE -ne 0) { throw "Helmet tests failed: $($run -join ' ') ($LASTEXITCODE)" }
}
if (-not $Simulation) { Write-Host "helmet: the shipped code was not tested (pass -Simulation before a release)" }
