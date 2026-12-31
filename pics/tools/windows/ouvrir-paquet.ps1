# Ouvre un fichier avec une appli installée par MSIX, comme le fait l'Explorateur.
param([Parameter(Mandatory)][string]$Appli, [Parameter(Mandatory)][string]$Fichier)
$ErrorActionPreference = "Stop"
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
[ComImport, Guid("2e941141-7f97-4756-ba1d-9decde894a3d"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IActivation {
  void ActivateApplication([MarshalAs(UnmanagedType.LPWStr)] string appli, [MarshalAs(UnmanagedType.LPWStr)] string arguments, int options, out uint processus);
  void ActivateForFile([MarshalAs(UnmanagedType.LPWStr)] string appli, IntPtr fichiers, [MarshalAs(UnmanagedType.LPWStr)] string verbe, out uint processus);
}
[ComImport, Guid("45BA127D-10A8-46EA-8AB7-56EA9078943C")] class Activation { }
public static class Paquet {
  [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
  static extern void SHCreateItemFromParsingName(string chemin, IntPtr contexte, [In] ref Guid type, out IntPtr element);
  [DllImport("shell32.dll", PreserveSig = false)]
  static extern void SHCreateShellItemArrayFromShellItem(IntPtr element, [In] ref Guid type, out IntPtr liste);
  public static uint Ouvrir(string appli, string fichier) {
    Guid unElement = new Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"), uneListe = new Guid("b63ea76d-1f85-456f-a19c-48159efa858b");
    IntPtr element, liste; uint processus;
    SHCreateItemFromParsingName(fichier, IntPtr.Zero, ref unElement, out element);
    SHCreateShellItemArrayFromShellItem(element, ref uneListe, out liste);
    ((IActivation)new Activation()).ActivateForFile(appli, liste, "open", out processus);
    return processus;
  }
}
"@
Write-Host "Ouvert par association de fichiers, processus $([Paquet]::Ouvrir($Appli, (Resolve-Path $Fichier).Path))"
