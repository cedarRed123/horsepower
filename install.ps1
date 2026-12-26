# Installs HorsePower so it opens with admin rights and no prompt. Run elevated.
# The exe goes under Program Files: a task that runs elevated must not point at a
# file that ordinary programs can overwrite.
param([string]$Hash, [switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$log = Join-Path $PSScriptRoot 'install.txt'
$dir = Join-Path $env:ProgramFiles 'HorsePower'
$exe = Join-Path $dir 'horsepower.exe'
$programs = [Environment]::GetFolderPath('Programs')
$lnk = Join-Path $programs 'HorsePower.lnk'

try {
    if ($Uninstall) {
        Unregister-ScheduledTask -TaskName HorsePower -Confirm:$false
        Remove-Item $lnk, $exe
        Remove-Item $dir
        'Uninstalled.' | Set-Content $log
        return
    }
    New-Item -ItemType Directory -Force $dir | Out-Null
    Stop-ScheduledTask -TaskName HorsePower -ErrorAction SilentlyContinue
    $running = Get-Process horsepower -ErrorAction SilentlyContinue | Where-Object Path -eq $exe
    if ($running) {
        $running | Stop-Process -Force
        $running | Wait-Process -Timeout 15
    }
    Start-Sleep 1
    Copy-Item (Join-Path $PSScriptRoot 'target\release\horsepower.exe') $exe -Force
    # Check the protected copy, not the source, against the hash taken at build time.
    if ((Get-FileHash $exe -Algorithm SHA256).Hash -ne $Hash) {
        Remove-Item $exe
        throw 'The installed file does not match the build. Nothing was set up.'
    }

    $user = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    $task = @{
        TaskName  = 'HorsePower'
        Action    = New-ScheduledTaskAction -Execute $exe -WorkingDirectory $dir
        Principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
        Settings  = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
    }
    Register-ScheduledTask @task -Force | Out-Null

    $s = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
    $s.TargetPath = "$env:SystemRoot\System32\conhost.exe"
    $s.Arguments = '--headless schtasks.exe /run /tn HorsePower'
    $s.IconLocation = "$exe,0"
    $s.Save()

    # Replaces the earlier script-menu shortcut.
    Remove-Item (Join-Path $programs 'HP Performance.lnk') -ErrorAction SilentlyContinue
    "Installed $exe for $user" | Set-Content $log
} catch {
    "FAILED: $($_.Exception.Message)" | Set-Content $log
}
