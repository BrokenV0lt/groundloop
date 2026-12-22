# Scans a folder with Microsoft Defender's newest definitions. Fails if anything is found, or if the scan can't run.
param([string]$Path)
$ErrorActionPreference = 'Stop'
$mp = Get-ChildItem "$env:ProgramData\Microsoft\Windows Defender\Platform\*\MpCmdRun.exe", "$env:ProgramFiles\Windows Defender\MpCmdRun.exe" -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $mp) { throw 'Microsoft Defender is not on this machine.' }
& $mp.FullName -SignatureUpdate | Out-Host
# Prove the scanner works before trusting a clean result: EICAR is a harmless file every scanner must flag.
$t = New-Item -ItemType Directory -Force "$env:RUNNER_TEMP\eicar"; $e = 'X5O!P%@AP[4\PZX54(P^)7CC)7}$' + 'EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*'
[IO.File]::WriteAllText("$t\eicar.com", $e)
& $mp.FullName -Scan -ScanType 3 -File "$t" -DisableRemediation | Out-Host
if ($LASTEXITCODE -ne 2) { throw "Defender did not flag the test file (exit $LASTEXITCODE), so its result can't be trusted." }
& $mp.FullName -Scan -ScanType 3 -File $Path -DisableRemediation | Out-Host
if ($LASTEXITCODE -ne 0) { throw "Defender reported a problem (exit $LASTEXITCODE)." }
Write-Host 'Microsoft Defender found nothing.'; exit 0
