# Rassemble les installeurs et fabrique la version portable dans un dossier, puis passe le tout à Defender.
param([Parameter(Mandatory)][string]$Sortie)
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory $Sortie, portable/OpenVids -Force | Out-Null
$exe = @("target/release/openvids.exe", "target/release/openvids-app.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
Copy-Item $exe portable/OpenVids/OpenVids.exe
Copy-Item ffmpeg/sortie/bin/*.dll, ffmpeg/sortie/LICENCE-FFmpeg.txt portable/OpenVids
New-Item -ItemType Directory portable/OpenVids/modeles -Force | Out-Null
Copy-Item modeles/*.bin portable/OpenVids/modeles
# Le fichier « portable » range les préférences à côté de l'exécutable (data/).
New-Item -ItemType File portable/OpenVids/portable -Force | Out-Null
Compress-Archive portable/OpenVids -DestinationPath "$Sortie/OpenVids-portable-x64.zip" -Force
Copy-Item target/release/bundle/nsis/*.exe, target/release/bundle/msi/*.msi $Sortie
Get-ChildItem $Sortie | ForEach-Object { Write-Host "$($_.Name) : $([math]::Round($_.Length / 1MB, 1)) Mo" }
# Les programmes tels qu'ils seront une fois installés, en plus des installeurs.
& "$PSScriptRoot/../../../pics/tools/windows/defender.ps1" portable
if ($LASTEXITCODE) { exit $LASTEXITCODE }
& "$PSScriptRoot/../../../pics/tools/windows/defender.ps1" $Sortie
exit $LASTEXITCODE
