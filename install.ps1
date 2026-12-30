# Installs HorsePower so it opens with admin rights and no prompt. Run elevated:
#   powershell -NoProfile -File .\install.ps1 -Hash <SHA-256 of horsepower.exe>
# It takes the horsepower.exe next to this script, or else the one just built.
# The exe goes under Program Files: a task that runs elevated must not point at a
# file that ordinary programs can overwrite. This folder is writable by ordinary
# programs, so nothing is logged into it: results go to the console.
#Requires -PSEdition Desktop
param([string]$Hash, [switch]$Uninstall)
$ErrorActionPreference = 'Stop'
# Asked of Windows, not read from environment variables the user can set. Module
# cmdlets load from these two folders only, so set this before using any.
$system = [Environment]::SystemDirectory
$programFiles = [Environment]::GetFolderPath('ProgramFiles')
$env:PSModulePath = "$system\WindowsPowerShell\v1.0\Modules;$programFiles\WindowsPowerShell\Modules"
$dir = "$programFiles\HorsePower"
$exe = "$dir\horsepower.exe"
$new = "$dir\horsepower.new"
$programs = [Environment]::GetFolderPath('Programs')
$lnk = "$programs\HorsePower.lnk"
$tasks = 'HorsePower', 'HorsePower Background'

# Ends the window and the background process, so the exe can be replaced or removed.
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
    # An install from before the background task has only the first one.
    Get-ScheduledTask -TaskName $tasks -ErrorAction SilentlyContinue |
        Unregister-ScheduledTask -Confirm:$false
    Remove-Item $lnk, "$dir\horsepower*", $dir -ErrorAction SilentlyContinue
    if (Test-Path $dir) { throw "Could not remove $dir. Run this again." }
    'Uninstalled.'
    return
}
if (-not $Hash) { throw 'Pass -Hash with the SHA-256 of horsepower.exe.' }
$source = "$PSScriptRoot\horsepower.exe", "$PSScriptRoot\target\release\horsepower.exe" |
    Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not $source) { throw 'There is no horsepower.exe next to this script or in target\release.' }
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item -LiteralPath $source $new -Force
# Check the protected copy, not the source, against the hash the caller passed.
if ((Get-FileHash $new -Algorithm SHA256).Hash -ne $Hash) {
    Remove-Item $new
    throw 'horsepower.exe does not match the hash. Nothing was installed.'
}
Stop-HorsePower
Move-Item $new $exe -Force

# "Start with Windows" in the app turns the background task off; an update leaves it off.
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
    Action    = New-ScheduledTaskAction -Execute $exe -WorkingDirectory $dir
    Principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
    # Started again while open, it brings that window to the front and exits.
    Settings  = New-ScheduledTaskSettingsSet @settings -MultipleInstances Parallel
}
Register-ScheduledTask @task -Force | Out-Null
# The same exe without a window: the tray icon and automatic profiles.
$task.TaskName = 'HorsePower Background'
$task.Action = New-ScheduledTaskAction -Execute $exe -Argument '--background' -WorkingDirectory $dir
$task.Trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$task.Settings = New-ScheduledTaskSettingsSet @settings -MultipleInstances IgnoreNew -Disable:$off
Register-ScheduledTask @task -Force | Out-Null
if (-not $off) { Start-ScheduledTask -TaskName $task.TaskName }

$s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
$s.TargetPath = "$system\conhost.exe"
$s.Arguments = "--headless $system\schtasks.exe /run /tn HorsePower"
$s.IconLocation = "$exe,0"
$s.Save()

# Replaces the earlier script-menu shortcut.
Remove-Item "$programs\HP Performance.lnk" -ErrorAction SilentlyContinue
"Installed $exe for $user"
'Open HorsePower from the Start menu. The first time, it checks that this PC is compatible.'
