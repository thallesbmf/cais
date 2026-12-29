# Abre o Cais em um Windows de verdade, mexe nele e tira fotos da tela.
param([string]$Exe = "target\release\cais.exe", [string]$Saida = "fotos")
$ErrorActionPreference = "Stop"
New-Item -ItemType Directory -Force $Saida | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class M {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, int d, IntPtr e);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  public struct R { public int l, t, r, b; }
}
"@
[M]::SetProcessDPIAware() | Out-Null
function Foto($n) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $i.Save((Join-Path $Saida "$n.png"))
  # a mesma foto, menor, no registro do teste
  $m = New-Object System.IO.MemoryStream
  $c = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq "image/jpeg"
  $q = New-Object System.Drawing.Imaging.EncoderParameters 1
  $q.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), 88L
  $i.Save($m, $c, $q); $b64 = [Convert]::ToBase64String($m.ToArray())
  for ($k = 0; $k -lt $b64.Length; $k += 4000) { Write-Host "FOTO|$n|$($b64.Substring($k, [math]::Min(4000, $b64.Length - $k)))" }
  $g.Dispose(); $i.Dispose()
}
function Clique($x, $y, $botao = "e") {
  [M]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 250
  $f = if ($botao -eq "d") { 8, 16 } else { 2, 4 }
  [M]::mouse_event($f[0], 0, 0, 0, 0); Start-Sleep -Milliseconds 60; [M]::mouse_event($f[1], 0, 0, 0, 0)
  Start-Sleep -Milliseconds 1100
}
$p = Start-Process $Exe -PassThru
Start-Sleep 4
if ($p.HasExited) { throw "o Cais fechou sozinho, codigo $($p.ExitCode)" }
$h = [M]::FindWindow("CaisIlha", "Cais - ilha")
if ($h -eq [IntPtr]::Zero) { throw "a janela da ilha nao existe" }
"ilha visivel: $([M]::IsWindowVisible($h))"
$r = New-Object M+R; [M]::GetWindowRect($h, [ref]$r) | Out-Null
"lugar da ilha: $($r.l),$($r.t) ate $($r.r),$($r.b)"
$cx = [int](($r.l + $r.r) / 2); $cy = $r.t + 24
Foto "1-ilha"
Clique ($cx + 40) $cy; Foto "2-calendario"
Clique 200 600; Foto "3-fechou"
Clique ($r.l + 66) $cy; Foto "4-controle"
Clique 200 600
Clique ($cx + 40) $cy "d"; Foto "5-ajustes"
Clique 200 600
Start-Sleep 5
$q = Get-Process -Id $p.Id
$antes = $q.TotalProcessorTime.TotalMilliseconds; Start-Sleep 10; $q.Refresh()
"processador parado, em 10 s: $([math]::Round($q.TotalProcessorTime.TotalMilliseconds - $antes)) ms"
"memoria privada: $([math]::Round($q.PrivateMemorySize64 / 1MB, 1)) MB, em uso: $([math]::Round($q.WorkingSet64 / 1MB, 1)) MB"
"tamanho do arquivo: $([math]::Round((Get-Item $Exe).Length / 1MB, 2)) MB"
$c = [M]::FindWindow("CaisCentral", "Cais")
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class F { [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l); }
"@
[F]::PostMessage($c, 0x10, 0, 0) | Out-Null
if (-not $p.WaitForExit(5000)) { throw "nao fechou quando pedi" }
"fechou direito, codigo $($p.ExitCode)"
"--- diario"; Get-Content "$env:LOCALAPPDATA\Cais\cais.log"
