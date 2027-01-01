# Passe le paquet du Store au kit de certification de Microsoft, le même genre de contrôle qu'à l'envoi.
param([Parameter(Mandatory)][string]$Dossier)
$ErrorActionPreference = "Stop"
$kit = "${env:ProgramFiles(x86)}\Windows Kits\10\App Certification Kit\appcert.exe"
if (-not (Test-Path $kit)) { throw "Kit de certification introuvable." }
$msix = (Get-ChildItem $Dossier -Filter *.msix | Select-Object -First 1).FullName
$rapport = Join-Path (Resolve-Path $Dossier).Path "certification.xml"
& $kit reset | Out-Host
& $kit test -appxpackagepath $msix -reportoutputpath $rapport | Out-Host
if (-not (Test-Path $rapport)) { throw "Pas de rapport : le contrôle n'a pas eu lieu." }
$xml = [xml](Get-Content $rapport -Raw)
foreach ($t in $xml.SelectNodes("//TEST")) {
  $resultat = $t.RESULT.InnerText.Trim()
  Write-Host "$resultat : $($t.NAME)$(if ($t.OPTIONAL -eq 'TRUE') { ' (facultatif)' })"
  if ($resultat -ne "PASS") { foreach ($m in $t.SelectNodes("MESSAGES/MESSAGE")) { Write-Host "    $($m.TEXT)" } }
}
$bilan = $xml.REPORT.OVERALL_RESULT
Write-Host "Bilan : $bilan"
if ($bilan -eq "FAIL") { exit 1 }
