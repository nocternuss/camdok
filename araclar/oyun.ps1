# Only the part of cam.ps1 with the notch over a game, to run beside the rest.
param([string]$Program = 'camdok', [string]$Cikti = 'ekran')
& "$PSScriptRoot/cam.ps1" -Program $Program -Cikti $Cikti -Oyun
