# Checks what a Windows screen reader hears from examples/spoken.rs: spoken.ps1 spoken.exe
param([Parameter(Mandatory)] [string] $App)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$ui = [System.Windows.Automation.AutomationElement]
$types = [System.Windows.Automation.ControlType]
$process = Start-Process $App -PassThru

function Things {
    $mine = [System.Windows.Automation.PropertyCondition]::new($ui::ProcessIdProperty, $process.Id)
    $window = $ui::RootElement.FindFirst('Children', $mine)
    if ($window) { $window.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) }
}
function Show {
    foreach ($thing in Things) {
        $at = $thing.Current.BoundingRectangle
        '{0,-24} {1,-24} {2} enabled {3}' -f $thing.Current.ControlType.ProgrammaticName, $thing.Current.Name, $at, $thing.Current.IsEnabled
    }
}
function Wait-For($what, [scriptblock] $check) {
    foreach ($try in 1..60) {
        $found = & $check
        if ($found) { return $found }
        Start-Sleep -Milliseconds 250
    }
    Show | Out-Host
    throw "FAILED: $what"
}
function Find($type, $name) {
    Things | Where-Object { $_.Current.ControlType -eq $type -and $_.Current.Name -eq $name } | Select-Object -First 1
}
function Has($type, $name) { Wait-For "$($type.ProgrammaticName) $name" { Find $type $name } }
function Press($thing) {
    $pattern = $null
    if ($thing.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref] $pattern)) { $pattern.Invoke() }
    elseif ($thing.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref] $pattern)) { $pattern.Toggle() }
    else { throw "FAILED: $($thing.Current.Name) cannot be pressed" }
}
function Is-On($thing) {
    $thing.GetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern).Current.ToggleState -eq 'On'
}

try {
    Has $types::Button 'Add one' | Out-Null
    Show
    if ((Has $types::Button 'Remove one').Current.IsEnabled) { throw 'FAILED: Remove one is on' }
    Press (Has $types::Button 'Add one')
    Has $types::Text 'Pressed 1 times' | Out-Null
    Press (Has $types::CheckBox 'Wi-Fi')
    Wait-For 'Wi-Fi is on' { Is-On (Find $types::CheckBox 'Wi-Fi') } | Out-Null
    Has $types::Slider 'Volume' | Out-Null
    Press (Has $types::Button 'Row 30')
    Wait-For 'Row 30 is chosen' {
        $row = Things | Where-Object { $_.Current.Name -eq 'Row 30' } | Select-Object -First 1
        $pattern = $null
        $row -and $row.TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref] $pattern) -and (Is-On $row)
    } | Out-Null
    Press (Has $types::Button 'Ask')
    Has $types::Button 'Cancel' | Out-Null
    if (Find $types::Button 'Add one') { throw 'FAILED: the dialog does not cover the rest' }
    Press (Has $types::Button 'Cancel')
    Has $types::Button 'Add one' | Out-Null
    'ok'
} finally {
    Stop-Process $process
}
