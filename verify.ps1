# Live test. Run from an administrator terminal; writes verify.txt.
$exe=Join-Path $PSScriptRoot 'target\release\hp-control.exe'
$log=Join-Path $PSScriptRoot 'verify.txt'
function Invoke-Tool { "> hp-control $args" ; & $exe @args 2>&1 | ForEach-Object {"$_"}; "exit=$LASTEXITCODE" }
& {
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
} *>&1 | Set-Content $log -Encoding utf8
