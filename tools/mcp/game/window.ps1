<#
.SYNOPSIS
    Move and size Campaign Evolved and/or MCC onto the secondary monitor without stealing focus.

.DESCRIPTION
    Per-monitor DPI aware. Picks the widest non-primary monitor by default
    (`-Screen secondary`) so game windows stay off the user's primary display,
    and uses SWP_NOACTIVATE | SWP_NOZORDER so keyboard focus and cursor stay
    untouched. For Campaign Evolved, locates the UnrealWindow class owned by
    the game PID so an open UE4SS console window is never moved by mistake.
#>
param(
    [ValidateSet("game", "mcc", "both")]
    [string]$Target = "game",
    [ValidateSet("secondary", "primary")]
    [string]$Screen = "secondary",
    [ValidateSet("right", "left", "center", "full")]
    [string]$Slot = "right",
    [int]$ClientWidth = 1906,
    [int]$ClientHeight = 1072,
    [int]$Top = 300,
    [int]$ProcessId = 0
)

$ErrorActionPreference = "Stop"

Add-Type @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class MjolnirWinPos {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct MONITORINFOEX {
        public int cbSize;
        public RECT rcMonitor;
        public RECT rcWork;
        public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)]
        public string szDevice;
    }

    public delegate bool MonitorEnumProc(IntPtr hMon, IntPtr hdc, ref RECT rc, IntPtr data);
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")] public static extern bool EnumDisplayMonitors(IntPtr hdc, IntPtr clip, MonitorEnumProc proc, IntPtr data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern bool GetMonitorInfoW(IntPtr hMon, ref MONITORINFOEX mi);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr v);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr insertAfter, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int cmd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc proc, IntPtr lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hWnd, StringBuilder cls, int max);

    public static List<MONITORINFOEX> Monitors() {
        var list = new List<MONITORINFOEX>();
        EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, (IntPtr h, IntPtr dc, ref RECT r, IntPtr d) => {
            var mi = new MONITORINFOEX();
            mi.cbSize = Marshal.SizeOf(mi);
            if (GetMonitorInfoW(h, ref mi)) list.Add(mi);
            return true;
        }, IntPtr.Zero);
        return list;
    }

    public static IntPtr FindRenderWindow(uint pid, string wantClass) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hWnd, lParam) => {
            uint owner;
            GetWindowThreadProcessId(hWnd, out owner);
            if (owner != pid) return true;
            if (!IsWindowVisible(hWnd)) return true;
            var sb = new StringBuilder(256);
            GetClassNameW(hWnd, sb, 256);
            if (!string.IsNullOrEmpty(wantClass) && sb.ToString() != wantClass) return true;
            found = hWnd;
            return false;
        }, IntPtr.Zero);
        return found;
    }
}
'@

try {
    if ([MjolnirWinPos]::SetThreadDpiAwarenessContext([IntPtr](-4)) -eq [IntPtr]::Zero) {
        [MjolnirWinPos]::SetProcessDPIAware() | Out-Null
    }
} catch {
    try { [MjolnirWinPos]::SetProcessDPIAware() | Out-Null } catch {}
}

$monitors = [MjolnirWinPos]::Monitors()
$mon = if ($Screen -eq "primary") {
    $monitors | Where-Object { ($_.dwFlags -band 1) -ne 0 } | Select-Object -First 1
} else {
    $monitors | Where-Object { ($_.dwFlags -band 1) -eq 0 } |
        Sort-Object { $_.rcWork.Right - $_.rcWork.Left } -Descending |
        Select-Object -First 1
}
if (-not $mon) {
    ConvertTo-Json -Compress @{ ok = $false; error = "no $Screen monitor found" }
    exit 1
}

$wkL = $mon.rcWork.Left
$wkT = $mon.rcWork.Top
$wkW = $mon.rcWork.Right - $mon.rcWork.Left
$wkH = $mon.rcWork.Bottom - $mon.rcWork.Top
$half = [int]($wkW / 2)

function Resolve-Origin([string]$slotName, [int]$cw, [int]$ch) {
    switch ($slotName) {
        "left"   { return @{ x = $wkL; y = $wkT + $Top; w = $cw; h = $ch } }
        "right"  { return @{ x = $wkL + $half; y = $wkT + $Top; w = $cw; h = $ch } }
        "center" { return @{ x = $wkL + [int][math]::Max(0, ($wkW - $cw) / 2); y = $wkT + [int][math]::Max(0, ($wkH - $ch) / 2); w = $cw; h = $ch } }
        "full"   { return @{ x = $wkL; y = $wkT; w = $wkW; h = $wkH } }
    }
}

$entries = switch ($Target) {
    "game" { @(@{ name = "HaloCampaignEvolved"; cls = "UnrealWindow"; slot = $Slot; pid = $ProcessId }) }
    "mcc"  { @(@{ name = "MCC-Win64-Shipping";  cls = "UnrealWindow"; slot = $(if ($PSBoundParameters.ContainsKey("Slot")) { $Slot } else { "left" }); pid = 0 }) }
    "both" { @(
        @{ name = "MCC-Win64-Shipping";  cls = "UnrealWindow"; slot = "left";  pid = 0 },
        @{ name = "HaloCampaignEvolved"; cls = "UnrealWindow"; slot = "right"; pid = $ProcessId }
    ) }
}

$SWP_NOZORDER   = 0x0004
$SWP_NOACTIVATE = 0x0010
$SW_SHOWNOACTIVATE = 4

$placed = @()
foreach ($e in $entries) {
    $proc = if ($e.pid -gt 0) {
        Get-Process -Id $e.pid -ErrorAction SilentlyContinue
    } else {
        Get-Process -Name $e.name -ErrorAction SilentlyContinue | Select-Object -First 1
    }
    if (-not $proc) {
        $placed += @{ process = $e.name; ok = $false; error = "not running" }
        continue
    }
    $hwnd = [MjolnirWinPos]::FindRenderWindow([uint32]$proc.Id, $e.cls)
    if ($hwnd -eq [IntPtr]::Zero) { $hwnd = [MjolnirWinPos]::FindRenderWindow([uint32]$proc.Id, "") }
    if ($hwnd -eq [IntPtr]::Zero) { $hwnd = $proc.MainWindowHandle }
    if ($hwnd -eq [IntPtr]::Zero) {
        $placed += @{ process = $e.name; pid = $proc.Id; ok = $false; error = "no visible window yet" }
        continue
    }

    if ([MjolnirWinPos]::IsIconic($hwnd)) {
        [MjolnirWinPos]::ShowWindow($hwnd, $SW_SHOWNOACTIVATE) | Out-Null
    }
    $wr = New-Object MjolnirWinPos+RECT
    $cr = New-Object MjolnirWinPos+RECT
    [MjolnirWinPos]::GetWindowRect($hwnd, [ref]$wr) | Out-Null
    [MjolnirWinPos]::GetClientRect($hwnd, [ref]$cr) | Out-Null
    $bw = ($wr.Right - $wr.Left) - ($cr.Right - $cr.Left)
    $bh = ($wr.Bottom - $wr.Top) - ($cr.Bottom - $cr.Top)

    $geom = Resolve-Origin $e.slot $ClientWidth $ClientHeight
    $targetW = [math]::Min($geom.w, $wkW)
    $targetH = [math]::Min($geom.h, $wkH)
    $x = $geom.x
    $y = [math]::Min($geom.y, $wkT + [math]::Max(0, $wkH - ($targetH + $bh)))

    # First move onto the target monitor so per-monitor DPI scaling settles, then size cleanly.
    [MjolnirWinPos]::SetWindowPos($hwnd, [IntPtr]::Zero, $x, $y, $targetW + $bw, $targetH + $bh, $SWP_NOZORDER -bor $SWP_NOACTIVATE) | Out-Null
    Start-Sleep -Milliseconds 250
    [MjolnirWinPos]::GetWindowRect($hwnd, [ref]$wr) | Out-Null
    [MjolnirWinPos]::GetClientRect($hwnd, [ref]$cr) | Out-Null
    $bw2 = ($wr.Right - $wr.Left) - ($cr.Right - $cr.Left)
    $bh2 = ($wr.Bottom - $wr.Top) - ($cr.Bottom - $cr.Top)
    if (($cr.Right - $cr.Left) -ne $targetW -or ($cr.Bottom - $cr.Top) -ne $targetH) {
        [MjolnirWinPos]::SetWindowPos($hwnd, [IntPtr]::Zero, $x, $y, $targetW + $bw2, $targetH + $bh2, $SWP_NOZORDER -bor $SWP_NOACTIVATE) | Out-Null
        Start-Sleep -Milliseconds 150
        [MjolnirWinPos]::GetClientRect($hwnd, [ref]$cr) | Out-Null
    }

    $placed += @{
        process      = $e.name
        pid          = $proc.Id
        ok           = $true
        monitor      = $mon.szDevice
        x            = $x
        y            = $y
        clientWidth  = ($cr.Right - $cr.Left)
        clientHeight = ($cr.Bottom - $cr.Top)
    }
}

$anyOk = ($placed | Where-Object { $_.ok }).Count -gt 0
ConvertTo-Json -Compress -Depth 4 @{
    ok      = $anyOk
    monitor = $mon.szDevice
    workArea = @{ left = $wkL; top = $wkT; width = $wkW; height = $wkH }
    windows = $placed
}
if (-not $anyOk) { exit 1 }
