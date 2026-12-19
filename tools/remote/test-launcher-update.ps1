# Offline regression for launcher.ps1. Run with powershell -File tools/remote/test-launcher-update.ps1.
# Load only the polling function. These fixtures never open or update a launcher.
$ErrorActionPreference = 'Stop'
$source = Join-Path $PSScriptRoot 'launcher.ps1'
$parseErrors = $null
$tree = [Management.Automation.Language.Parser]::ParseFile($source, [ref]$null, [ref]$parseErrors)
if ($parseErrors) { throw $parseErrors[0] }
$poll = $tree.Find({
    param($n)
    $n -is [Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq 'Invoke-UpdateAll'
}, $false)
. ([scriptblock]::Create($poll.Extent.Text))

function Set-State {}
function Log {}
function Start-Debuggable { $script:original }
function Invoke-Page { 'opened' }
function Start-Sleep {}
function Read-Screen {
    # Invoke-UpdateAll treats a read error as a restart. Count extra polls too.
    if ($script:queue.Count -eq 0) { $script:overread = $true; throw 'unexpected poll' }
    $frame = $script:queue.Dequeue()
    if ($frame.exited) { $script:original.HasExited = $true }
    return $frame
}

function Test-UpdatePass($name, $frames, $expected) {
    $script:original = [pscustomobject]@{ HasExited = $false }
    $script:overread = $false
    $script:queue = [System.Collections.Queue]::new([object[]]$frames)
    $Deadline = (Get-Date).AddSeconds(10)
    $result = Invoke-UpdateAll
    if ($script:overread) { throw "$name read beyond the final frame" }
    if (@($result).Count -ne 1 -or $result -ne $expected -or $script:queue.Count -ne 0) {
        throw "$name expected $expected, received $result with $($script:queue.Count) unread frames"
    }
    Write-Output "Passed $name"
}

$ready = @{ heading = '6 updates available'; button = 'Update all (6)' }
$running = @{ heading = '5 updates available'; button = 'Updating...' }
$refresh = @{ heading = 'Checking for updates...' }
$clean = @{ heading = 'Everything is up to date' }
Test-UpdatePass 'fast launcher restart' @($ready, @{ heading = 'Checking for updates...'; exited = $true }) 'restarted'
Test-UpdatePass 'new launcher already shows updates' @($ready, @{ heading = '5 updates available'; button = 'Update all (5)'; exited = $true }) 'restarted'
Test-UpdatePass 'page closed' @($ready, @{}) 'restarted'
Test-UpdatePass 'rechecking before completion' @($ready, $running, $refresh, $running, $refresh, $clean) 'done'
Test-UpdatePass 'recheck with a stale button' @($ready, @{ heading = 'Checking for updates...'; button = 'Update all (5)' }, $clean) 'done'
Test-UpdatePass 'already current' @($refresh, $clean) 'nothing'
