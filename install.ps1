# Installs HorsePower so it opens with admin rights and no prompt. Run elevated:
#   powershell -NoProfile -File .\install.ps1 -Hash <SHA-256 printed after the build>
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
    # An install from before the background task has only the first one.
    Get-ScheduledTask -TaskName $tasks -ErrorAction SilentlyContinue |
        Unregister-ScheduledTask -Confirm:$false
    Remove-Item $lnk, $exe
    Remove-Item $dir
    'Uninstalled.'
    return
}
if (-not $Hash) { throw 'Pass -Hash with the SHA-256 printed after the build.' }
New-Item -ItemType Directory -Force $dir | Out-Null
Stop-HorsePower
Copy-Item "$PSScriptRoot\target\release\horsepower.exe" $exe -Force
# Check the protected copy, not the source, against the hash the caller passed.
if ((Get-FileHash $exe -Algorithm SHA256).Hash -ne $Hash) {
    Remove-Item $exe
    throw 'The installed file does not match the hash. Nothing was set up.'
}

$user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
$task = @{
    TaskName  = 'HorsePower'
    Action    = New-ScheduledTaskAction -Execute $exe -WorkingDirectory $dir
    Principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
    Settings  = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
}
Register-ScheduledTask @task -Force | Out-Null
# The same exe without a window, so profiles switch while the app is closed.
$task.TaskName = 'HorsePower Background'
$task.Action = New-ScheduledTaskAction -Execute $exe -Argument '--background' -WorkingDirectory $dir
$task.Trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
Register-ScheduledTask @task -Force | Out-Null
Start-ScheduledTask -TaskName $task.TaskName

$s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
$s.TargetPath = "$system\conhost.exe"
$s.Arguments = "--headless $system\schtasks.exe /run /tn HorsePower"
$s.IconLocation = "$exe,0"
$s.Save()

# Replaces the earlier script-menu shortcut.
Remove-Item "$programs\HP Performance.lnk" -ErrorAction SilentlyContinue
"Installed $exe for $user"
