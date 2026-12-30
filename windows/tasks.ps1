# Registers or removes the elevated HorsePower tasks. Called by HorsePowerSetup.exe.
param(
    [Parameter(Mandatory = $true)][string]$Dir,
    [switch]$Uninstall
)
$ErrorActionPreference = 'Stop'
$exe = Join-Path $Dir 'horsepower.exe'
$tasks = 'HorsePower', 'HorsePower Background'

function Stop-HorsePower {
    $tasks | ForEach-Object { Stop-ScheduledTask -TaskName $_ -ErrorAction SilentlyContinue }
    $running = Get-Process horsepower -ErrorAction SilentlyContinue | Where-Object Path -eq $exe
    if ($running) {
        $running | Stop-Process -Force
        $running | Wait-Process -Timeout 15
    }
    Start-Sleep 1
}

if ($Uninstall) {
    Stop-HorsePower
    if (Test-Path -LiteralPath $exe) {
        & $exe --restore
    }
    Get-ScheduledTask -TaskName $tasks -ErrorAction SilentlyContinue |
        Unregister-ScheduledTask -Confirm:$false
    return
}

if (-not (Test-Path -LiteralPath $exe)) {
    throw "horsepower.exe is missing from $Dir"
}

$background = Get-ScheduledTask -TaskName 'HorsePower Background' -ErrorAction SilentlyContinue
$off = [bool]$background -and -not $background.Settings.Enabled
$user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
$settings = @{
    AllowStartIfOnBatteries    = $true
    DontStopIfGoingOnBatteries = $true
    ExecutionTimeLimit         = [TimeSpan]::Zero
}
$task = @{
    TaskName  = 'HorsePower'
    Action    = New-ScheduledTaskAction -Execute $exe -WorkingDirectory $Dir
    Principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
    Settings  = New-ScheduledTaskSettingsSet @settings -MultipleInstances Parallel
}
Register-ScheduledTask @task -Force | Out-Null
$task.TaskName = 'HorsePower Background'
$task.Action = New-ScheduledTaskAction -Execute $exe -Argument '--background' -WorkingDirectory $Dir
$task.Trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$task.Settings = New-ScheduledTaskSettingsSet @settings -MultipleInstances IgnoreNew -Disable:$off
Register-ScheduledTask @task -Force | Out-Null
if (-not $off) { Start-ScheduledTask -TaskName $task.TaskName }
