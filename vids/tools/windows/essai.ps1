# Installe OpenVids, s'en sert pour de vrai, puis le désinstalle.
# ⚠ Fait pour une machine jetable (CI) : installe, règle WebView2 par stratégie et prend la souris.
param([Parameter(Mandatory)][ValidateSet("nsis", "msi", "portable")][string]$Facon, [Parameter(Mandatory)][string]$Dossier, [Parameter(Mandatory)][string]$Medias)
$ErrorActionPreference = "Stop"
$Dossier = (Resolve-Path $Dossier).Path
$Medias = (Resolve-Path $Medias).Path
$captures = Join-Path $PWD "captures"
$photo = "$PSScriptRoot/../../../pics/tools/windows/capture.ps1"
New-Item -ItemType Directory $captures -Force | Out-Null
$un = { param($motif) (Get-ChildItem $Dossier -Recurse -File -Filter $motif | Select-Object -First 1).FullName }

function Lancer($programme, $arguments) {
  $p = Start-Process $programme -ArgumentList $arguments -PassThru
  if (-not $p.WaitForExit(180000)) { & $photo "$captures/bloque.png"; $p.Kill($true); throw "Bloqué : $programme $arguments" }
  if ($p.ExitCode) { throw "Échec ($($p.ExitCode)) : $programme $arguments" }
}

$debut = Get-Date
switch ($Facon) {
  "nsis" { Lancer (& $un "*-setup.exe") "/S"; $exe = "$env:LOCALAPPDATA\OpenVids\openvids.exe" }
  "msi" { Lancer "msiexec.exe" "/i `"$(& $un "*.msi")`" /qn /norestart"; $exe = "$env:ProgramFiles\OpenVids\openvids.exe" }
  "portable" { Expand-Archive (& $un "*.zip") portable; $exe = "$PWD\portable\OpenVids\OpenVids.exe" }
}
if (-not (Test-Path $exe)) { throw "Absent après installation : $exe" }
Write-Host "Installé en $([math]::Round(((Get-Date) - $debut).TotalSeconds, 1)) s"
$dll = @(Get-ChildItem (Split-Path $exe) -Filter *.dll)
Write-Host "Bibliothèques : $($dll.Name -join ', ')"

try { Set-DisplayResolution -Width 1920 -Height 1080 -Force | Out-Null } catch { Write-Host "Résolution inchangée." }
# Ouvre l'interface au pilotage. La stratégie sert là où la variable d'environnement est ignorée.
$options = "--remote-debugging-port=9222"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $options
$cle = "HKLM:\SOFTWARE\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments"
New-Item $cle -Force | Out-Null
New-ItemProperty $cle -Name (Split-Path $exe -Leaf) -Value $options -Force | Out-Null

Start-Process $exe -ArgumentList "`"$Medias\rouge.mp4`"", "`"$Medias\vert.mp4`""
$ErrorActionPreference = "Continue"
node "$PSScriptRoot/essai.mjs" $captures $Medias
$code = $LASTEXITCODE
Get-Process openvids -ErrorAction SilentlyContinue | ForEach-Object { $_.CloseMainWindow() | Out-Null }
Start-Sleep 4
if (Get-Process openvids -ErrorAction SilentlyContinue) { Write-Host "raté  l'appli ne se ferme pas"; $code = 1; Stop-Process -Name openvids -Force }

$ErrorActionPreference = "Stop"
switch ($Facon) {
  "nsis" { Lancer "$env:LOCALAPPDATA\OpenVids\uninstall.exe" "/S" }
  "msi" { Lancer "msiexec.exe" "/x `"$(& $un "*.msi")`" /qn /norestart" }
}
if ($Facon -ne "portable") {
  for ($i = 0; $i -lt 30 -and (Test-Path $exe); $i++) { Start-Sleep 1 }
  $reste = @(Get-ChildItem (Split-Path $exe) -Recurse -File -ErrorAction SilentlyContinue)
  if ($reste) { Write-Host "raté  encore là après désinstallation : $($reste.Name -join ', ')"; $code = 1 } else { Write-Host "bon   désinstallé, plus un fichier" }
}
exit $code
