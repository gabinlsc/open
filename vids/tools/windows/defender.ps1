# L'analyse de Pics, relancée si Defender n'est pas encore debout. Une menace, elle, n'est jamais réessayée.
param([Parameter(Mandatory)][string]$Dossier)
for ($i = 1; ; $i++) {
  try {
    & "$PSScriptRoot/../../../pics/tools/windows/defender.ps1" $Dossier
    exit $LASTEXITCODE
  } catch {
    # 0x800106ba : le service vient de redémarrer et ne répond pas encore.
    if ($i -ge 5 -or "$_" -notmatch "0x800106ba") { throw }
    Write-Host "Defender ne répond pas encore ($i) : $_"
    Start-Sleep 20
  }
}
