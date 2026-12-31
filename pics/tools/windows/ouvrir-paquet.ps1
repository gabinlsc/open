# Ouvre un fichier avec une appli installée par MSIX, par l'association que Windows a enregistrée (« Ouvrir avec »).
param([Parameter(Mandatory)][string]$Appli, [Parameter(Mandatory)][string]$Fichier)
$ErrorActionPreference = "Stop"
Add-Type -TypeDefinition @"
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
public static class Paquet {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct Infos {
    public int taille; public uint masque; public IntPtr fenetre;
    public string verbe, fichier, parametres, dossier;
    public int affichage; public IntPtr instance, liste;
    public string classe; public IntPtr cle; public uint touche; public IntPtr icone, processus;
  }
  [DllImport("shell32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool ShellExecuteExW(ref Infos infos);
  public static void Ouvrir(string classe, string fichier) {
    // Classe imposée, sans tâche de fond, sans boîte de dialogue.
    var i = new Infos { taille = Marshal.SizeOf<Infos>(), masque = 0x1 | 0x100 | 0x400, verbe = "open", fichier = fichier, classe = classe, affichage = 1 };
    if (!ShellExecuteExW(ref i)) throw new Win32Exception(Marshal.GetLastWin32Error());
  }
}
"@
function Classe($extension) {
  $cle = Get-Item "Registry::HKEY_CLASSES_ROOT\$extension\OpenWithProgids" -ErrorAction SilentlyContinue
  $cle.Property | Where-Object {
    $_ -and (Get-ItemProperty "Registry::HKEY_CLASSES_ROOT\$_\Application" -ErrorAction SilentlyContinue).AppUserModelID -eq $Appli
  } | Select-Object -First 1
}
foreach ($e in ".ocv", ".jpg", ".heic", [IO.Path]::GetExtension($Fichier)) {
  if (-not ($classe = Classe $e)) { throw "$Appli n'est pas proposée pour les fichiers $e." }
}
[Paquet]::Ouvrir($classe, $Fichier)
Write-Host "Ouvert par « Ouvrir avec » ($classe)"
