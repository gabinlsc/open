# Installe OpenPics, s'en sert pour de vrai, puis le désinstalle.
# ⚠ Fait pour une machine jetable (CI) : installe, règle WebView2 par stratégie et prend la souris.
param([Parameter(Mandatory)][ValidateSet("nsis", "msi", "portable", "msix")][string]$Facon, [Parameter(Mandatory)][string]$Dossier)
$ErrorActionPreference = "Stop"
$Dossier = (Resolve-Path $Dossier).Path
$captures = Join-Path $PWD "captures"
New-Item -ItemType Directory $captures -Force | Out-Null
$un = { param($motif) (Get-ChildItem $Dossier -Recurse -File -Filter $motif | Select-Object -First 1).FullName }

function Lancer($programme, $arguments) {
  $p = Start-Process $programme -ArgumentList $arguments -PassThru
  if (-not $p.WaitForExit(120000)) { & "$PSScriptRoot/capture.ps1" "$captures/bloque.png"; $p.Kill($true); throw "Bloqué : $programme $arguments" }
  if ($p.ExitCode) { throw "Échec ($($p.ExitCode)) : $programme $arguments" }
}

# Windows refuse d'installer un paquet sans signature. Le Store signera le vrai ; ici, un certificat jetable suffit.
function InstallerPaquet($msix) {
  Import-Module Appx -UseWindowsPowerShell -WarningAction SilentlyContinue
  $script:id = Get-Content "$PSScriptRoot/../../crates/app/store/identite.json" -Raw -Encoding utf8 | ConvertFrom-Json
  # Les certificats se gèrent depuis Windows PowerShell : ici, ils perdraient leur clé en route.
  $empreinte = powershell -NoProfile -Command "`$ErrorActionPreference = 'Stop'
    `$c = New-SelfSignedCertificate -Type Custom -Subject '$($id.editeur)' -KeyUsage DigitalSignature -CertStoreLocation Cert:\CurrentUser\My -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
    Export-Certificate -Cert `$c -FilePath essai.cer | Out-Null
    Import-Certificate -FilePath essai.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
    `$c.Thumbprint"
  if ($LASTEXITCODE -or -not $empreinte) { throw "Certificat d'essai impossible à créer." }
  $signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" | Select-Object -Last 1
  Copy-Item $msix essai.msix
  & $signtool sign /fd SHA256 /sha1 $empreinte essai.msix | Out-Host
  if ($LASTEXITCODE) { throw "Signature d'essai impossible." }
  Add-AppxPackage (Resolve-Path essai.msix).Path
  $script:paquet = Get-AppxPackage -Name $id.nom
  Write-Host "Paquet installé : $($paquet.PackageFullName)"
}

$debut = Get-Date
switch ($Facon) {
  "nsis" { Lancer (& $un "*-setup.exe") "/S"; $exe = "$env:LOCALAPPDATA\OpenPics\openpics.exe" }
  "msi" { Lancer "msiexec.exe" "/i `"$(& $un "*.msi")`" /qn /norestart"; $exe = "$env:ProgramFiles\OpenPics\openpics.exe" }
  "msix" { InstallerPaquet (& $un "*.msix"); $exe = "$($paquet.InstallLocation)\openpics.exe" }
  "portable" { Expand-Archive (& $un "*.zip") portable; $exe = "$PWD\portable\OpenPics\OpenPics.exe" }
}
if (-not (Test-Path $exe)) { throw "Absent après installation : $exe" }
Write-Host "Installé en $([math]::Round(((Get-Date) - $debut).TotalSeconds, 1)) s"

try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch { Write-Host "Résolution inchangée." }
# Ouvre l'interface au pilotage. La stratégie sert là où la variable d'environnement est ignorée.
$options = "--remote-debugging-port=9222"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $options
$cle = "HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments"
New-Item $cle -Force | Out-Null
New-ItemProperty $cle -Name (Split-Path $exe -Leaf) -Value $options -Force | Out-Null

$photo = (Resolve-Path "$PSScriptRoot/../showcase/assets/orange.png").Path
if ($Facon -eq "msix") { & "$PSScriptRoot/ouvrir-paquet.ps1" "$($paquet.PackageFamilyName)!OpenPics" $photo } else { Start-Process $exe -ArgumentList "`"$photo`"" }
$ErrorActionPreference = "Continue"
node "$PSScriptRoot/essai.mjs" $captures
$code = $LASTEXITCODE
Get-Process openpics -ErrorAction SilentlyContinue | ForEach-Object { $_.CloseMainWindow() | Out-Null }
Start-Sleep 4
if (Get-Process openpics -ErrorAction SilentlyContinue) { Write-Host "raté  l'appli ne se ferme pas"; $code = 1; Stop-Process -Name openpics -Force }

$ErrorActionPreference = "Stop"
switch ($Facon) {
  "nsis" { Lancer "$env:LOCALAPPDATA\OpenPics\uninstall.exe" "/S" }
  "msi" { Lancer "msiexec.exe" "/x `"$(& $un "*.msi")`" /qn /norestart" }
  "msix" { Remove-AppxPackage $paquet.PackageFullName; if (Get-AppxPackage -Name $id.nom) { Write-Host "raté  le paquet est encore installé"; $code = 1 } }
}
if ($Facon -ne "portable") {
  for ($i = 0; $i -lt 30 -and (Test-Path $exe); $i++) { Start-Sleep 1 }
  if (Test-Path $exe) { Write-Host "raté  encore là après désinstallation : $exe"; $code = 1 } else { Write-Host "bon   désinstallé" }
}
exit $code
