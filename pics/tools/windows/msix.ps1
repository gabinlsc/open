# Fabrique le paquet MSIX du Microsoft Store à partir de openpics.exe déjà construit.
# Il n'est pas signé : c'est Microsoft qui le signe.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Sortie)
$ErrorActionPreference = "Stop"
$app = (Resolve-Path "$PSScriptRoot/../../crates/app").Path
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $sdk) { throw "SDK de Windows introuvable." }
function Outil($nom) { & (Join-Path $sdk.DirectoryName $nom) @args | Out-Host; if ($LASTEXITCODE) { throw "Échec de $nom ($LASTEXITCODE)" } }

# Le Store refuse un numéro qui commence par 0, et se réserve le quatrième : 0.3.0 devient 1.3.0.0, 1.0.0 deviendra 2.0.0.0.
$v = [version](Get-Content "$app/tauri.conf.json" -Raw -Encoding utf8 | ConvertFrom-Json).version
$version = "$($v.Major + 1).$($v.Minor).$($v.Build).0"

$travail = Join-Path ([IO.Path]::GetTempPath()) "openpics-msix"
if (Test-Path $travail) { Remove-Item $travail -Recurse -Force }
$paquet = Join-Path $travail "paquet"
New-Item -ItemType Directory $paquet, $Sortie -Force | Out-Null
Copy-Item $Exe "$paquet/openpics.exe"
Copy-Item "$app/store/images" "$paquet/images" -Recurse

$id = Get-Content "$app/store/identite.json" -Raw -Encoding utf8 | ConvertFrom-Json
$manifeste = Get-Content "$app/store/AppxManifest.xml" -Raw -Encoding utf8
foreach ($c in @{ "@NOM@" = $id.nom; "@EDITEUR@" = $id.editeur; "@NOM_EDITEUR@" = $id.nomEditeur; "@VERSION@" = $version }.GetEnumerator()) {
  $manifeste = $manifeste.Replace($c.Key, [Security.SecurityElement]::Escape($c.Value))
}
Set-Content "$paquet/AppxManifest.xml" $manifeste -Encoding utf8

# L'index des images : sans lui, Windows ignore les tailles et les versions sans fond de l'icône.
$config = Join-Path $travail "priconfig.xml"
Outil makepri.exe createconfig /cf $config /dq en-US /o
$xml = [xml](Get-Content $config -Raw)
$xml.resources.RemoveChild($xml.resources.packaging) | Out-Null
$xml.Save($config)
Outil makepri.exe new /pr $paquet /cf $config /of "$paquet/resources.pri" /o

$msix = Join-Path (Resolve-Path $Sortie).Path "OpenPics-$version-store.msix"
Outil makeappx.exe pack /d $paquet /p $msix /o
Write-Host "Paquet prêt : $msix ($($id.nom), version $version)"
