# The browsers of dugme.ps1, on a runner of their own.
param([string]$Program, [string]$Cikti)
& "$PSScriptRoot/dugme.ps1" -Program $Program -Cikti $Cikti -Tarayici
