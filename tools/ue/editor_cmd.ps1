# Run a Meteorite editor commandlet at below-normal priority, on every core
# unless a mask limits it (-Mask or MJ_CPU_MASK, hex; see cook.ps1).
#
#   powershell -File tools/ue/editor_cmd.ps1 -Script Scripts/build_ce_materials.py [-Mask 0xFF]
#                                            [-Ddc InstalledNoZenLocalFallback]
#
# -Ddc (or MJ_DDC) as in cook.ps1: with it this editor leaves the PC's one Zen
# server to another engine version that is at work, instead of replacing it.
#
# The editor resets its own affinity once it is up; run a watcher that
# re-pins UnrealEditor-Cmd and ShaderCompileWorker alongside (see cook.ps1).
param([Parameter(Mandatory = $true)][string]$Script, [int64]$Mask = 0,
      [switch]$AllowRendering, [switch]$StockRenderer, [string]$Ddc = "")
if ($StockRenderer -and -not $AllowRendering) { throw '-StockRenderer requires -AllowRendering' }
# MJ_CPU_MASK (hex) limits a whole batch, e.g. 0x0F for four cores; 0 or unset is every core.
if ($env:MJ_CPU_MASK) { $Mask = [Convert]::ToInt64($env:MJ_CPU_MASK, 16) }
$project = Join-Path $PSScriptRoot "..\..\unreal\MJOLNIRMaterials" | Resolve-Path
$Script = Join-Path $project $Script
$log = Join-Path $project ("Saved_" + [IO.Path]::GetFileNameWithoutExtension($Script) + ".log")
$exe = "C:\Program Files\Epic Games\UE_5.5\Engine\Binaries\Win64\UnrealEditor-Cmd.exe"
# Grass-map baking requires a real RHI. Ordinary authoring remains headless.
$renderArgs = if ($AllowRendering) { " -AllowCommandletRendering" } else { "" }
# UE decodes a new SoundWave in the project's default format before the
# importer switches it to ADPCM. Commandlets don't load decoders by default.
$waveImport = [IO.Path]::GetFileName($Script) -in @(
    "build_ce_sounds.py", "apply_pwr_ambience.py", "build_warfare_voice.py"
)
if ($waveImport) { $renderArgs += " -AllowCommandletAudio" }
# The stock renderer cannot execute Halo's fork buffer layouts. GPU-only bake
# passes opt out; ordinary authoring and all shipping cook invocations keep them.
if ($StockRenderer) { $renderArgs += " -DisablePlugins=MjolnirForkLayouts" }
if (-not $Ddc) { $Ddc = $env:MJ_DDC }
$cacheArgs = if ($Ddc) { " -ddc=$Ddc" } else { "" }
$cmd = "/c `"`"$exe`" `"$project\Meteorite.uproject`" -run=pythonscript -script=`"$Script`"$renderArgs$cacheArgs -unattended -nop4 -nosplash -stdout -FullStdOutLogOutput > `"$log`" 2>&1`""
# One Unreal process on the project at a time: conversions may run side by
# side (their staging, collision, lightmaps and bakes are their own), but the
# editor imports and the cook share unreal/MJOLNIRMaterials and its staging
# folder, so every editor commandlet and cook waits for this named mutex.
$lock = New-Object System.Threading.Mutex($false, "MjolnirMeteoriteProject")
try { [void]$lock.WaitOne() } catch [System.Threading.AbandonedMutexException] { }
try {
    # The last run's ShaderCompileWorkers inherit its log's handle and outlive
    # the editor by seconds: cmd could not open the log, the editor never
    # ran, and the caller read the last run's log (Yoyorast's landscape after
    # Death Island's, 2026-10-16). Wait for the file to come free.
    for ($i = 0; $i -lt 240; $i++) {
        try { [IO.File]::Open($log, 'OpenOrCreate', 'ReadWrite', 'None').Close(); break }
        catch { Start-Sleep -Milliseconds 500 }
    }
    $p = Start-Process -FilePath cmd.exe -ArgumentList $cmd -PassThru -WindowStyle Hidden -WorkingDirectory $project
    if ($Mask -ne 0) { $p.ProcessorAffinity = [IntPtr]$Mask }
    $p.PriorityClass = [System.Diagnostics.ProcessPriorityClass]::BelowNormal
    $p.WaitForExit()
    "editor exit $($p.ExitCode), log $log"
    Select-String -Path $log -Pattern "fork shaders:|fork layouts:|MJOLNIR|Error:|LogPython: Error" | Select-Object -First 30 | ForEach-Object { $_.Line }
    if ($p.ExitCode -ne 0) {
        # Sound imports must finish cleanly, even when Python reached its
        # last line. Preserve the handled-ensure policy for other scripts.
        if ($waveImport) { throw "Sound import failed ($($p.ExitCode)); see $log" }
        $done = Select-String -Path $log -Pattern "Python script executed successfully" -Quiet
        $ensure = Select-String -Path $log -Pattern "Handled ensure" -Quiet
        $pyError = Select-String -Path $log -Pattern "LogPython: Error" -Quiet
        if (-not ($done -and $ensure) -or $pyError) { throw "Editor commandlet failed ($($p.ExitCode)); see $log" }
        "editor exit $($p.ExitCode) from a handled ensure; the script finished"
    }
} finally { $lock.ReleaseMutex() }
