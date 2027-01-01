# Suite de points (pixels, relatifs à la zone client d'OpenVids) : appuie sur le premier, glisse, relâche au dernier.
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W { [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; }
 [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref P p); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h); [DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); }
"@
[W]::SetProcessDPIAware() | Out-Null
$h = (Get-Process openvids | Where-Object MainWindowHandle | Select-Object -First 1).MainWindowHandle
[W]::SetForegroundWindow($h) | Out-Null
$o = New-Object W+P; [W]::ClientToScreen($h, [ref]$o) | Out-Null
$pts = for ($i = 0; $i -lt $args.Count; $i += 2) { , @(([int]$args[$i] + $o.X), ([int]$args[$i + 1] + $o.Y)) }
[W]::SetCursorPos($pts[0][0], $pts[0][1]) | Out-Null; Start-Sleep -Milliseconds 80
[W]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 80
for ($k = 1; $k -lt $pts.Count; $k++) { for ($t = 1; $t -le 10; $t++) { [W]::SetCursorPos([int]($pts[$k-1][0] + ($pts[$k][0] - $pts[$k-1][0]) * $t / 10), [int]($pts[$k-1][1] + ($pts[$k][1] - $pts[$k-1][1]) * $t / 10)) | Out-Null; Start-Sleep -Milliseconds 15 } }
[W]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
