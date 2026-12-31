# Checks examples/pinch.rs with the messages Windows sends for a trackpad: pinch.ps1 pinch.exe
param([Parameter(Mandatory)] [string] $App)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Win -Name Api -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr first, IntPtr second);
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref System.Drawing.Point at);
'@ -ReferencedAssemblies System.Drawing
$said = New-TemporaryFile
$process = Start-Process $App -PassThru -RedirectStandardOutput $said
function At($x, $y) { [IntPtr] (($y -shl 16) -bor $x) }
function Wheel($delta, $keys) {
    [Win.Api]::PostMessageW($window, 0x20A, [IntPtr] (($delta -shl 16) -bor $keys), $on) | Out-Null
    Start-Sleep -Milliseconds 30
}
try {
    foreach ($try in 1..60) {
        $process.Refresh()
        $window = $process.MainWindowHandle
        if ($window -ne 0) { break }
        Start-Sleep -Milliseconds 250
    }
    Start-Sleep 2
    [Win.Api]::PostMessageW($window, 0x200, 0, (At 150 150)) | Out-Null
    $point = [System.Drawing.Point]::new(150, 150)
    [Win.Api]::ClientToScreen($window, [ref] $point) | Out-Null
    $on = At $point.X $point.Y
    foreach ($step in 1..4) { Wheel 20 8 }
    Start-Sleep 1
    foreach ($step in 1..4) { Wheel -20 8 }
    Start-Sleep 1
    Wheel 120 0
    Start-Sleep 1
} finally { Stop-Process $process }
$heard = (Get-Content $said) -join ', '
$heard
if ($heard -ne 'size 1.95 turned 0, size 1.00 turned 0, lines 1') { throw 'FAILED' }
