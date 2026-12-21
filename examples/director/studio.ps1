#Requires -Version 7.0
# Check a saved Signal Studio project, share a clean editor copy or cook the scene pair.
# Invoke this with pwsh -File so build variables belong to the child process.
[CmdletBinding()]
param(
    [Parameter(Position=0,Mandatory)][ValidateSet('Check','Share','Build')][string] $Action,
    [Parameter(Position=1,Mandatory)][string] $Project,
    [string] $Repository = (Join-Path $PSScriptRoot '..\..'),
    [string] $OutputRoot = (Join-Path (Get-Location) 'out\director'),
    [string] $Engine = (Join-Path $env:ProgramFiles 'Epic Games\UE_5.5\Engine'),
    [switch] $Install,
    [string] $Paks = $env:HCE_PAKS
)
$ErrorActionPreference = 'Stop'
if ($Install -and $Action -ne 'Build') { throw 'Use -Install with Build only.' }
function Assert-SignalGameClosed {
    if (Get-Process -Name 'HaloCampaignEvolved*','Meteorite*' -ErrorAction SilentlyContinue) {
        throw 'Close Campaign Evolved before installing a local scene.'
    }
}
if ($Install) {
    if (-not $Paks -or -not (Test-Path -LiteralPath (Join-Path $Paks 'global.utoc') -PathType Leaf)) {
        throw 'Set -Paks or HCE_PAKS to the game folder ending in Meteorite\Content\Paks.'
    }
    $Paks = (Resolve-Path -LiteralPath $Paks).Path
    Assert-SignalGameClosed
}
$editor = Join-Path $Engine 'Binaries\Win64\UnrealEditor-Cmd.exe'
$tools = Join-Path $PSScriptRoot 'studio'
if (-not (Test-Path -LiteralPath $editor -PathType Leaf)) { throw 'UE 5.5 is required. Select its Engine folder with -Engine.' }
$source = (Resolve-Path -LiteralPath $Project).Path
$root = [IO.Path]::GetFullPath($OutputRoot)
$run = Join-Path $root ('Studio-' + (Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
$copy = Join-Path $run 'SignalStudio'
$env:PYTHONDONTWRITEBYTECODE = '1'
$env:SIGNAL_CLEAN_COPY = $copy
$env:MJ_CPU_MASK = '0F'

if (-not (Get-Command python -CommandType Application -ErrorAction SilentlyContinue)) {
    throw 'Install Python 3.10 or newer and make python available on PATH.'
}
& python -c "import sys; sys.exit(0 if sys.version_info >= (3, 10) else 1)"
if ($LASTEXITCODE -ne 0) { throw 'Signal Studio requires Python 3.10 or newer.' }

function Assert-StudioExit([string] $Step) {
    if ($LASTEXITCODE -ne 0) { throw "$Step exited $LASTEXITCODE" }
}

function Invoke-StudioCheck([string] $Script, [string] $Marker) {
    $log = Join-Path $run "$Script.log"
    & $editor "$copy\SignalStudio.uproject" -run=pythonscript "-script=$tools\$Script.py" -unattended -nop4 -nosplash -stdout -FullStdOutLogOutput -AllowCommandletAudio -NoCrashDialog -NoLogTimes -corelimit=4 *> $log
    $result = $LASTEXITCODE
    Select-String -LiteralPath $log -Pattern 'LogPython: (STUDIO |SIGNAL )' | ForEach-Object { $_.Line }
    if ($result -ne 0 -or -not (Select-String -LiteralPath $log -Quiet -SimpleMatch $Marker)) {
        Select-String -LiteralPath $log -Pattern 'LogPython: Error' | Select-Object -Last 5 | ForEach-Object { $_.Line }
        throw "UE $Script failed. See local log $log"
    }
}

if ($Action -eq 'Build') {
    foreach ($tool in 'git','cargo') {
        if (-not (Get-Command $tool -CommandType Application -ErrorAction SilentlyContinue)) {
            throw "Build requires $tool on PATH. Check the Studio tools instructions."
        }
    }
    $repo = (Resolve-Path -LiteralPath $Repository).Path
    if (-not (Test-Path -LiteralPath "$repo\tools\ue\cook.ps1") -or -not (Test-Path -LiteralPath "$repo\Cargo.toml")) {
        throw 'Build needs a local MJOLNIR Git checkout. Specify -Repository with its root folder.'
    }
    # The repository cook script uses the stock 5.5 UAT location.
    if ((Resolve-Path -LiteralPath $Engine).Path -ne (Join-Path $env:ProgramFiles 'Epic Games\UE_5.5\Engine')) {
        throw 'The MJOLNIR cook requires the standard Epic Games UE 5.5 location.'
    }
    & git -C $repo cat-file -e 'HEAD:unreal/MJOLNIRMaterials/Meteorite.uproject'
    if ($LASTEXITCODE -ne 0) { throw 'Build needs a Git clone containing the MJOLNIR cook kit at HEAD.' }
    # The kit can take a debugging snapshot. Leave that off for this isolated export.
    $env:MJOLNIR_RETARGET_SNAPSHOT = ''
}
[void](New-Item -ItemType Directory -Path $run)
& python "$tools\project.py" stage $source $copy
Assert-StudioExit 'Project staging'
Invoke-StudioCheck 'clean' 'SIGNAL clean editor assets saved'
Invoke-StudioCheck 'verify' 'STUDIO all six sequences and both stages passed'
if ($Action -eq 'Share') {
    & python "$tools\project.py" export $copy "$run\SignalStudio.zip"
    Assert-StudioExit 'Studio export'
    Write-Output "Editor project $run\SignalStudio.zip"
    return
}
& python "$tools\project.py" audit $copy
Assert-StudioExit 'Studio export audit'
if ($Action -eq 'Check') {
    Write-Output 'Check passed. Review the shot framing in both preview maps.'
    return
}

# Snapshot ONLY the tracked cook project and helper. Never rename, replace
# or delete a developer's own generated assets, staging area or editor files.
$workspace = Join-Path $run 'kit'
$kit = Join-Path $workspace 'unreal\MJOLNIRMaterials'
$meteorite = Join-Path $kit 'Meteorite.uproject'
$build = Join-Path $Engine 'Build\BatchFiles\Build.bat'
$oodle = Join-Path $Engine 'Binaries\DotNET\AutomationTool\oo2core_9_win64.dll'
$zip = Join-Path $run 'kit.zip'
& git -C $repo archive --format=zip "--output=$zip" HEAD -- unreal/MJOLNIRMaterials tools/ue/cook.ps1
Assert-StudioExit 'Cook project snapshot'
Expand-Archive -LiteralPath $zip -DestinationPath $workspace
& python "$tools\project.py" cook $copy $kit
Assert-StudioExit 'Studio content selection'
Push-Location $repo
try {
    & cargo build --locked --release -j 4 -p blam-cli --bin mjolnir --target-dir "$repo\target"
    Assert-StudioExit 'MJOLNIR CLI'
    $env:MJOLNIR_RETARGET = Join-Path $repo 'target\release\mjolnir.exe'
    $env:PYTHONPATH = Join-Path $repo 'tools\iostore'
    $env:OODLE = $oodle
    & $build MeteoriteEditor Win64 Development "-Project=$meteorite" -WaitMutex -MaxParallelActions=4 -NoUBA -NoHotReload
    Assert-StudioExit 'Editor target'
    & $build Meteorite Win64 Shipping "-Project=$meteorite" -WaitMutex -MaxParallelActions=4 -NoUBA -NoHotReload
    Assert-StudioExit 'Shipping target'
    & "$workspace\tools\ue\cook.ps1" -Classes 'Material,MaterialInstanceConstant,SkeletalMeshComponent,CameraComponent,SkeletalMeshActor,CameraActor'
    $stage = Join-Path $kit 'Saved\StagedBuilds\Windows\Meteorite\Content\Paks'
    & python "$PSScriptRoot\check.py" $stage $oodle
    Assert-StudioExit 'Cook validation'
    $content = Join-Path $run 'SignalScenes'
    & python "$tools\project.py" scenes $stage $content
    Assert-StudioExit 'Scene export'
    $toc = Join-Path $content 'pakchunk22051-MJOLNIRSignal_P.utoc'
    Write-Output "Scene container $toc"
    if ($Install) {
        Assert-SignalGameClosed
        & $env:MJOLNIR_RETARGET dev install --paks $Paks --name SignalStudio $toc
        Assert-StudioExit 'Local scene installation'
        Write-Output 'SignalStudio is now the local override. Keep the signed MJOLNIRSignal and FlyCam enabled.'
    } else {
        Write-Output 'No game files changed. With HCE_PAKS set and the game closed, run from the repository root:'
        Write-Output ("& '.\target\release\mjolnir.exe' dev install --name SignalStudio '" + $toc.Replace("'", "''") + "'")
    }
} finally {
    Pop-Location
}
