<#
.SYNOPSIS
    Let a second PC's game be driven from the development PC over the LAN.

.DESCRIPTION
    Two-PC tests (docs/two_pc_test.md) need the second PC's game files replaced,
    its logs read and its game started again many times an hour, and doing that
    by zip and USB stick is most of the time a test takes. This is a small HTTP
    server for that PC, driven by tools/remote/remote.mjs on the development PC:

        GET  /status                          game process, bridge heartbeat
        GET  /memory                          free memory, the biggest processes, kernel
                                              pools, boot time, recent exhaustion events
        POST /bridge?op=lua|console|ping|ui   a call through the MJOLNIR bridge
        POST /launch-offscreen                start the game without a desktop window or sound
        POST /launch                          start the game through Steam (closing a crash reporter left open)
        POST /quit[?force=1]                  close it
        GET  /file?root=R&path=P              read a file
        PUT  /file?root=R&path=P              write one (a loaded DLL is moved
                                              aside first, so it can be replaced
                                              while the game runs)
        GET  /list?root=R&path=P              a directory listing
        POST /move                            move files out of the game into a backup
                                              beside Meteorite, game closed (body:
                                              { backup, files: [{root, path}], restore })
        POST /shader-caches                   move the driver's and the game's shader
                                              caches aside, game closed, so the next
                                              start compiles as a first run does
        POST /window?state=minimize|restore   minimize the game's window or bring it back
        POST /install-bridge                  install the bundled bridge mod
        GET  /screenshot-background           only the selected game's window, no desktop fallback
        GET  /screenshot[?max=W][&desktop=1]  the game window as a PNG (capture.ps1);
                                              desktop=1: every monitor, no game needed
        POST /run[?wait=ms]                   a PowerShell command (the body) in this agent's
                                              session, the signed-in desktop; its output.
                                              wait=0 starts it detached (agent 13)
        POST /restart-agent                   start this script again (after its
                                              files were replaced) and exit
        GET  /launcher                        the MJOLNIR launcher's exe, version,
                                              and the last update run's state
        POST /launcher/check                  what is out of date (its --check-updates)
        POST /launcher/update                 update everything through the launcher's
                                              Updates screen (launcher.ps1, in the
                                              background; poll GET /launcher)
        POST /launcher/uninstall?slug=S       take a hub mod off through the launcher
                                              (launcher.ps1; poll GET /launcher)
        POST /launcher/install?slug=S         install a hub mod through the launcher
                                              (launcher.ps1; poll GET /launcher)
        POST /launcher/quit                   close the launcher
        GET  /objects?group=G                 the running game's objects as `mjolnir live
                                              objects --tsv` writes them (mjolnir.exe
                                              beside this script)
        POST /teleport?player=N&x=&y=&z=      move player N's biped in this PC's game: each
                                              PC owns its own player's position, so a
                                              host can't move a joiner (two-PC tests)

    Roots: "ue4ss" (the game's UE4SS folder, Mods under it), "saved"
    (%LOCALAPPDATA%\Meteorite\Saved: crash reports, config) and "agent" (this
    script's folder, so the agent can be updated from the development PC).
    Paths cannot leave their root. A token holder can already run Lua in the
    game, and now replace and restart this agent and run its input script, so
    the token is as good as a login to this PC's game account: keep it to the
    LAN and the development PC.

    Every request needs the token in an X-Mjolnir-Token header, and only
    private-network addresses are served. The token is made on the first run
    and kept in agent-token.txt beside this script. Close this window to stop.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File .\mjolnir-agent.ps1
#>
param(
    [int]$Port = 47820,
    [string]$GameDir
)

$ErrorActionPreference = "Stop"
$AgentVersion = "17"

# --- Where things are --------------------------------------------------------

if (-not $GameDir) {
    $candidates = @(
        "C:\Program Files (x86)\Steam\steamapps\common\Halo Campaign Evolved",
        "C:\Program Files\Steam\steamapps\common\Halo Campaign Evolved"
    )
    $libraryIndex = "C:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf"
    if (Test-Path $libraryIndex) {
        Select-String -Path $libraryIndex -Pattern '"path"\s+"([^"]+)"' -AllMatches | ForEach-Object {
            foreach ($match in $_.Matches) {
                $candidates += (Join-Path ($match.Groups[1].Value -replace '\\\\', '\') "steamapps\common\Halo Campaign Evolved")
            }
        }
    }
    $GameDir = $candidates | Where-Object {
        Test-Path (Join-Path $_ "Meteorite\Binaries\Win64\HaloCampaignEvolved.exe")
    } | Select-Object -First 1
}
if (-not $GameDir) { throw "Halo Campaign Evolved not found; pass -GameDir <install root>." }

$Ue4ss = Join-Path $GameDir "Meteorite\Binaries\Win64\ue4ss"
# paks: test containers (the runtime pack's UI, a map) put in place while the
# game is closed. launcher: the launcher's config folder, for the live map
# install's launcher_exe.txt (docs/live_map_install.md).
$Roots = @{
    ue4ss = $Ue4ss
    saved = Join-Path $env:LOCALAPPDATA "Meteorite\Saved"
    agent = $PSScriptRoot
    paks = Join-Path $GameDir "Meteorite\Content\Paks"
    launcher = Join-Path $env:APPDATA "com.devnull9090.mjolnir-launcher"
}
$BridgeDir = Join-Path $Ue4ss "mjolnir-bridge"

$TokenFile = Join-Path $PSScriptRoot "agent-token.txt"
if (-not (Test-Path $TokenFile)) {
    $bytes = New-Object byte[] 16
    [System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    [System.IO.File]::WriteAllText($TokenFile, (($bytes | ForEach-Object { $_.ToString("x2") }) -join ""))
}
$Token = (Get-Content $TokenFile -Raw).Trim()
$Utf8 = New-Object System.Text.UTF8Encoding($false)

# --- Helpers -----------------------------------------------------------------

function Resolve-RootPath([string]$root, [string]$relative) {
    if (-not $Roots.ContainsKey($root)) { throw "unknown root '$root' (ue4ss, saved, agent, paks or launcher)" }
    if ($relative -match '\.\.|:' -or $relative.StartsWith("\") -or $relative.StartsWith("/")) {
        throw "path must stay inside its root"
    }
    $full = [System.IO.Path]::GetFullPath((Join-Path $Roots[$root] $relative))
    if (-not $full.StartsWith([System.IO.Path]::GetFullPath($Roots[$root]), [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "path must stay inside its root"
    }
    return $full
}

function Test-Private([System.Net.IPAddress]$address) {
    $b = $address.MapToIPv4().GetAddressBytes()
    return ($b[0] -eq 10) -or ($b[0] -eq 127) -or ($b[0] -eq 192 -and $b[1] -eq 168) -or
        ($b[0] -eq 172 -and $b[1] -ge 16 -and $b[1] -le 31)
}

function Get-Game {
    $exe = Join-Path $GameDir "Meteorite\Binaries\Win64\HaloCampaignEvolved.exe"
    $games = @(Get-Process HaloCampaignEvolved -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe })
    if ($games.Count -gt 1) { throw "Multiple games in this install. Use separate game folders." }
    if ($games.Count) { return $games[0] }
}

# The MJOLNIR bridge's wire format (mods/MJOLNIRBridge/Scripts/main.lua).
function Read-BridgeMessage([string]$file) {
    try { $bytes = [System.IO.File]::ReadAllBytes($file) } catch { return $null }
    return ConvertFrom-BridgeBytes $bytes
}

# A whole message from `bytes`, or $null if it is not all there yet.
function ConvertFrom-BridgeBytes([byte[]]$bytes) {
    $text = $Utf8.GetString($bytes)
    $separator = $text.IndexOf("`n--`n")
    if ($separator -lt 0) { return $null }
    $headers = @{}
    foreach ($line in $text.Substring(0, $separator).Split("`n")) {
        if ($line -match '^(\S+)\s*(.*)$') { $headers[$Matches[1]] = $Matches[2] }
    }
    $headBytes = $Utf8.GetByteCount($text.Substring(0, $separator + 4))
    $want = [int]($headers["bytes"])
    if ($bytes.Length - $headBytes -lt $want) { return $null }
    return @{ headers = $headers; body = $Utf8.GetString($bytes, $headBytes, $want) }
}

# One call over the bridge's named pipe (native/bridge/mjolnir_bridge.c), whose
# name the heartbeat gives. $null when nothing was sent (no pipe, or it would
# not connect), so the caller uses the files without running it twice; once
# the request is written, a failure is an answer, never a second try.
function Invoke-BridgePipe([string]$pipe, [byte[]]$request, [int]$id, [int]$timeoutMs) {
    $name = $pipe -replace '^\\\\\.\\pipe\\', ''
    $client = New-Object System.IO.Pipes.NamedPipeClientStream(".", $name,
        [System.IO.Pipes.PipeDirection]::InOut, [System.IO.Pipes.PipeOptions]::Asynchronous)
    try {
        try { $client.Connect([Math]::Min(3000, $timeoutMs)) } catch { return $null }
        try {
            $client.Write($request, 0, $request.Length)
            $client.Flush()
            $buffer = New-Object byte[] 65536
            $received = New-Object System.IO.MemoryStream
            $deadline = (Get-Date).AddMilliseconds($timeoutMs)
            while ($true) {
                $remaining = [int]($deadline - (Get-Date)).TotalMilliseconds
                $read = $client.ReadAsync($buffer, 0, $buffer.Length)
                if ($remaining -le 0 -or -not $read.Wait($remaining)) {
                    return @{ ok = $false; body = "the bridge did not answer on its pipe within $timeoutMs ms" }
                }
                $n = $read.Result
                if ($n -le 0) { return @{ ok = $false; body = "the bridge closed its pipe without an answer (the game may have closed)" } }
                $received.Write($buffer, 0, $n)
                $message = ConvertFrom-BridgeBytes $received.ToArray()
                if ($message) {
                    if ([int]$message.headers["id"] -ne $id) {
                        return @{ ok = $false; body = "the bridge answered request $($message.headers["id"]) on its pipe, not $id" }
                    }
                    return @{ ok = ($message.headers["ok"] -eq "1"); body = $message.body }
                }
            }
        } catch {
            return @{ ok = $false; body = "the bridge's pipe failed mid-call: $($_.Exception.Message)" }
        }
    } finally {
        $client.Dispose()
    }
}

$script:NextId = [int]((Get-Date).Ticks % 1000000)
function Invoke-Bridge([string]$op, [string]$body, [int]$timeoutMs) {
    $game = Get-Game
    if (-not $game) { return @{ ok = $false; body = "the selected game is not running" } }
    New-Item -ItemType Directory -Path $BridgeDir -Force | Out-Null
    $request = Join-Path $BridgeDir "request.txt"
    $response = Join-Path $BridgeDir "response.txt"
    $script:NextId++
    $id = $script:NextId
    $payload = $Utf8.GetBytes($body)
    $head = $Utf8.GetBytes("mjolnir-bridge 1`nid $id`nop $op`nbytes $($payload.Length)`n--`n")
    # The pipe first, when the heartbeat names one.
    $status = Get-BridgeStatus
    if ($status -and $status["pipe"] -and $status["pipe"] -ne "none") {
        if ($status["pipe"] -ne "\\.\pipe\mjolnir-bridge-$($game.Id)") {
            return @{ ok = $false; body = "waiting for this game's Bridge heartbeat" }
        }
        $answer = Invoke-BridgePipe $status["pipe"] ($head + $payload) $id $timeoutMs
        if ($answer) { return $answer }
    }
    Remove-Item $response -ErrorAction SilentlyContinue
    $temporary = Join-Path $BridgeDir "request.$id.tmp"
    [System.IO.File]::WriteAllBytes($temporary, $head + $payload)
    Move-Item $temporary $request -Force
    $deadline = (Get-Date).AddMilliseconds($timeoutMs)
    while ((Get-Date) -lt $deadline) {
        $message = Read-BridgeMessage $response
        if ($message -and [int]$message.headers["id"] -eq $id) {
            return @{ ok = ($message.headers["ok"] -eq "1"); body = $message.body }
        }
        if (-not (Get-Game)) { return @{ ok = $false; body = "the game is not running" } }
        Start-Sleep -Milliseconds 50
    }
    return @{ ok = $false; body = "the bridge did not answer within $timeoutMs ms" }
}

function Get-BridgeStatus {
    $message = Read-BridgeMessage (Join-Path $BridgeDir "status.txt")
    if (-not $message) { return $null }
    $fields = @{}
    foreach ($line in $message.body.Split("`n")) { if ($line -match '^(\S+)\s+(.*)$') { $fields[$Matches[1]] = $Matches[2] } }
    return $fields
}

function Install-Bridge {
    $source = Join-Path $PSScriptRoot "MJOLNIRBridge"
    if (-not (Test-Path $source)) { throw "no MJOLNIRBridge folder beside the agent" }
    # The bridge's DLL (its named pipe) stays loaded for the life of the game:
    # deleting the folder under it would fail part-way and leave a mix.
    if (Get-Game) { throw "close the game first: the bridge's DLL is loaded while it runs" }
    $mods = Join-Path $Ue4ss "Mods"
    $destination = Join-Path $mods "MJOLNIRBridge"
    if (Test-Path $destination) { Remove-Item $destination -Recurse -Force }
    Copy-Item $source $destination -Recurse
    $modsTxt = Join-Path $mods "mods.txt"
    $lines = if (Test-Path $modsTxt) { @(Get-Content $modsTxt) } else { @() }
    $note = "already enabled"
    if (-not ($lines | Where-Object { $_ -match '^\s*MJOLNIRBridge\s*:' })) {
        # Keybinds must stay last in mods.txt; add above the comment that introduces it.
        $anchor = ($lines | Select-String -Pattern "Built-in keybinds" | Select-Object -First 1)
        if ($anchor) {
            $index = $anchor.LineNumber - 1
            $lines = $lines[0..($index - 1)] + "MJOLNIRBridge : 1" + $lines[$index..($lines.Count - 1)]
        } else {
            $lines += "MJOLNIRBridge : 1"
        }
        [System.IO.File]::WriteAllLines($modsTxt, $lines, $Utf8)   # no BOM: UE4SS would read it into the first name
        $note = "enabled in mods.txt"
    }
    New-Item -ItemType Directory -Path $BridgeDir -Force | Out-Null
    return "bridge installed, $note; restart the game to load it"
}

# The installed launcher: where it last recorded itself (hub::record_exe_path),
# else where its installer puts it.
function Get-LauncherExe {
    $recorded = Join-Path $Roots.launcher "launcher_exe.txt"
    if (Test-Path $recorded) {
        $exe = (Get-Content $recorded -Raw).Trim()
        if ($exe -and (Test-Path $exe)) { return $exe }
    }
    $default = Join-Path $env:LOCALAPPDATA "MJOLNIR-Launcher\mjolnir-launcher.exe"
    if (Test-Path $default) { return $default }
    throw "the MJOLNIR launcher is not installed"
}

function Get-LauncherRun {
    $file = Join-Path $PSScriptRoot "launcher-update.json"
    if (-not (Test-Path $file)) { return $null }
    return (Get-Content $file -Raw | ConvertFrom-Json)
}

$script:LauncherRun = $null

# Replace a file even while the game holds it open: a loaded DLL can be renamed
# though not overwritten.
function Write-RootFile([string]$full, [byte[]]$bytes) {
    New-Item -ItemType Directory -Path (Split-Path $full) -Force | Out-Null
    if (Test-Path $full) {
        try {
            [System.IO.File]::WriteAllBytes($full, $bytes)
            return "written"
        } catch {
            $aside = "$full.old-$((Get-Date).ToString('HHmmss'))"
            Move-Item $full $aside
            [System.IO.File]::WriteAllBytes($full, $bytes)
            return "written; the open file was moved to $(Split-Path $aside -Leaf)"
        }
    }
    [System.IO.File]::WriteAllBytes($full, $bytes)
    return "written"
}

# Where this PC's memory is: a process list misses what drivers hold, so the
# kernel pools come too, and Windows' own events name past offenders (2004) and
# unclean restarts (41, 6008, 1001).
function Get-MemoryReport {
    $os = Get-CimInstance Win32_OperatingSystem
    $mb = { param($bytes) [math]::Round($bytes / 1MB) }
    $processes = @(Get-Process | Group-Object ProcessName | ForEach-Object {
        @{
            name = $_.Name; count = $_.Count
            private_mb = & $mb (($_.Group | Measure-Object PrivateMemorySize64 -Sum).Sum)
            working_mb = & $mb (($_.Group | Measure-Object WorkingSet64 -Sum).Sum)
            handles = ($_.Group | Measure-Object HandleCount -Sum).Sum
        }
    } | Sort-Object { $_.private_mb } -Descending | Select-Object -First 15)
    $pools = $null
    try {
        $samples = (Get-Counter '\Memory\Pool Nonpaged Bytes', '\Memory\Pool Paged Bytes', '\Memory\Committed Bytes', '\Memory\Cache Bytes').CounterSamples
        $pools = @{}
        foreach ($s in $samples) { $pools[($s.Path -replace '^.*\\', '')] = & $mb $s.CookedValue }
    } catch { $pools = "$_" }
    $events = @()
    try {
        $events = @(Get-WinEvent -MaxEvents 12 -FilterHashtable @{ LogName = "System"; Id = 2004, 41, 6008, 1001; StartTime = (Get-Date).AddDays(-14) } | ForEach-Object {
            $text = "$($_.Message)"
            @{ at = $_.TimeCreated.ToString("s"); id = $_.Id; message = $text.Substring(0, [math]::Min(1500, $text.Length)) }
        })
    } catch { }
    return @{
        booted = $os.LastBootUpTime.ToString("s"); now = (Get-Date).ToString("s")
        total_mb = [math]::Round($os.TotalVisibleMemorySize / 1KB); free_mb = [math]::Round($os.FreePhysicalMemory / 1KB)
        commit_limit_mb = [math]::Round($os.TotalVirtualMemorySize / 1KB); commit_free_mb = [math]::Round($os.FreeVirtualMemory / 1KB)
        pools = $pools; processes = $processes; events = $events
    }
}

# --- HTTP --------------------------------------------------------------------

function Send-Response($stream, [int]$status, [byte[]]$body, [string]$type = "application/json") {
    $reason = @{ 200 = "OK"; 400 = "Bad Request"; 401 = "Unauthorized"; 403 = "Forbidden"; 404 = "Not Found"; 500 = "Internal Server Error" }[$status]
    $head = $Utf8.GetBytes("HTTP/1.1 $status $reason`r`nContent-Type: $type`r`nContent-Length: $($body.Length)`r`nConnection: close`r`n`r`n")
    $stream.Write($head, 0, $head.Length)
    $stream.Write($body, 0, $body.Length)
}

function Send-Json($stream, [int]$status, $value) {
    Send-Response $stream $status ($Utf8.GetBytes(($value | ConvertTo-Json -Depth 5 -Compress)))
}

function Read-Request($stream) {
    $head = New-Object System.Collections.Generic.List[byte]
    $one = New-Object byte[] 1
    while ($true) {   # headers, up to the blank line
        $n = $stream.Read($one, 0, 1)
        if ($n -le 0) { return $null }
        $head.Add($one[0])
        $c = $head.Count
        if ($c -ge 4 -and $head[$c - 4] -eq 13 -and $head[$c - 3] -eq 10 -and $head[$c - 2] -eq 13 -and $head[$c - 1] -eq 10) { break }
        if ($c -gt 65536) { throw "headers too long" }
    }
    $lines = @($Utf8.GetString($head.ToArray()) -split "`r`n" | Where-Object { $_ })
    $method, $target = $lines[0].Split(" ")[0, 1]
    $headers = @{}
    foreach ($line in ($lines | Select-Object -Skip 1)) {
        $colon = $line.IndexOf(":")
        if ($colon -gt 0) { $headers[$line.Substring(0, $colon).Trim().ToLower()] = $line.Substring($colon + 1).Trim() }
    }
    $length = [int]($headers["content-length"])
    $body = New-Object byte[] $length
    $read = 0
    while ($read -lt $length) {
        $n = $stream.Read($body, $read, $length - $read)
        if ($n -le 0) { throw "connection closed mid-body" }
        $read += $n
    }
    $path, $query = $target.Split("?", 2)
    $params = @{}
    if ($query) {
        foreach ($pair in $query.Split("&")) {
            $key, $value = $pair.Split("=", 2)
            $params[[System.Uri]::UnescapeDataString($key)] = [System.Uri]::UnescapeDataString([string]$value)
        }
    }
    return @{ method = $method; path = $path; params = $params; headers = $headers; body = $body }
}

# Move files or folders from paks and ue4ss into <install>\<backup>, keeping
# their paths under the install, so nothing the launcher did not install hides
# what the hub is missing. Nothing is deleted: the ledger is written before the
# first move, and `restore` (a script's text) goes beside it. Another call to
# the same backup adds to its ledger.
function Move-ToBackup($spec) {
    if ($spec.backup -notmatch '^MJOLNIR-backup-\d{8}$') { throw "backup must be MJOLNIR-backup-<yyyymmdd>" }
    $install = [System.IO.Path]::GetFullPath($GameDir).TrimEnd("\")
    $backup = Join-Path $install $spec.backup
    $moves = @()
    foreach ($file in $spec.files) {
        if ($file.root -ne "paks" -and $file.root -ne "ue4ss") { throw "only paks and ue4ss can be moved" }
        $from = Resolve-RootPath $file.root $file.path
        if (-not (Test-Path -LiteralPath $from)) { throw "no such file: $($file.root)/$($file.path)" }
        $item = Get-Item -LiteralPath $from
        $relative = $from.Substring($install.Length + 1)
        $moves += [pscustomobject]@{
            path = $relative.Replace("\", "/"); dir = [bool]$item.PSIsContainer
            size = if ($item.PSIsContainer) { -1 } else { $item.Length }
            from = $from; to = (Join-Path $backup $relative)
        }
    }
    New-Item -ItemType Directory -Force -Path $backup | Out-Null
    $ledgerFile = Join-Path $backup "ledger.json"
    $earlier = @()
    if (Test-Path -LiteralPath $ledgerFile) { $earlier = @((Get-Content -LiteralPath $ledgerFile -Raw | ConvertFrom-Json).moved) }
    $entries = @($earlier) + @($moves | Select-Object path, dir, size)
    $ledger = @{ made = (Get-Date).ToString("s"); host = $env:COMPUTERNAME; moved = $entries }
    [System.IO.File]::WriteAllText($ledgerFile, ($ledger | ConvertTo-Json -Depth 4), $Utf8)
    if ($spec.restore) { [System.IO.File]::WriteAllText((Join-Path $backup "restore.ps1"), [string]$spec.restore, $Utf8) }
    $failed = @()
    foreach ($move in $moves) {
        try {
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $move.to) | Out-Null
            Move-Item -LiteralPath $move.from -Destination $move.to -ErrorAction Stop
        } catch { $failed += "$($move.path): $($_.Exception.Message)" }
    }
    return @{ ok = ($failed.Count -eq 0); moved = $moves.Count - $failed.Count; failed = $failed; backup = $backup }
}

# Everything a first run of the game does not have: the driver's compiled
# shaders and the game's pipeline cache. Some bugs show only then (a Flux coast
# whose one ground capture ran before the terrain could draw). Moved, not
# deleted; a folder the driver holds open is reported and left.
# The game's objects, read from outside by the MJOLNIR CLI beside this script
# (`remote.mjs deploy-agent` puts target\release\mjolnir.exe there). One row a
# line: index, handle, kind, group, tag, x, y, z (sim units), body, shield,
# parent, owner ("player N"), facing in degrees, address, team.
function Get-Objects([string]$group) {
    $cli = Join-Path $PSScriptRoot "mjolnir.exe"
    if (-not (Test-Path $cli)) { throw "mjolnir.exe is not beside the agent (remote.mjs deploy-agent)" }
    if ($group -notmatch '^[a-z]{0,4}$') { throw "bad group" }
    $out = Join-Path ([System.IO.Path]::GetTempPath()) "mjolnir-agent-objects.tsv"
    Remove-Item $out -ErrorAction SilentlyContinue
    $arguments = @("live", "objects", "--tsv", $out)
    if ($group) { $arguments += @("--group", $group) }
    $text = & $cli @arguments 2>&1 | Out-String
    if (-not (Test-Path $out)) { throw "mjolnir live objects wrote nothing: $($text.Trim())" }
    return [System.IO.File]::ReadAllText($out)
}

# A player's biped moved by writing its position (object +0x44, three floats,
# sim units). The write goes only where the listing's position is found, so a
# stale or wrong address is refused rather than written over.
function Move-Player([int]$player, [single]$x, [single]$y, [single]$z) {
    $game = Get-Game
    if (-not $game) { throw "the game is not running" }
    if (-not ("Mjolnir.Memory" -as [type])) {
        Add-Type -Namespace Mjolnir -Name Memory -MemberDefinition @'
[DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr OpenProcess(int access, bool inherit, int pid);
[DllImport("kernel32.dll", SetLastError = true)] public static extern bool ReadProcessMemory(IntPtr process, IntPtr address, byte[] buffer, IntPtr size, out IntPtr done);
[DllImport("kernel32.dll", SetLastError = true)] public static extern bool WriteProcessMemory(IntPtr process, IntPtr address, byte[] buffer, IntPtr size, out IntPtr done);
[DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr handle);
'@
    }
    $row = (Get-Objects "bipd") -split "`r?`n" | Where-Object { ($_ -split "`t")[11] -eq "player $player" } | Select-Object -First 1
    if (-not $row) { throw "player $player has no biped" }
    $c = $row -split "`t"
    $address = [IntPtr][Convert]::ToInt64($c[13], 16)
    $listed = @([double]$c[5], [double]$c[6], [double]$c[7])
    $process = [Mjolnir.Memory]::OpenProcess(0x38, $false, $game.Id)
    if ($process -eq [IntPtr]::Zero) { throw "OpenProcess refused" }
    try {
        $buffer = New-Object byte[] 12
        $done = [IntPtr]::Zero
        if (-not [Mjolnir.Memory]::ReadProcessMemory($process, [IntPtr]($address.ToInt64() + 0x44), $buffer, [IntPtr]12, [ref]$done)) { throw "could not read the biped" }
        $before = @(0, 4, 8 | ForEach-Object { [BitConverter]::ToSingle($buffer, $_) })
        for ($i = 0; $i -lt 3; $i++) {
            if ([Math]::Abs($before[$i] - $listed[$i]) -gt 0.05) { throw "+0x44 reads $($before -join ' '), not the listed $($listed -join ' '): not writing" }
        }
        $bytes = [BitConverter]::GetBytes($x) + [BitConverter]::GetBytes($y) + [BitConverter]::GetBytes($z)
        if (-not [Mjolnir.Memory]::WriteProcessMemory($process, [IntPtr]($address.ToInt64() + 0x44), [byte[]]$bytes, [IntPtr]12, [ref]$done)) { throw "could not write the biped" }
    } finally { [void][Mjolnir.Memory]::CloseHandle($process) }
    return @{ ok = $true; player = $player; before = $before; after = @($x, $y, $z) }
}

function Move-ShaderCaches {
    $low = Join-Path (Split-Path -Parent $env:LOCALAPPDATA) "LocalLow"
    $aside = Join-Path $env:LOCALAPPDATA ("MJOLNIR-shader-cache-aside\" + (Get-Date -Format "yyyyMMdd-HHmmss"))
    $caches = @(
        (Join-Path $env:LOCALAPPDATA "D3DSCache"),
        (Join-Path $env:LOCALAPPDATA "NVIDIA\DXCache"),
        (Join-Path $env:LOCALAPPDATA "NVIDIA\GLCache"),
        (Join-Path $low "NVIDIA\PerDriverVersion\DXCache"),
        (Join-Path $env:LOCALAPPDATA "AMD\DxCache"),
        (Join-Path $env:LOCALAPPDATA "AMD\DxcCache"),
        (Join-Path $Roots.saved "Meteorite_PCD3D_SM6.upipelinecache")
    )
    $moved = @(); $failed = @(); $n = 0
    New-Item -ItemType Directory -Force -Path $aside | Out-Null
    foreach ($cache in $caches) {
        if (-not (Test-Path -LiteralPath $cache)) { continue }
        $n += 1
        $to = Join-Path $aside "$n-$(Split-Path -Leaf $cache)"
        try {
            Move-Item -LiteralPath $cache -Destination $to -ErrorAction Stop
            $moved += $cache
        } catch {
            # A service holds a file in it (NVIDIA's DXCache): the rest can go
            # one by one, which is all the game's own entries need.
            New-Item -ItemType Directory -Force -Path $to | Out-Null
            $held = 0; $took = 0
            foreach ($item in @(Get-ChildItem -LiteralPath $cache -Force -ErrorAction SilentlyContinue)) {
                try { Move-Item -LiteralPath $item.FullName -Destination $to -ErrorAction Stop; $took += 1 } catch { $held += 1 }
            }
            $moved += "$cache ($took moved, $held held open)"
            if ($took -eq 0) { $failed += "${cache}: $($_.Exception.Message)" }
        }
    }
    return @{ ok = ($failed.Count -eq 0); moved = $moved; failed = $failed; aside = $aside }
}

function Handle($request, $stream) {
    $p = $request.params
    $backgroundShot = $request.path -eq "/screenshot-background"
    $route = if ($backgroundShot) { "/screenshot" } else { $request.path }
    switch ("$($request.method) $route") {
        "GET /status" {
            $game = Get-Game
            Send-Json $stream 200 @{
                agent = $AgentVersion; host = $env:COMPUTERNAME; install = $GameDir
                running = [bool]$game; pid = if ($game) { $game.Id } else { $null }
                bridge = Get-BridgeStatus
            }
        }
        "GET /memory" { Send-Json $stream 200 (Get-MemoryReport) }
        "POST /bridge" {
            $timeout = if ($p["timeout"]) { [int]$p["timeout"] } else { 15000 }
            $op = if ($p["op"]) { $p["op"] } else { "lua" }
            Send-Json $stream 200 (Invoke-Bridge $op ($Utf8.GetString($request.body)) $timeout)
        }
        "POST /launch-offscreen" {
            if (Get-Game) { Send-Json $stream 200 @{ ok = $false; note = "already running" }; return }
            $win64 = Join-Path $GameDir "Meteorite\Binaries\Win64"
            $psi = New-Object System.Diagnostics.ProcessStartInfo
            $psi.FileName = Join-Path $win64 "HaloCampaignEvolved.exe"
            $psi.WorkingDirectory = $win64
            $psi.UseShellExecute = $false
            $psi.CreateNoWindow = $true
            $psi.WindowStyle = [System.Diagnostics.ProcessWindowStyle]::Hidden
            $psi.Arguments = "-RenderOffScreen -unattended -nosplash -nosound"
            if (Test-Path -LiteralPath (Join-Path $GameDir "start_protected_game.exe")) { $psi.Arguments += " -noeac" }
            $psi.EnvironmentVariables["SteamAppId"] = "2806050"
            $psi.EnvironmentVariables["SteamGameId"] = "2806050"
            $client = [System.Diagnostics.Process]::Start($psi)
            Send-Json $stream 200 @{ ok = $true; note = "launched offscreen"; pid = $client.Id }
        }
        "POST /launch" {
            if (Get-Game) { Send-Json $stream 200 @{ ok = $false; note = "already running" }; return }
            # A crash leaves the crash reporter open, and Steam will not start
            # the game again while it is.
            $reporters = @(Get-Process CrashReportClient -ErrorAction SilentlyContinue)
            $reporters | Stop-Process -Force -ErrorAction SilentlyContinue
            # The start-up logos set aside, as the launcher's "Skip intro
            # videos" does (?intro=1 keeps them): ~20 s sooner to the menu.
            $movie = Join-Path $GameDir "Meteorite\Content\Movies\LogoParade.mp4"
            $aside = "$movie.mjolnir-skip"
            if ($p["intro"] -eq "1") {
                if ((Test-Path $aside) -and -not (Test-Path $movie)) { Move-Item $aside $movie }
            } elseif (Test-Path $movie) {
                if (Test-Path $aside) { Remove-Item $aside -Force }
                Move-Item $movie $aside
            }
            # The launcher raises UE4SS's scan time to at least 120 s before
            # every launch (MIN_SECONDS_TO_SCAN, apps/launcher lib.rs); a start
            # through Steam skips that, and on a slower PC the stock 60 s gives
            # up before the engine's first tick: no Lua mod runs at all.
            $ini = Join-Path $Ue4ss "UE4SS-settings.ini"
            if (Test-Path $ini) {
                $text = [System.IO.File]::ReadAllText($ini)
                $raised = [regex]::Replace($text, '(?m)^(\s*SecondsToScanBeforeGivingUp\s*=\s*)(\d+)', {
                    param($m) if ([int]$m.Groups[2].Value -lt 120) { $m.Groups[1].Value + "120" } else { $m.Value } })
                if ($raised -ne $text) { [System.IO.File]::WriteAllText($ini, $raised) }
            }
            $eacExe = Join-Path $GameDir "start_protected_game.exe"
            $useNoEac = ($p["noeac"] -eq "1") -or (Test-Path -LiteralPath $eacExe)
            if ($useNoEac) {
                $win64 = Join-Path $GameDir "Meteorite\Binaries\Win64"
                $exe = Join-Path $win64 "HaloCampaignEvolved.exe"
                if (-not (Test-Path -LiteralPath $exe)) { throw "game executable not found: $exe" }
                $psi = New-Object System.Diagnostics.ProcessStartInfo
                $psi.FileName = $exe
                $psi.Arguments = "-noeac"
                $psi.WorkingDirectory = $win64
                $psi.UseShellExecute = $false
                $psi.EnvironmentVariables["SteamAppId"] = "2806050"
                $psi.EnvironmentVariables["SteamGameId"] = "2806050"
                [void][System.Diagnostics.Process]::Start($psi)
                $note = if ($reporters.Count) { "launched direct -noeac (closed the crash reporter first)" } else { "launched direct -noeac" }
            } else {
                Start-Process "steam://rungameid/2806050"
                $note = if ($reporters.Count) { "launched through Steam (closed the crash reporter first)" } else { "launched through Steam" }
            }
            # A start that stalls before the engine's first tick leaves no
            # crash report, event or log: hangwatch.ps1 dumps it into hangs\.
            $watch = Join-Path $PSScriptRoot "hangwatch.ps1"
            if (Test-Path $watch) {
                Start-Process powershell -WindowStyle Hidden -ArgumentList @("-NoProfile", "-ExecutionPolicy", "Bypass",
                    "-File", "`"$watch`"", "-Log", "`"$(Join-Path $Ue4ss 'UE4SS.log')`"")
            }
            Send-Json $stream 200 @{ ok = $true; note = $note }
        }
        "POST /quit" {
            $game = Get-Game
            if (-not $game) { Send-Json $stream 200 @{ ok = $true; note = "not running" }; return }
            if ($p["force"] -eq "1") { Stop-Process -Id $game.Id -Force }
            elseif ($game.MainWindowHandle -eq [IntPtr]::Zero) {
                $reply = Invoke-Bridge "console" "quit" 2500
                if (-not $reply.ok -and -not $game.HasExited) { Send-Json $stream 200 $reply; return }
            } else { $game.CloseMainWindow() | Out-Null }
            Send-Json $stream 200 @{ ok = $true; note = "closing pid $($game.Id)" }
        }
        "GET /file" {
            $full = Resolve-RootPath $p["root"] $p["path"]
            if (-not (Test-Path $full -PathType Leaf)) { Send-Json $stream 404 @{ error = "no such file" }; return }
            # FileShare.ReadWrite: the game keeps its logs open for writing.
            $file = [System.IO.File]::Open($full, "Open", "Read", "ReadWrite")
            try {
                $bytes = New-Object byte[] $file.Length
                $read = 0
                while ($read -lt $bytes.Length) { $read += $file.Read($bytes, $read, $bytes.Length - $read) }
            } finally { $file.Close() }
            Send-Response $stream 200 $bytes "application/octet-stream"
        }
        "PUT /file" {
            $full = Resolve-RootPath $p["root"] $p["path"]
            Send-Json $stream 200 @{ ok = $true; note = (Write-RootFile $full $request.body); bytes = $request.body.Length }
        }
        "GET /list" {
            $full = Resolve-RootPath $p["root"] ([string]$p["path"])
            if (-not (Test-Path $full -PathType Container)) { Send-Json $stream 404 @{ error = "no such directory" }; return }
            $items = @(Get-ChildItem $full | Sort-Object LastWriteTime -Descending | ForEach-Object {
                @{ name = $_.Name; dir = $_.PSIsContainer; size = if ($_.PSIsContainer) { 0 } else { $_.Length }; modified = $_.LastWriteTime.ToString("s") }
            })
            Send-Json $stream 200 @{ items = $items }
        }
        "POST /move" {
            if (Get-Game) { Send-Json $stream 409 @{ error = "close the game first" }; return }
            $spec = $Utf8.GetString($request.body) | ConvertFrom-Json
            Send-Json $stream 200 (Move-ToBackup $spec)
        }
        "POST /window" {
            $game = Get-Game
            if (-not $game) { Send-Json $stream 409 @{ error = "the game is not running" }; return }
            if (-not ("Mjolnir.Window" -as [type])) {
                Add-Type -Namespace Mjolnir -Name Window -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool ShowWindowAsync(System.IntPtr window, int command);
[System.Runtime.InteropServices.DllImport("user32.dll")] public static extern bool IsIconic(System.IntPtr window);
'@
            }
            $command = if ($p["state"] -eq "restore") { 9 } else { 6 }   # SW_RESTORE, SW_MINIMIZE
            [void][Mjolnir.Window]::ShowWindowAsync($game.MainWindowHandle, $command)
            Start-Sleep -Milliseconds 300
            Send-Json $stream 200 @{ ok = $true; minimized = [Mjolnir.Window]::IsIconic($game.MainWindowHandle) }
        }
        "POST /shader-caches" {
            if (Get-Game) { Send-Json $stream 409 @{ error = "close the game first" }; return }
            Send-Json $stream 200 (Move-ShaderCaches)
        }
        "POST /install-bridge" { Send-Json $stream 200 @{ ok = $true; note = (Install-Bridge) } }
        "POST /input" {
            Send-Json $stream 410 @{ ok = $false; error = "Desktop input is disabled. Use remote.mjs input or ui." }
        }
        "GET /screenshot" {
            $script = Join-Path $PSScriptRoot "capture.ps1"
            if (-not (Test-Path $script)) { Send-Json $stream 404 @{ error = "capture.ps1 is not beside the agent (remote.mjs deploy-agent)" }; return }
            $desktop = -not $backgroundShot -and $p["desktop"] -eq "1"
            $game = Get-Game
            if (-not $desktop -and -not $game) { Send-Json $stream 200 @{ ok = $false; error = "the selected game is not running" }; return }
            $max = if ($p["max"]) { [int]$p["max"] } else { 1280 }
            $file = Join-Path ([System.IO.Path]::GetTempPath()) "mjolnir-agent-shot.png"
            Remove-Item $file -ErrorAction SilentlyContinue
            $captureArgs = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $script, "-OutFile", $file, "-MaxWidth", $max)
            if ($desktop) { $captureArgs += "-Desktop" }
            else { $captureArgs += @("-ProcessId", $game.Id, "-BackgroundOnly") }
            $out = & powershell @captureArgs 2>&1 | Out-String
            if (-not (Test-Path $file)) { Send-Json $stream 500 @{ error = "no capture: $($out.Trim())" }; return }
            Send-Response $stream 200 ([System.IO.File]::ReadAllBytes($file)) "image/png"
            Remove-Item $file -ErrorAction SilentlyContinue
        }
        "POST /run" {
            # A PowerShell command in this agent's session: the signed-in
            # desktop, which an SSH session cannot reach (start Steam, a
            # launcher window, anything with a UI). wait=0 starts it detached.
            # Progress records and errors would come back as CLIXML on stderr:
            # silence the one and fold the other into the text output.
            # An error written on the way makes the exit code 1; `exit N` still wins.
            $command = "`$ProgressPreference = 'SilentlyContinue'`n`$mjFailed = `$false`n& {`n" + $Utf8.GetString($request.body) +
                "`n} 2>&1 | ForEach-Object { if (`$_ -is [System.Management.Automation.ErrorRecord]) { `$mjFailed = `$true }; `$_ } | Out-String -Width 250 -Stream`n" +
                "if (`$mjFailed) { exit 1 }"
            $encoded = [Convert]::ToBase64String([System.Text.Encoding]::Unicode.GetBytes($command))
            $wait = if ($p["wait"]) { [int]$p["wait"] } else { 60000 }
            if ($wait -le 0) {
                $started = Start-Process powershell -PassThru -WindowStyle Minimized -ArgumentList @("-NoProfile", "-ExecutionPolicy", "Bypass", "-EncodedCommand", $encoded)
                Send-Json $stream 200 @{ ok = $true; pid = $started.Id; note = "started detached" }; return
            }
            $outFile = Join-Path ([System.IO.Path]::GetTempPath()) "mjolnir-agent-run-$([guid]::NewGuid().ToString('N')).txt"
            $run = Start-Process powershell -PassThru -WindowStyle Hidden -RedirectStandardOutput $outFile -RedirectStandardError "$outFile.err" `
                -ArgumentList @("-NoProfile", "-ExecutionPolicy", "Bypass", "-EncodedCommand", $encoded)
            $null = $run.Handle   # without a handle taken now, ExitCode reads empty after the exit
            $finished = $run.WaitForExit($wait)
            if (-not $finished) { $run | Stop-Process -Force -ErrorAction SilentlyContinue }
            $text = ((Get-Content $outFile -Raw -ErrorAction SilentlyContinue) + (Get-Content "$outFile.err" -Raw -ErrorAction SilentlyContinue))
            Remove-Item $outFile, "$outFile.err" -ErrorAction SilentlyContinue
            Send-Json $stream 200 @{ ok = ($finished -and $run.ExitCode -eq 0); exit = $(if ($finished) { $run.ExitCode } else { $null }); timedOut = (-not $finished); output = "$text".TrimEnd() }
        }
        "POST /restart-agent" {
            Send-Json $stream 200 @{ ok = $true; note = "restarting" }
            $stream.Flush()
            Start-Process powershell -ArgumentList @("-ExecutionPolicy", "Bypass", "-File", "`"$PSCommandPath`"", "-Port", $Port)
            $script:Restart = $true
        }
        "GET /launcher" {
            $exe = Get-LauncherExe
            Send-Json $stream 200 @{
                exe = $exe; version = (Get-Item $exe).VersionInfo.ProductVersion
                running = [bool](Get-Process mjolnir-launcher -ErrorAction SilentlyContinue)
                updating = [bool]($script:LauncherRun -and -not $script:LauncherRun.HasExited)
                run = Get-LauncherRun
            }
        }
        "POST /launcher/check" {
            # Answers while a launcher window is open: --check-updates runs
            # ahead of its single-instance check (preflight.rs).
            $exe = Get-LauncherExe
            $version = (Get-Item $exe).VersionInfo.ProductVersion
            if ([version]($version -replace '[^0-9.].*$', '') -lt [version]"0.17.0") {
                Send-Json $stream 200 @{ error = "launcher $version is older than 0.17.0, the first to answer --check-updates; launcher/update still works" }; return
            }
            $out = Join-Path ([System.IO.Path]::GetTempPath()) "mjolnir-agent-check.json"
            Remove-Item $out -ErrorAction SilentlyContinue
            $check = Start-Process $exe -ArgumentList @("--check-updates", "--out", "`"$out`"") -PassThru
            if (-not $check.WaitForExit(180000)) { $check | Stop-Process -Force; throw "--check-updates did not finish in 3 minutes" }
            if (-not (Test-Path $out)) { throw "--check-updates wrote nothing (a launcher older than 0.17.0?)" }
            Send-Response $stream 200 ([System.IO.File]::ReadAllBytes($out))
        }
        "POST /launcher/uninstall" {
            if ($script:LauncherRun -and -not $script:LauncherRun.HasExited) { Send-Json $stream 200 @{ ok = $false; error = "a launcher run is already going" }; return }
            if (Get-Game) { Send-Json $stream 200 @{ ok = $false; error = "the game is running; quit it first" }; return }
            if ($p["slug"] -notmatch '^[a-z0-9-]+$') { Send-Json $stream 200 @{ ok = $false; error = "bad slug" }; return }
            $script = Join-Path $PSScriptRoot "launcher.ps1"
            $exe = Get-LauncherExe
            $script:LauncherRun = Start-Process powershell -PassThru -WindowStyle Minimized -ArgumentList @(
                "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$script`"", "-Exe", "`"$exe`"", "-Uninstall", $p["slug"])
            Send-Json $stream 200 @{ ok = $true; note = "uninstalling $($p["slug"]) through $exe" }
        }
        "POST /launcher/install" {
            if ($script:LauncherRun -and -not $script:LauncherRun.HasExited) { Send-Json $stream 200 @{ ok = $false; error = "a launcher run is already going" }; return }
            if (Get-Game) { Send-Json $stream 200 @{ ok = $false; error = "the game is running; quit it first" }; return }
            if ($p["slug"] -notmatch '^[a-z0-9-]+$') { Send-Json $stream 200 @{ ok = $false; error = "bad slug" }; return }
            $script = Join-Path $PSScriptRoot "launcher.ps1"
            $exe = Get-LauncherExe
            $script:LauncherRun = Start-Process powershell -PassThru -WindowStyle Minimized -ArgumentList @(
                "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$script`"", "-Exe", "`"$exe`"", "-Install", $p["slug"])
            Send-Json $stream 200 @{ ok = $true; note = "installing $($p["slug"]) through $exe" }
        }
        "POST /launcher/update" {
            if ($script:LauncherRun -and -not $script:LauncherRun.HasExited) { Send-Json $stream 200 @{ ok = $false; error = "an update is already running" }; return }
            if (Get-Game) { Send-Json $stream 200 @{ ok = $false; error = "the game is running; quit it first" }; return }
            $script = Join-Path $PSScriptRoot "launcher.ps1"
            if (-not (Test-Path $script)) { Send-Json $stream 404 @{ error = "launcher.ps1 is not beside the agent (remote.mjs deploy-agent)" }; return }
            $exe = Get-LauncherExe
            $script:LauncherRun = Start-Process powershell -PassThru -WindowStyle Minimized -ArgumentList @(
                "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "`"$script`"", "-Exe", "`"$exe`"")
            Send-Json $stream 200 @{ ok = $true; note = "updating through $exe (pid $($script:LauncherRun.Id)); poll GET /launcher" }
        }
        "GET /objects" {
            if (-not (Get-Game)) { Send-Json $stream 409 @{ error = "the game is not running" }; return }
            Send-Response $stream 200 ($Utf8.GetBytes((Get-Objects ([string]$p["group"])))) "text/tab-separated-values"
        }
        "POST /teleport" {
            $invariant = [System.Globalization.CultureInfo]::InvariantCulture
            Send-Json $stream 200 (Move-Player ([int]$p["player"]) ([single]::Parse($p["x"], $invariant)) `
                ([single]::Parse($p["y"], $invariant)) ([single]::Parse($p["z"], $invariant)))
        }
        "POST /launcher/quit" {
            $running = @(Get-Process mjolnir-launcher -ErrorAction SilentlyContinue)
            $running | Stop-Process -Force
            Send-Json $stream 200 @{ ok = $true; note = "closed $($running.Count) launcher process(es)" }
        }
        default { Send-Json $stream 404 @{ error = "unknown endpoint" } }
    }
}

# --- Serve -------------------------------------------------------------------

$addresses = @()
try {
    $addresses = @([System.Net.Dns]::GetHostAddresses([System.Net.Dns]::GetHostName()) |
        Where-Object { $_.AddressFamily -eq "InterNetwork" -and -not $_.ToString().StartsWith("169.254.") } |
        ForEach-Object { $_.ToString() })
} catch { }
$listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Any, $Port)
for ($try = 0; ; $try++) {
    # A restarted agent starts while the old one is still answering.
    try { $listener.Start(); break } catch { if ($try -ge 20) { throw }; Start-Sleep -Milliseconds 500 }
}
$Restart = $false
Write-Host ""
Write-Host "MJOLNIR agent $AgentVersion on port $Port" -ForegroundColor Cyan
Write-Host "  game:    $GameDir"
Write-Host "  address: $($addresses -join ', ')"
Write-Host "  token:   $Token" -ForegroundColor Yellow
Write-Host "Give the address and token to the development PC. Close this window to stop." -ForegroundColor Cyan
Write-Host ""

while ($true) {
    $client = $listener.AcceptTcpClient()
    $remote = $client.Client.RemoteEndPoint
    $stream = $client.GetStream()
    $stream.ReadTimeout = 15000
    $line = "$((Get-Date).ToString('HH:mm:ss')) $($remote.Address)"
    try {
        if (-not (Test-Private $remote.Address)) {
            Send-Json $stream 403 @{ error = "private networks only" }
            $line += " refused (not a private address)"
        } else {
            $request = Read-Request $stream
            if (-not $request) { $line += " (empty)" }
            elseif ($request.headers["x-mjolnir-token"] -ne $Token) {
                Send-Json $stream 401 @{ error = "bad or missing token" }
                $line += " $($request.method) $($request.path) refused (token)"
            } else {
                $line += " $($request.method) $($request.path)"
                try { Handle $request $stream }
                catch { Send-Json $stream 500 @{ error = "$_" }; $line += " failed: $_" }
            }
        }
    } catch {
        $line += " dropped: $_"
    } finally {
        $client.Close()
    }
    Write-Host $line
    if ($Restart) { $listener.Stop(); Write-Host "restarting"; break }
}
