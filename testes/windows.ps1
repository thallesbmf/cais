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
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class F {
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
}
"@
function Barra { [M]::IsWindowVisible([M]::FindWindow("Shell_TrayWnd", [NullString]::Value)) }
function Mover($x, $y) { [M]::SetCursorPos($x, $y - 3) | Out-Null; Start-Sleep -Milliseconds 80; [M]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 1200 }
$tela = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$falhas = @()
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 2
"barra do Windows antes: $(Barra)"

$p = Start-Process $Exe -PassThru
Start-Sleep 7
if ($p.HasExited) { throw "o Cais fechou sozinho, codigo $($p.ExitCode)" }
$ilha = [M]::FindWindow("CaisIlha", "Cais - ilha"); $dock = [M]::FindWindow("CaisDock", "Cais - dock")
"ilha visivel: $([M]::IsWindowVisible($ilha)), dock visivel: $([M]::IsWindowVisible($dock))"
if (Barra) { $falhas += "a barra do Windows continuou na tela" }
$r = New-Object M+R; [M]::GetWindowRect($ilha, [ref]$r) | Out-Null
$cx = [int](($r.l + $r.r) / 2); $cy = $r.t + 24; $base = $tela.Height
Foto "1-geral"
Mover ($cx - 20) ($base - 35); Foto "2-zoom"
Clique ($cx - 20) ($base - 35) "d"; Foto "3-menu"
Clique 60 200
$n = Start-Process notepad -PassThru; Start-Sleep 4
$jan = (Get-Process | Where-Object { $_.ProcessName -like "*notepad*" -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle
if ($jan) { [F]::ShowWindow($jan, 3) | Out-Null }
Mover 300 400; Start-Sleep 2; Foto "4-maximizada"
Mover $cx ($base - 1); Foto "5-dock-chamada"
Mover 300 400; Mover $cx 1; Foto "6-ilha-chamada"
Mover 300 400
Get-Process | Where-Object { $_.ProcessName -like "*notepad*" } | Stop-Process -Force; Start-Sleep 2
Clique ($cx + 40) $cy; Foto "7-calendario"
Clique 60 200
Clique ($cx + 40) $cy "d"; Clique ($cx + 80) ($r.t + 76); Foto "8-ajustes-dock"
Clique 60 200
Mover 60 300; Start-Sleep 4
$q = Get-Process -Id $p.Id
$antes = $q.TotalProcessorTime.TotalMilliseconds; Start-Sleep 10; $q.Refresh()
"processador parado, em 10 s: $([math]::Round($q.TotalProcessorTime.TotalMilliseconds - $antes)) ms"
"memoria privada: $([math]::Round($q.PrivateMemorySize64 / 1MB, 1)) MB, em uso: $([math]::Round($q.WorkingSet64 / 1MB, 1)) MB"
Get-Process cais | Where-Object Id -ne $p.Id | ForEach-Object { "vigia: memoria privada $([math]::Round($_.PrivateMemorySize64 / 1MB, 1)) MB" }
"tamanho do arquivo: $([math]::Round((Get-Item $Exe).Length / 1MB, 2)) MB"

[F]::PostMessage([M]::FindWindow("CaisCentral", "Cais"), 0x10, 0, 0) | Out-Null
if (-not $p.WaitForExit(5000)) { $falhas += "nao fechou quando pedi" }
Start-Sleep 1
"depois de fechar, barra do Windows: $(Barra)"
if (-not (Barra)) { $falhas += "a barra do Windows nao voltou ao fechar" }

$p = Start-Process $Exe -PassThru; Start-Sleep 5
"aberto de novo, barra do Windows: $(Barra)"
Stop-Process -Id $p.Id -Force; Start-Sleep 2
"depois de derrubar o app, barra do Windows: $(Barra)"
if (-not (Barra)) { $falhas += "a barra do Windows nao voltou quando o app foi derrubado" }
Foto "9-depois"
if (Get-Process cais -ErrorAction SilentlyContinue) { $falhas += "sobrou um processo do Cais" }
"--- ajustes"; Get-Content "$env:LOCALAPPDATA\Cais\ajustes.txt" -Encoding utf8
"--- diario"; Get-Content "$env:LOCALAPPDATA\Cais\cais.log" -Encoding utf8
if ($falhas) { throw ($falhas -join "; ") }
"tudo certo"
