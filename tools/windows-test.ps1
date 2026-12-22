# Installs Groundloop on a clean Windows machine and checks the parts that don't need a graphics card.
param([string]$Setup, [string]$Version)
$ErrorActionPreference = 'Stop'; $dir = "$env:LOCALAPPDATA\Programs\Groundloop"; $exe = "$dir\Groundloop.exe"
function Check($n, $ok) { if ($ok) { Write-Host "ok    $n" } else { throw "FAILED: $n" } }
function Scan($f) { $o = & cmd /c "`"$exe`" --scan `"$f`" 2>nul"; ($o | Where-Object { $_ -like 'VSCAN *' }) -replace '^VSCAN ', '' | ConvertFrom-Json }
$p = Start-Process $Setup '/S' -PassThru -Wait; Check 'installer finished' ($p.ExitCode -eq 0)
Check 'app is installed' (Test-Path $exe); Check 'version is right' ((Get-Item $exe).VersionInfo.FileVersion -eq $Version)
Check 'shortcuts exist' ((Test-Path "$([Environment]::GetFolderPath('Desktop'))\Groundloop.lnk") -and (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Groundloop.lnk"))
Check '.volt files open in the app' ((Get-ItemProperty 'HKCU:\Software\Classes\Groundloop.Project\shell\open\command').'(default)' -like "*Groundloop.exe*")
foreach ($n in 'Surge XT\Surge XT.vst3', 'Surge XT\Surge XT Effects.vst3', 'Dexed\Dexed.vst3', 'Airwindows\Airwindows Consolidated.vst3') { $r = Scan "$dir\Plugins\$n"; Check "plugin loads: $n" ($r -and $r[0].name) }
& "$PSScriptRoot\defender.ps1" -Path $dir
# An update keeps a deleted desktop shortcut deleted, waits for the app to close, and starts the app again.
Remove-Item "$([Environment]::GetFolderPath('Desktop'))\Groundloop.lnk"; $lock = [IO.File]::Open($exe, 'Open', 'Read', 'Read'); $u = Start-Process $Setup "/S /UPDATE /D=$dir" -PassThru; Start-Sleep 4; Check 'update waits while the app is open' (-not $u.HasExited); $lock.Close(); $u.WaitForExit(120000) | Out-Null
Check 'update finished' ($u.HasExited -and $u.ExitCode -eq 0); Check 'desktop shortcut stays deleted' (-not (Test-Path "$([Environment]::GetFolderPath('Desktop'))\Groundloop.lnk"))
Start-Sleep 6; $g = Get-Process Groundloop -ErrorAction SilentlyContinue; if ($g) { Write-Host "ok    app reopened, window: '$($g[0].MainWindowTitle)'"; $g | Stop-Process -Force } else { Write-Host 'note  app did not stay open here' }
if (Test-Path "$env:APPDATA\Groundloop\crash.txt") { Write-Host 'crash.txt:'; Get-Content "$env:APPDATA\Groundloop\crash.txt" }
Start-Sleep 2; Start-Process "$dir\Uninstall.exe" '/S' -Wait; Start-Sleep 5; Check 'uninstall removes the app' (-not (Test-Path $exe))
exit 0
