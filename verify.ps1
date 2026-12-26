# Live test. Run from an administrator terminal:
#   powershell -NoProfile -File .\verify.ps1
# It runs target\release\hp-control.exe, a file ordinary programs can replace.
# Results go to the console: an elevated script writes nothing into this folder.
$ErrorActionPreference='Continue'
$env:PSModulePath="$([Environment]::SystemDirectory)\WindowsPowerShell\v1.0\Modules"
$exe="$PSScriptRoot\target\release\hp-control.exe"
function Invoke-Tool { "> hp-control $args" ; & $exe @args 2>&1 | ForEach-Object {"$_"}; "exit=$LASTEXITCODE" }
Invoke-Tool list
$before=Invoke-Tool status
$before
$found=$before | Select-String '^BIOS profile: (.+) \(\d+\)$'
if(!$found){'No original profile read; nothing changed.'; return}
$original=$found.Matches[0].Groups[1].Value
$test= if($original -eq 'Performance'){'Power Saver'}else{'Performance'}
try {
  Invoke-Tool set $test
  Start-Sleep 10
  Invoke-Tool status
} finally {
  Invoke-Tool set $original
  Start-Sleep 10
  Invoke-Tool status
}
