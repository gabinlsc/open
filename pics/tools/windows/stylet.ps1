# Un trait de stylet, injecté comme par une vraie tablette (Windows 10 1809 et suivants).
# stylet.ps1 <pression de 0 à 1024> <drapeaux : 0 pointe, 1 bouton, 6 gomme> <x y x y…, en pixels de la zone client d'OpenPics>
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class S {
 [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; }
 // POINTER_TYPE_INFO sur 64 bits, version stylet.
 [StructLayout(LayoutKind.Explicit, Size = 152)] public struct I {
  [FieldOffset(0)] public uint Type; [FieldOffset(8)] public uint PointerType; [FieldOffset(12)] public uint Id; [FieldOffset(20)] public uint Flags;
  [FieldOffset(40)] public P At; [FieldOffset(104)] public uint PenFlags; [FieldOffset(108)] public uint PenMask; [FieldOffset(112)] public uint Pressure; }
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref P p); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
 [DllImport("user32.dll", SetLastError = true)] public static extern IntPtr CreateSyntheticPointerDevice(uint type, uint max, uint mode);
 [DllImport("user32.dll", SetLastError = true)] public static extern bool InjectSyntheticPointerInput(IntPtr d, I[] i, uint n);
 public static void Send(IntPtr d, uint flags, double x, double y, uint pressure, uint pen) {
  var i = new I { Type = 3, PointerType = 3, Id = 1, Flags = flags, At = new P { X = (int)Math.Round(x), Y = (int)Math.Round(y) }, PenFlags = pen, PenMask = 1, Pressure = pressure };
  if (!InjectSyntheticPointerInput(d, new[] { i }, 1)) throw new Exception("InjectSyntheticPointerInput : erreur " + Marshal.GetLastWin32Error()); }
}
"@
$ErrorActionPreference = 'Stop'
[S]::SetProcessDPIAware() | Out-Null
$h = (Get-Process openpics | Where-Object MainWindowHandle | Select-Object -First 1).MainWindowHandle
[S]::SetForegroundWindow($h) | Out-Null
$o = New-Object S+P; [S]::ClientToScreen($h, [ref]$o) | Out-Null
$force = [uint32]$args[0]; $stylo = [uint32]$args[1]
$pts = for ($i = 2; $i -lt $args.Count; $i += 2) { , @(([int]$args[$i] + $o.X), ([int]$args[$i + 1] + $o.Y)) }
$d = [S]::CreateSyntheticPointerDevice(3, 1, 1)
if ($d -eq [IntPtr]::Zero) { throw "CreateSyntheticPointerDevice : erreur $([Runtime.InteropServices.Marshal]::GetLastWin32Error())" }
# Au-dessus, posé, déplacé, levé. En l'air, un stylet retourné ne dit que « retourné » (2) ; sans cette annonce, Windows
# ignore la gomme au contact.
$survol = $stylo -band 3
[S]::Send($d, 0x20002, $pts[0][0], $pts[0][1], 0, $survol); Start-Sleep -Milliseconds 40
[S]::Send($d, 0x10006, $pts[0][0], $pts[0][1], $force, $stylo); Start-Sleep -Milliseconds 20
for ($k = 1; $k -lt $pts.Count; $k++) { for ($t = 1; $t -le 20; $t++) { [S]::Send($d, 0x20006, $pts[$k-1][0] + ($pts[$k][0] - $pts[$k-1][0]) * $t / 20, $pts[$k-1][1] + ($pts[$k][1] - $pts[$k-1][1]) * $t / 20, $force, $stylo); Start-Sleep -Milliseconds 8 } }
[S]::Send($d, 0x40002, $pts[-1][0], $pts[-1][1], 0, $survol)
