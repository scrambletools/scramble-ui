# Checks examples/pinch.rs with the messages Windows sends for a trackpad: pinch.ps1 pinch.exe
param([Parameter(Mandatory)] [string] $App)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Win -Name Api -ReferencedAssemblies System.Drawing -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(IntPtr kind, string title);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern bool GetCursorPos(out System.Drawing.Point at);
[DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(System.Drawing.Point at);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr first, IntPtr second);
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref System.Drawing.Point at);
'@
$said = New-TemporaryFile
$failed = New-TemporaryFile
$process = Start-Process $App -PassThru -NoNewWindow -RedirectStandardOutput $said -RedirectStandardError $failed
function Wheel($delta, $keys) {
    [Win.Api]::PostMessageW($window, 0x20A, [IntPtr] (($delta -shl 16) -bor $keys), $on) | Out-Null
    Start-Sleep -Milliseconds 30
}
try {
    foreach ($try in 1..80) {
        $window = [Win.Api]::FindWindowW([IntPtr]::Zero, 'Pinch')
        if ($window -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 250
    }
    Start-Sleep 5
    [Win.Api]::SetWindowPos($window, [IntPtr] (-1), 100, 100, 0, 0, 0x41) | Out-Null
    Start-Sleep 1
    $point = [System.Drawing.Point]::new(150, 150)
    [Win.Api]::ClientToScreen($window, [ref] $point) | Out-Null
    foreach ($by in 0..3) {
        [Win.Api]::SetCursorPos($point.X + $by, $point.Y) | Out-Null
        Start-Sleep -Milliseconds 100
    }
    $cursor = [System.Drawing.Point]::Empty
    [Win.Api]::GetCursorPos([ref] $cursor) | Out-Null
    "window $window, cursor at $cursor over $([Win.Api]::WindowFromPoint($cursor))"
    $on = [IntPtr] (($point.Y -shl 16) -bor $point.X)
    foreach ($step in 1..4) { Wheel 20 8 }
    Start-Sleep 1
    foreach ($step in 1..4) { Wheel -20 8 }
    Start-Sleep 1
    Wheel 120 0
    Start-Sleep 1
    "running: $(-not $process.HasExited)"
} finally { if (-not $process.HasExited) { Stop-Process $process } }
Start-Sleep 1
Get-Content $failed
$heard = (Get-Content $said) -join ', '
$heard
if ($heard -ne 'size 1.95 turned 0, size 1.00 turned 0, lines 1') { throw 'FAILED' }
