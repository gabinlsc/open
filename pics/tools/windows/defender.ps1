# Passe des fichiers à Microsoft Defender, réglé au plus sévère, et échoue s'il trouve quoi que ce soit.
# Un fichier témoin (EICAR, le test standard et inoffensif des antivirus) prouve que l'analyse marche vraiment.
param([Parameter(Mandatory)][string]$Dossier)
$ErrorActionPreference = "Continue"
$mp = "$env:ProgramFiles\Windows Defender\MpCmdRun.exe"

function Attendre {
  for ($i = 0; $i -lt 40; $i++) {
    try { Get-MpComputerStatus -ErrorAction Stop | Out-Null; return } catch { Start-Service WinDefend -ErrorAction SilentlyContinue; Start-Sleep 3 }
  }
  throw "Microsoft Defender ne démarre pas."
}
# Le service redémarre parfois tout seul au milieu des réglages : on les reprend alors depuis le début.
for ($essai = 1; ; $essai++) {
  try {
    Attendre
    foreach ($p in (Get-MpPreference -ErrorAction Stop).ExclusionPath) { Remove-MpPreference -ExclusionPath $p -ErrorAction Stop }
    Set-MpPreference -DisableArchiveScanning $false -MAPSReporting Advanced -SubmitSamplesConsent SendSafeSamples -DisableBlockAtFirstSeen $false -ErrorAction Stop; Attendre
    Set-MpPreference -CloudBlockLevel HighPlus -CloudExtendedTimeout 50 -PUAProtection Enabled -ErrorAction Stop; Attendre
    break
  } catch {
    if ($essai -ge 6) { throw }
    Write-Host "Defender pas encore prêt : $_"; Start-Sleep 10
  }
}
& $mp -SignatureUpdate | Select-Object -Last 1; Attendre
Get-MpComputerStatus | Format-List AntivirusSignatureVersion, AMEngineVersion, AMRunningMode

# 0 : rien trouvé ; 2 : menace. Tout autre code veut dire que l'analyse n'a pas eu lieu.
function Analyser([string]$f) {
  for ($i = 0; $i -lt 5; $i++) {
    $o = & $mp -Scan -ScanType 3 -File $f -DisableRemediation; $c = $LASTEXITCODE
    if ($c -eq 0 -or ($o -match "found [1-9]\d* threat")) { break }
    Start-Sleep 5; Attendre
  }
  [pscustomobject]@{ Code = $c; Menace = (($o | Select-String "^\s*Threat\s+:") -join " ").Trim(); Sortie = $o -join "`n" }
}

$temoin = Join-Path ([IO.Path]::GetTempPath()) "temoin.txt"
[IO.File]::WriteAllText($temoin, 'X5O!P%@AP[4\PZX54(P^)7CC)7}$' + 'EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*')
$r = Analyser $temoin
if ($r.Code -ne 2 -and -not (Get-MpThreatDetection)) { Write-Host $r.Sortie; throw "Le fichier témoin n'a pas été repéré : l'analyse ne prouve rien." }
Write-Host "Témoin repéré : l'analyse fonctionne."

$mauvais = 0
$fichiers = @(Get-ChildItem $Dossier -Recurse -File -Include *.exe, *.msi, *.zip, *.dll, *.msix)
if (-not $fichiers) { throw "Rien à analyser dans $Dossier." }
foreach ($f in $fichiers) {
  # Comme un fichier téléchargé : Defender est plus méfiant avec ceux-là.
  Set-Content -Path $f.FullName -Stream Zone.Identifier -Value "[ZoneTransfer]`nZoneId=3"
  $r = Analyser $f.FullName
  if ($r.Code -eq 0) { Write-Host "Rien à signaler : $($f.Name)" } else { $mauvais++; Write-Host "::error::$($f.Name) : $($r.Menace) (code $($r.Code))`n$($r.Sortie)" }
  Unblock-File $f.FullName
}
if ($mauvais) { exit 1 }
Write-Host "$($fichiers.Count) fichiers analysés, aucune menace."
