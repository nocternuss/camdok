# The tests of the sound that need speakers and an app that plays: calar.ps1.
param([Parameter(Mandatory)][string]$Test)
$calar = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$PSScriptRoot\calar.ps1"
Start-Sleep 6
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Camdok" | Out-Null
$hata = 0
foreach ($d in @('an_app_is_boosted', 'powershell'), @('an_app_is_boosted', '*'), @('an_apps_own_volume', 'powershell'), @('raised_speakers', '')) {
    $env:BOOST_SOURCE = $d[1]
    & (Resolve-Path $Test) --ignored --nocapture --test-threads=1 $d[0]
    if ($LASTEXITCODE) { $hata = 1 }
}
Stop-Process -Id $calar.Id -ErrorAction SilentlyContinue
exit $hata
