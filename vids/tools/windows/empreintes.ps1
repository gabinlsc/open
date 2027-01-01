# Écrit releases.json (lu par le site) et SHA256SUMS.txt pour les fichiers d'un dossier.
param([Parameter(Mandatory)][string]$Dossier, [Parameter(Mandatory)][string]$Etiquette)
$ErrorActionPreference = "Stop"
$libelles = @{ ".exe" = "Installeur Windows (NSIS)"; ".msi" = "Installeur Windows (MSI)"; ".zip" = "Version portable (zip)" }
$fichiers = Get-ChildItem $Dossier -File | Where-Object { $libelles[$_.Extension] } | ForEach-Object {
  [ordered]@{ label = $libelles[$_.Extension]; name = $_.Name; size = $_.Length; sha256 = (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower() }
}
@{ version = $Etiquette -replace "^vids-v", ""; files = @($fichiers) } | ConvertTo-Json -Depth 4 | Set-Content "$Dossier/releases.json" -Encoding utf8
($fichiers | ForEach-Object { "$($_.sha256)  $($_.name)" }) | Set-Content "$Dossier/SHA256SUMS.txt" -Encoding utf8
