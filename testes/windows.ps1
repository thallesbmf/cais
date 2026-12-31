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
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, IntPtr r, uint f);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
}
"@
function AreaLivre {
  $b = [System.Runtime.InteropServices.Marshal]::AllocHGlobal(16); [F]::SystemParametersInfo(0x30, 0, $b, 0) | Out-Null
  $v = 0..3 | ForEach-Object { [System.Runtime.InteropServices.Marshal]::ReadInt32($b, $_ * 4) }
  [System.Runtime.InteropServices.Marshal]::FreeHGlobal($b); $v
}
function Barra { [M]::IsWindowVisible([M]::FindWindow("Shell_TrayWnd", [NullString]::Value)) }
function Mover($x, $y) { [M]::SetCursorPos($x, $y - 3) | Out-Null; Start-Sleep -Milliseconds 80; [M]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 1200 }
$tela = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$falhas = @()
# um aviso da propria maquina de teste (falta de memoria em disco) atrapalha: fecha se aparecer
function SemAvisos { $a = [M]::FindWindow("#32770", "System Properties"); if ($a -ne 0) { "fechei um aviso da maquina de teste"; [F]::PostMessage($a, 0x10, 0, 0) | Out-Null; Start-Sleep 1 } }
SemAvisos
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 2
$tema = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
"efeitos de transparencia: $((Get-ItemProperty $tema -ErrorAction SilentlyContinue).EnableTransparency)"
Set-ItemProperty $tema EnableTransparency 1 -Type DWord
"barra do Windows antes: $(Barra)"

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class K {
  [DllImport("user32.dll")] static extern IntPtr LoadCursor(IntPtr i, int n);
  [DllImport("user32.dll")] static extern bool DrawIconEx(IntPtr dc, int x, int y, IntPtr h, int w, int a, uint p, IntPtr b, uint f);
  [StructLayout(LayoutKind.Sequential)] public struct CI { public int n, f; public IntPtr h; public int x, y; }
  [DllImport("user32.dll")] static extern bool GetCursorInfo(ref CI c);
  public static int Mostra() { var c = new CI(); c.n = Marshal.SizeOf(c); GetCursorInfo(ref c); return c.f; }
  public static void Desenha(IntPtr dc, int qual, int x, int y) { DrawIconEx(dc, x, y, LoadCursor(IntPtr.Zero, qual), 0, 0, 0, IntPtr.Zero, 3); }
}
"@
# o ponteiro do mouse de agora, em numeros
function Ponteiro {
  $b = New-Object System.Drawing.Bitmap 96, 96, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb); $g = [System.Drawing.Graphics]::FromImage($b); $g.Clear([System.Drawing.Color]::SteelBlue)
  $dc = $g.GetHdc(); [K]::Desenha($dc, 32512, 8, 8); [K]::Desenha($dc, 32649, 48, 48); $g.ReleaseHdc($dc)
  $m = New-Object System.IO.MemoryStream; $b.Save($m, [System.Drawing.Imaging.ImageFormat]::Bmp); $g.Dispose(); $b.Dispose()
  [BitConverter]::ToString([System.Security.Cryptography.SHA1]::HashData($m.ToArray())).Substring(0, 11)
}
$ponteiro0 = Ponteiro; "ponteiro do Windows: $ponteiro0, a mostra: $([K]::Mostra())"

$env:CAIS_SEM_MOUSE = 1
# aqui nao ha ninguem para destrancar o Windows: ele so anota que seria trancado
$env:CAIS_TESTE = 1
# as brincadeiras do ponteiro ficam para o fim: elas mexem na tela o tempo todo
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Cais" | Out-Null; "cursor_brincar = nao" | Set-Content "$env:LOCALAPPDATA\Cais\ajustes.txt" -Encoding utf8
"" | Set-Content "$(Split-Path (Resolve-Path $Exe))\diagnostico.txt"
# o recado que o atalho do iPhone deixaria no iCloud Drive
New-Item -ItemType Directory -Force "$env:USERPROFILE\iCloudDrive\Cais" | Out-Null; "83" | Set-Content "$env:USERPROFILE\iCloudDrive\Cais\iPhone de teste.txt" -Encoding utf8
$p = Start-Process $Exe -PassThru
Start-Sleep 7
"ponteiro com o Cais: $(Ponteiro)"; if ((Ponteiro) -eq $ponteiro0) { $falhas += "o ponteiro do mouse nao mudou" }
if ($p.HasExited) { throw "o Cais fechou sozinho, codigo $($p.ExitCode)" }
$ilha = [M]::FindWindow("CaisIlha", "Cais - ilha"); $dock = [M]::FindWindow("CaisDock", "Cais - dock")
"ilha visivel: $([M]::IsWindowVisible($ilha)), dock visivel: $([M]::IsWindowVisible($dock))"
if (Barra) { $falhas += "a barra do Windows continuou na tela" }
$r = New-Object M+R; [M]::GetWindowRect($ilha, [ref]$r) | Out-Null
$cx = [int](($r.l + $r.r) / 2); $cy = $r.t + 18; $base = $tela.Height
Foto "1-geral"
# outro programa tenta minimizar a ilha
[F]::ShowWindow($ilha, 6) | Out-Null; Start-Sleep 1
"ilha minimizada por fora continua minimizada: $([F]::IsIconic($ilha))"
if ([F]::IsIconic($ilha)) { $falhas += "a ilha ficou minimizada" }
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
Clique ($cx + 40) $cy "d"; Clique ($cx - 177) ($r.t + 70); Foto "8-ajustes-dock"
Clique 60 200

# sons: aqui nao ha placa de som, mas o diario conta qual foi pedido em cada coisa
$dia = "$(Split-Path (Resolve-Path $Exe))\diagnostico.txt"
function Sons($de = 0) { @(Get-Content $dia -Encoding utf8 | Where-Object { $_ -match "som: [a-z]+-\d" } | ForEach-Object { ($_ -split "som: ")[1] -replace "contr.rio", "contrario" }) | Select-Object -Skip $de }
$s0 = @(Sons).Count; Clique ($cx + 40) $cy; Clique 60 200; Clique ($cx + 40) $cy "d"; Clique ($cx + 118) ($r.t + 70); Foto "8-ajustes-sons"
Clique ($cx + 190) ($r.t + 123); Clique ($cx + 190) ($r.t + 123); Clique ($cx + 253) ($r.t + 222); Clique ($cx + 107) ($r.t + 222); Clique ($cx + 180) ($r.t + 474); Clique 60 200
$v = (Sons $s0) -join ", "; "sons: $v"
$c = "maximize-008 (Abrir), maximize-008 ao contrario (Abrir), maximize-008 (Abrir), select-004 (Botao), switch-007 (Chave), maximize-009 (Abrir), maximize-008 (Abrir), maximize-006 (Faro), maximize-008 ao contrario (Abrir)"
if ($v -ne $c) { $falhas += "os sons da ilha nao foram os esperados" }

# vidro: uma janela listrada atras da dock
$fv = New-Object System.Windows.Forms.Form
$fv.Text = "Listras"; $fv.WindowState = "Maximized"
$im = New-Object System.Drawing.Bitmap $tela.Width, $tela.Height; $gg = [System.Drawing.Graphics]::FromImage($im)
$cores = "Crimson", "Gold", "White", "SeaGreen", "Black", "DeepSkyBlue", "Orange", "Purple"
for ($k = 0; $k -lt 64; $k++) { $gg.FillRectangle((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromName($cores[$k % 8]))), $k * 32, 0, 32, $tela.Height) }
$gg.DrawString("TEXTO ATRAS DA DOCK TEXTO ATRAS DA DOCK", (New-Object System.Drawing.Font "Arial", 26), [System.Drawing.Brushes]::Black, 150, $tela.Height - 110)
$fv.BackgroundImage = $im; $fv.Show(); $fv.Activate(); 1..15 | ForEach-Object { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
Mover 300 300; Mover ($cx + 120) ($base - 1); [System.Windows.Forms.Application]::DoEvents(); Start-Sleep 1; Foto "e-vidro"
Mover 300 300; Start-Sleep 2; Foto "f-vidro-recolhido"
$fv.Close(); $fv.Dispose(); [System.Windows.Forms.Application]::DoEvents(); Start-Sleep 1

Mover 60 300; Start-Sleep 3
$q = Get-Process -Id $p.Id; $antes = $q.TotalProcessorTime.TotalMilliseconds; Start-Sleep 10; $q.Refresh()
"processador parado, antes de tudo, em 10 s: $([math]::Round($q.TotalProcessorTime.TotalMilliseconds - $antes)) ms"
# o ponteiro em movimento, quadro a quadro
$tira = New-Object System.Drawing.Bitmap 1008, 336, ([System.Drawing.Imaging.PixelFormat]::Format24bppRgb); $gt = [System.Drawing.Graphics]::FromImage($tira); $gt.Clear([System.Drawing.Color]::SteelBlue)
$gt.FillRectangle([System.Drawing.Brushes]::White, 0, 0, 1008, 84)
function Quadro($k) { $dc = $gt.GetHdc(); [K]::Desenha($dc, 32512, 24 + ($k % 12) * 84, 20 + [math]::Floor($k / 12) * 84); $gt.ReleaseHdc($dc) }
[M]::SetCursorPos(200, 500) | Out-Null; Start-Sleep -Milliseconds 600; Quadro 0
1..11 | ForEach-Object { [M]::SetCursorPos(200 + $_ * 45, 500) | Out-Null; Start-Sleep -Milliseconds 22; Quadro $_ }
12..23 | ForEach-Object { Start-Sleep -Milliseconds 40; Quadro $_ }
[M]::mouse_event(2, 0, 0, 0, 0); 24..29 | ForEach-Object { Start-Sleep -Milliseconds 25; Quadro $_ }; [M]::mouse_event(4, 0, 0, 0, 0)
30..35 | ForEach-Object { Start-Sleep -Milliseconds 25; Quadro $_ }
36..47 | ForEach-Object { $j = $_; 1..4 | ForEach-Object { [M]::SetCursorPos(400 + $(if ($j % 2) { $_ * 30 } else { 120 - $_ * 30 }), 500) | Out-Null; Start-Sleep -Milliseconds 16 }; Quadro $_ }
$gt.Dispose(); $m = New-Object System.IO.MemoryStream; $tira.Save($m, [System.Drawing.Imaging.ImageFormat]::Png); $b64 = [Convert]::ToBase64String($m.ToArray())
for ($k = 0; $k -lt $b64.Length; $k += 4000) { Write-Host "FOTO|r-cursor|$($b64.Substring($k, [math]::Min(4000, $b64.Length - $k)))" }; $tira.Dispose()
$q = Get-Process -Id $p.Id; $antes = $q.TotalProcessorTime.TotalMilliseconds
1..250 | ForEach-Object { [M]::SetCursorPos(300 + [int](200 * [math]::Sin($_ / 9)), 400 + [int](120 * [math]::Cos($_ / 7))) | Out-Null; Start-Sleep -Milliseconds 16 }
$q.Refresh(); "processador com o mouse andando 4 s: $([math]::Round($q.TotalProcessorTime.TotalMilliseconds - $antes)) ms"
Mover 60 300; Start-Sleep 2

# bandeja: um programa de verdade poe um icone
$ni = New-Object System.Windows.Forms.NotifyIcon
$ni.Icon = [System.Drawing.SystemIcons]::Shield; $ni.Text = "Programa de teste"; $ni.Visible = $true
Start-Sleep 2; [System.Windows.Forms.Application]::DoEvents()
[M]::GetWindowRect($ilha, [ref]$r) | Out-Null
Clique ($r.r - 64) $cy; Mover ($cx - 115) ($r.t + 72); Foto "a-bandeja"
Clique 60 200; $ni.Visible = $false; $ni.Dispose()

Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Q {
  delegate bool C(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, C c, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] struct T { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out T r);
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out T r);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int n);
  public static string Titulo(IntPtr h) { var s = new StringBuilder(200); GetWindowText(h, s, 200); return s.ToString(); }
  public static string Filhas(IntPtr p) {
    var v = new List<string>(); EnumChildWindows(p, (h, l) => { var s = new StringBuilder(100); GetClassName(h, s, 100); T r, c; GetWindowRect(h, out r); GetClientRect(h, out c); if (IsWindowVisible(h)) v.Add(s + " " + r.l + "," + r.t + "-" + r.r + "," + r.b + " miolo " + c.r + "x" + c.b + " estilo " + GetWindowLong(h, -16).ToString("X") + "/" + GetWindowLong(h, -20).ToString("X")); return true; }, IntPtr.Zero); return string.Join(" > ", v);
  }
}
"@
# notificacoes de verdade, que saem da ilha
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class N {
  public struct R { public int l, t, r, b; }
  delegate bool C(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(C c, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr d, string c, string t);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h, int a, out int v, int n);
  // o Windows a esconde, por exemplo por estar em outra area de trabalho
  public static bool Escondida(IntPtr h) { int c; DwmGetWindowAttribute(h, 14, out c, 4); return c != 0; }
  // as janelas do Windows que sao de aviso, central e companhia: onde estao, e se estao a vista
  public static string Janelas() {
    var v = new List<string>(); IntPtr h = IntPtr.Zero;
    while ((h = FindWindowEx(IntPtr.Zero, h, "Windows.UI.Core.CoreWindow", null)) != IntPtr.Zero) {
      uint p; R r; int c; GetWindowThreadProcessId(h, out p); GetWindowRect(h, out r); DwmGetWindowAttribute(h, 14, out c, 4);
      string n; try { n = System.Diagnostics.Process.GetProcessById((int)p).ProcessName; } catch { n = "?"; }
      v.Add(n + " " + r.l + "," + r.t + "-" + r.r + "," + r.b + (c == 0 ? " A VISTA" : ""));
    }
    return string.Join(" | ", v);
  }
}
"@
function Aviso($xml, $etiqueta = "") { $x = "$env:TEMP\aviso.xml"; $xml | Set-Content $x -Encoding utf8; powershell.exe -NoProfile -ExecutionPolicy Bypass -File testes\aviso.ps1 -Xml $x -Etiqueta $etiqueta }
function Copiado { Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.Clipboard]::GetText() }
$rosto = "$env:TEMP\rosto.png"; $br = New-Object System.Drawing.Bitmap 96, 96; $gr = [System.Drawing.Graphics]::FromImage($br); $gr.Clear([System.Drawing.Color]::SteelBlue)
$gr.FillEllipse([System.Drawing.Brushes]::Bisque, 30, 20, 36, 36); $gr.FillEllipse([System.Drawing.Brushes]::Bisque, 12, 62, 72, 72); $gr.Dispose(); $br.Save($rosto); $br.Dispose()
function UmAviso($titulo, $texto, $mais = "", $etiqueta = "") { Aviso "<toast launch='a=1'><visual><binding template='ToastGeneric'><text>$titulo</text><text>$texto</text>$mais</binding></visual></toast>" $etiqueta }
Mover 60 300
UmAviso "Primeira" "A central ainda esta acordando"; Start-Sleep 5; Foto "zc-primeira"
# na maquina de teste o Nao incomodar vem ligado: desliga pela lua do painel
[M]::GetWindowRect($ilha, [ref]$r) | Out-Null; $sino = $r.r - 91; Clique $sino $cy; Foto "zd-lista"
Clique ($cx + 158) ($r.t + 29); Mover 60 300; Foto "ze-lua"; Clique 60 200; Start-Sleep 1
UmAviso "Marina" "Chegou! Ta na portaria, desce aqui &amp; traz a chave" "<image placement='appLogoOverride' hint-crop='circle' src='$rosto'/>" "um"
Start-Sleep -Milliseconds 1500; Foto "zf-nota"; $jw = [N]::Janelas(); "janelas do Windows: $jw"
if ($jw -match "ShellExperienceHost [\d-]+,(-?\d+)-[\d-]+,[\d-]+ A VISTA" -and [int]$Matches[1] -lt $tela.Height) { $falhas += "o aviso do Windows ficou na tela" }
Start-Sleep -Milliseconds 2800; $jw = [N]::Janelas()
if ($jw -match "ShellExperienceHost [\d-]+,(-?\d+)-[\d-]+,[\d-]+ A VISTA" -and [int]$Matches[1] -lt $tela.Height) { $falhas += "o aviso do Windows voltou para a tela"; "voltou: $jw" }
Start-Sleep 5
UmAviso "Banco" "Seu codigo de confirmacao: 482913. Nao passe para ninguem."
Start-Sleep -Milliseconds 1500; Foto "zg-nota-codigo"; Clique ($cx - 62) ($r.t + 88); "copiado: '$(Copiado)'"
if ((Copiado) -ne "482913") { $falhas += "o botao de copiar o codigo nao copiou" }
Mover 60 300; Start-Sleep 7
# clicar abre o que o app pediu
Aviso "<toast activationType='protocol' launch='ms-settings:display'><visual><binding template='ToastGeneric'><text>Monitor</text><text>Clique para ver os ajustes da tela</text></binding></visual></toast>"
Start-Sleep -Milliseconds 1500; Clique $cx ($r.t + 34); Start-Sleep 5; "clique na nota: na frente '$([Q]::Titulo([F]::GetForegroundWindow()))'"; Foto "zh-clique"
Get-Process SystemSettings -ErrorAction SilentlyContinue | Stop-Process -Force; Mover 60 300; Start-Sleep 2
Aviso "<toast scenario='reminder'><visual><binding template='ToastGeneric'><text>Lembrete</text><text>Este fica com o Windows</text></binding></visual><actions><action content='Ok' arguments='ok'/></actions></toast>"
Start-Sleep 3; Foto "zi-lembrete"; $jw = [N]::Janelas(); "janelas com o lembrete: $jw"
if ($jw -match "ShellExperienceHost [\d-]+,(-?\d+)-[\d-]+,[\d-]+ A VISTA" -and [int]$Matches[1] -ge $tela.Height) { $falhas += "o lembrete sumiu da tela" }
[M]::GetWindowRect($ilha, [ref]$r) | Out-Null; Clique $sino $cy; Foto "zj-lista-cheia"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File testes\aviso.ps1 -Contar
Clique ($cx + 101) ($r.t + 29); Start-Sleep 2; Foto "zk-limpa"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File testes\aviso.ps1 -Contar; Clique 60 200
"--- o que o Cais viu"; Get-Content "$(Split-Path (Resolve-Path $Exe))\diagnostico.txt" -Encoding utf8 | Select-String "apareceu |aviso do Windows" | Select-Object -Last 40 | ForEach-Object { $_.Line }
Get-Content "$env:LOCALAPPDATA\Cais\cais.log" -Encoding utf8 | Select-String "notifica|incomodar" | ForEach-Object { $_.Line }

# widgets na area de trabalho
function Widget($n) { $h = [M]::FindWindow("CaisWidget", "Cais - $n"); $q = New-Object M+R; [M]::GetWindowRect($h, [ref]$q) | Out-Null; [pscustomobject]@{ h = $h; l = $q.l; t = $q.t; r = $q.r; b = $q.b; v = [M]::IsWindowVisible($h); x = [int](($q.l + $q.r) / 2); y = [int](($q.t + $q.b) / 2) } }
function Arrasta($x, $y, $dx, $dy) {
    [M]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 200; [M]::mouse_event(2, 0, 0, 0, 0)
    1..30 | ForEach-Object { [M]::SetCursorPos($x + [int]($_ * $dx / 30), $y + [int]($_ * $dy / 30)) | Out-Null; Start-Sleep -Milliseconds 16 }; [M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep 1
}
"bateria", "relogio", "calendario", "musica" | ForEach-Object { $q = Widget $_; "widget $_`: a vista $($q.v), em $($q.l),$($q.t)-$($q.r),$($q.b)"; if ($q.v -ne ($_ -ne "musica")) { $falhas += "widget de $_ : a vista $($q.v)" } }
$q = Widget "bateria"; Foto "zl-widget"
$c = Widget "calendario"; Clique $c.x $c.y "d"; Foto "zm-widget-menu"; Clique 60 200
Arrasta $q.x $q.y -240 150; $q2 = Widget "bateria"; "arrastado: andou $($q2.l - $q.l), $($q2.t - $q.t)"
if ([math]::Abs($q2.l - $q.l + 240) -gt 3 -or [math]::Abs($q2.t - $q.t - 150) -gt 3) { $falhas += "o widget nao acompanhou o mouse" }
Arrasta $q2.x $q2.y 234 -145; $q3 = Widget "bateria"; "de volta, quase no lugar: $($q3.l - $q.l), $($q3.t - $q.t)"; Foto "zp-widget-encaixe"
if ($q3.l -ne $q.l -or $q3.t -ne $q.t) { $falhas += "o widget nao encaixou no vizinho" }
$n = Start-Process notepad -PassThru; Start-Sleep 4; $nb = (Get-Process | Where-Object { $_.ProcessName -like "*notepad*" -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle
if ($nb) { [F]::ShowWindow($nb, 3) | Out-Null }; Start-Sleep 2; Foto "zn-widget-coberto"
[F]::keybd_event(0x5B, 0, 0, 0); Start-Sleep -Milliseconds 50; [F]::keybd_event(0x44, 0, 0, 0); Start-Sleep -Milliseconds 50; [F]::keybd_event(0x44, 0, 2, 0); [F]::keybd_event(0x5B, 0, 2, 0); Start-Sleep 3; Foto "zo-widget-windows-d"
Get-Process | Where-Object { $_.ProcessName -like "*notepad*" } | Stop-Process -Force; Start-Sleep 2
"--- baterias"; Get-Content "$(Split-Path (Resolve-Path $Exe))\diagnostico.txt" -Encoding utf8 | Select-String "bateria|Bluetooth" | Select-Object -Last 8 | ForEach-Object { $_.Line }

# menu Iniciar do Cais, pela tecla Windows
function Tecla($k, $ms = 90) { [F]::keybd_event($k, 0, 0, 0); Start-Sleep -Milliseconds $ms; [F]::keybd_event($k, 0, 2, 0); Start-Sleep -Milliseconds 150 }
function NaFrente { $sb = New-Object System.Text.StringBuilder 100; [F]::GetClassName([F]::GetForegroundWindow(), $sb, 100) | Out-Null; "$sb" }
$ini = [M]::FindWindow("CaisInicio", "Cais - iniciar")
Tecla 0x5B; Start-Sleep 5; Foto "b-iniciar"
"tecla Windows: menu do Cais $([M]::IsWindowVisible($ini)), na frente: $(NaFrente), barra do Windows: $(Barra)"
if (-not [M]::IsWindowVisible($ini)) { $falhas += "a tecla Windows nao abriu o menu do Cais" }
if ((NaFrente) -ne "CaisInicio") { $falhas += "o menu do Cais nao ficou com o teclado" }
0x4E, 0x4F, 0x54, 0x45 | ForEach-Object { Tecla $_ 40 }; Start-Sleep 3; Foto "g-busca"
Tecla 0x0D; Start-Sleep 5
$np = Get-Process | Where-Object { $_.ProcessName -like "*notepad*" }
"Enter na busca por note abriu o Bloco de Notas: $([bool]$np); menu visivel: $([M]::IsWindowVisible($ini))"
if (-not $np) { $falhas += "a busca nao abriu o Bloco de Notas" }
$np | Stop-Process -Force; Start-Sleep 1
Tecla 0x5B; Start-Sleep 2; "de novo: $([M]::IsWindowVisible($ini))"; Tecla 0x5B; Start-Sleep 1; "e fechado pela mesma tecla: $(-not [M]::IsWindowVisible($ini))"
# atalhos com a tecla Windows continuam do Windows
[F]::keybd_event(0x5B, 0, 0, 0); Start-Sleep -Milliseconds 60; Tecla 0x52 40; [F]::keybd_event(0x5B, 0, 2, 0); Start-Sleep 2
"Windows+R: na frente $(NaFrente), menu do Cais $([M]::IsWindowVisible($ini))"; Foto "h-win-r"
Tecla 0x1B; Start-Sleep 1

# segurar a tecla Windows repete a tecla sem parar; nem assim o menu antigo pode abrir
1..25 | ForEach-Object { [F]::keybd_event(0x5B, 0, 0, 0); Start-Sleep -Milliseconds 33 }; [F]::keybd_event(0x5B, 0, 2, 0); Start-Sleep 2
"Windows segurada: na frente $(NaFrente), menu do Cais $([M]::IsWindowVisible($ini))"; Foto "k-segurada"
if (-not [M]::IsWindowVisible($ini) -or (NaFrente) -ne "CaisInicio") { $falhas += "segurar a tecla Windows nao abriu o menu do Cais" }
Tecla 0x5B; Start-Sleep 1

# a dock nos lados da tela, escolhida nos ajustes
$meio = [int]($tela.Height / 2) - 60
function PorDock($dx) {
  [M]::GetWindowRect($ilha, [ref]$r) | Out-Null; Clique ($cx + 40) $cy "d"; Clique ($cx - 177) ($r.t + 70); Clique ($cx + $dx) ($r.t + 506); Clique 60 660; Start-Sleep 1
  $q = New-Object M+R; [M]::GetWindowRect($dock, [ref]$q) | Out-Null; $q
}
$c1 = Widget "calendario"; $q = PorDock -133; "dock na esquerda: janela $($q.l),$($q.t)-$($q.r),$($q.b)"
if ($q.l -ne 0 -or ($q.b - $q.t) -lt 300) { $falhas += "a dock nao foi para a esquerda" }
# uma janela da propria maquina de teste pode estar por cima: a beirada chama a dock
Mover 0 $meio; Mover 35 $meio; Foto "ga-dock-esquerda"; Clique 35 $meio "d"; Foto "gb-dock-esquerda-menu"; Clique 500 660
Tecla 0x5B; Start-Sleep 2; Foto "gc-dock-esquerda-iniciar"; Tecla 0x5B; Start-Sleep 1
$n = Start-Process notepad -PassThru; Start-Sleep 4; $nb = (Get-Process | Where-Object { $_.ProcessName -like "*notepad*" -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle
if ($nb) { [F]::ShowWindow($nb, 3) | Out-Null }; Mover 500 400; Start-Sleep 2; $v1 = [M]::IsWindowVisible($dock); Mover 0 $meio; $v2 = [M]::IsWindowVisible($dock); Foto "gd-dock-esquerda-chamada"
"com uma janela maximizada: dock a vista $v1; com o mouse na beirada: $v2"; if ($v1 -or -not $v2) { $falhas += "a dock da esquerda nao se escondeu, ou nao voltou com o mouse" }
Get-Process | Where-Object { $_.ProcessName -like "*notepad*" } | Stop-Process -Force; Start-Sleep 2
$q = PorDock 133; $c2 = Widget "calendario"; "dock na direita: janela $($q.l),$($q.t)-$($q.r),$($q.b); o calendario andou $($c2.l - $c1.l)"
if ($q.r -ne $tela.Width) { $falhas += "a dock nao foi para a direita" }
Mover ($tela.Width - 35) $meio; Foto "ge-dock-direita"
$q = PorDock 0; $c2 = Widget "calendario"; "dock embaixo de novo: janela $($q.l),$($q.t)-$($q.r),$($q.b); o calendario andou $($c2.l - $c1.l)"
if ($q.b -ne $tela.Height -or $c2.l -ne $c1.l) { $falhas += "a dock ou os widgets nao voltaram para o lugar" }

# o Faro: ligado pelos ajustes, com a internet de verdade e uma chave de mentira
function DoFaro($n) { $h = [M]::FindWindow("CaisFaro", "Cais - $n"); $q = New-Object M+R; if ($h -ne 0) { [M]::GetWindowRect($h, [ref]$q) | Out-Null }; [pscustomobject]@{ h = $h; v = ($h -ne 0 -and [M]::IsWindowVisible($h)); l = $q.l; t = $q.t; r = $q.r; b = $q.b; x = [int](($q.l + $q.r) / 2); y = $q.b - 40 } }
# o balao, sem a margem da sombra
function Balao { $q = DoFaro "balao do Faro"; $q.l += 40; $q.t += 40; $q.r -= 40; $q.b -= 40; $q }
function Escreve($t) { foreach ($c in $t.ToUpper().ToCharArray()) { Tecla ([byte][char]$c) 25; Start-Sleep -Milliseconds 15 } }
function Processador($seg) { $q = Get-Process -Id $p.Id; $a = $q.TotalProcessorTime.TotalMilliseconds; Start-Sleep $seg; $q.Refresh(); [math]::Round($q.TotalProcessorTime.TotalMilliseconds - $a) }
$chave = "sk-ant-api03-de-mentira-para-o-teste-0123456789abcdef"; $cofre = "$env:LOCALAPPDATA\Cais\chave.bin"; Remove-Item $cofre -ErrorAction SilentlyContinue
[M]::GetWindowRect($ilha, [ref]$r) | Out-Null; Clique ($cx + 40) $cy "d"; Clique ($cx + 236) ($r.t + 70); Foto "zq-ajustes-ia"
Clique ($cx + 190) ($r.t + 339); Clique 60 200; Start-Sleep 2; $f1 = DoFaro "Faro"; Foto "zr-faro"
"Faro: a vista $($f1.v), em $($f1.l),$($f1.t)-$($f1.r),$($f1.b); balao $((DoFaro 'balao do Faro').v)"
if (-not $f1.v) { $falhas += "o Faro nao apareceu" }
Mover 60 300; Start-Sleep 9; "processador com o Faro acordado e o mouse quieto, em 10 s: $(Processador 10) ms"
$q = Get-Process -Id $p.Id; $antes = $q.TotalProcessorTime.TotalMilliseconds
1..250 | ForEach-Object { [M]::SetCursorPos(300 + [int](200 * [math]::Sin($_ / 9)), 400 + [int](120 * [math]::Cos($_ / 7))) | Out-Null; Start-Sleep -Milliseconds 16 }
$q.Refresh(); "processador com o Faro olhando o mouse andar 4 s: $([math]::Round($q.TotalProcessorTime.TotalMilliseconds - $antes)) ms"
Clique $f1.x $f1.y; Start-Sleep 1; $b = Balao; Foto "zs-faro-sem-chave"
"conversa: a vista $($b.v), em $($b.l),$($b.t)-$($b.r),$($b.b)"; if (-not $b.v) { $falhas += "clicar no Faro nao abriu a conversa" }
[System.Windows.Forms.Clipboard]::SetText($chave); Clique ($b.l + 70) ($b.t + 157); Start-Sleep 1
"chave guardada: $(Test-Path $cofre)"
if (-not (Test-Path $cofre)) { $falhas += "a chave colada nao foi guardada" } elseif ([System.Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($cofre)) -match "sk-ant") { $falhas += "a chave ficou guardada sem cifra" }
$b = Balao; Clique ($b.l + 150) ($b.b - 32); Escreve "OI FARO"; Foto "zt-faro-escrevendo"; Tecla 0x0D; Start-Sleep 1; Foto "zu-faro-pensando"; Start-Sleep 7; Foto "zv-faro-chave-recusada"
"--- resposta da Anthropic a chave de mentira"; Get-Content "$(Split-Path (Resolve-Path $Exe))\diagnostico.txt" -Encoding utf8 | Select-String "claude:" | ForEach-Object { $_.Line }
Clique 60 200; "conversa fechada por um clique fora: $(-not (Balao).v)"; if ((Balao).v) { $falhas += "clicar fora nao fechou a conversa" }
$f1 = DoFaro "Faro"; Arrasta $f1.x $f1.y -260 -70; do { $antes = (DoFaro "Faro").b; Start-Sleep 1; $f2 = DoFaro "Faro" } while ($f2.b -ne $antes); "Faro arrastado e solto no ar: andou $($f2.x - $f1.x), $($f2.b - $f1.b)"
# pelo meio: a janela dele alarga para os dois lados quando ele brinca
if ([math]::Abs($f2.x - $f1.x + 260) -gt 4 -or [math]::Abs($f2.b - $f1.b) -gt 3) { $falhas += "o Faro nao foi para onde foi levado, ou nao caiu no chao" }
Clique $f2.x $f2.y "d"; Foto "zw-faro-menu"; Clique 60 200
Remove-Item $cofre -ErrorAction SilentlyContinue
[M]::GetWindowRect($ilha, [ref]$r) | Out-Null; Clique ($cx + 40) $cy "d"; Clique ($cx + 236) ($r.t + 70); Clique ($cx + 190) ($r.t + 339); Clique 60 200
"Faro desligado: $((DoFaro 'Faro').h -eq 0)"; if ((DoFaro "Faro").h -ne 0) { $falhas += "o Faro nao saiu da tela ao desligar" }

# bolinhas no lugar dos botoes das janelas
Add-Type @"
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class J {
  public struct R { public int l, t, r, b; }
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr d, string c, string t);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr d, int x, int y, int w, int a, uint f);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  // as barras do Windows, da mais alta para a mais baixa: de quem, a vista ou nao, e onde
  public static string Barras() {
    var v = new List<string>(); IntPtr h = IntPtr.Zero;
    while ((h = FindWindowEx(IntPtr.Zero, h, "Shell_TrayWnd", null)) != IntPtr.Zero) { R r; uint p; GetWindowRect(h, out r); GetWindowThreadProcessId(h, out p); string n; try { n = System.Diagnostics.Process.GetProcessById((int)p).ProcessName; } catch { n = "?"; } v.Add(n + (IsWindowVisible(h) ? " a vista " : " escondida ") + r.l + "," + r.t + "-" + r.r + "," + r.b); }
    return string.Join(" | ", v);
  }
  public static bool BarraDoWindows() {
    IntPtr h = IntPtr.Zero;
    while ((h = FindWindowEx(IntPtr.Zero, h, "Shell_TrayWnd", null)) != IntPtr.Zero) { uint p; GetWindowThreadProcessId(h, out p); try { if (System.Diagnostics.Process.GetProcessById((int)p).ProcessName == "explorer" && IsWindowVisible(h)) return true; } catch { } }
    return false;
  }
  public static List<R> Bolinhas() {
    var v = new List<R>(); IntPtr h = IntPtr.Zero;
    while ((h = FindWindowEx(IntPtr.Zero, h, "CaisBotoes", null)) != IntPtr.Zero) { R r; if (IsWindowVisible(h) && GetWindowRect(h, out r)) v.Add(r); }
    return v;
  }
}
"@
function Canto($h) { $q = New-Object M+R; [M]::GetWindowRect($h, [ref]$q) | Out-Null; $q }
# a faixa de bolinhas desta janela: a que comeca na mesma altura e termina perto da mesma ponta
function Faixa($h) { $q = Canto $h; [J]::Bolinhas() | Where-Object { [math]::Abs($_.t - $q.t) -le 10 -and [math]::Abs($_.r - $q.r) -le 12 } | Select-Object -First 1 }
function Bolinha($h, $n) { $q = Faixa $h; if (-not $q) { return $null }; ($q.r - 18 - 22 * (2 - $n)), [int](($q.t + $q.b) / 2) }
function Janela($nome) { (Get-Process | Where-Object { $_.ProcessName -like $nome -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1).MainWindowHandle }
function Descreve($h) { $q = Canto $h; $f = Faixa $h; "janela $($q.l),$($q.t)-$($q.r),$($q.b); bolinhas " + $(if ($f) { "$($f.l),$($f.t)-$($f.r),$($f.b)" } else { "nenhuma" }) }
[F]::SystemParametersInfo(37, 1, 0, 0) | Out-Null # arrastar mostrando a janela inteira, como no Windows comum
Start-Process notepad; Start-Sleep 4; $nb = Janela "*notepad*"
[J]::SetWindowPos($nb, 0, 90, 130, 640, 380, 0x14) | Out-Null; Start-Sleep 2
"Bloco de Notas: $(Descreve $nb)"; Mover 400 700; Foto "l-bolinhas"
if (-not (Faixa $nb)) { $falhas += "o Bloco de Notas ficou sem bolinhas" } else {
  $b = Bolinha $nb 2; Mover $b[0] $b[1]; Foto "m-bolinhas-mouse"
  # arrastar pela barra de titulo de verdade
  $q = Canto $nb; $x = $q.l + 200; $y = $q.t + 16
  [M]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 200; [M]::mouse_event(2, 0, 0, 0, 0)
  1..30 | ForEach-Object { [M]::SetCursorPos($x + $_ * 4, $y + $_ * 3) | Out-Null; Start-Sleep -Milliseconds 16 }
  "arrastando: $(Descreve $nb)"; Foto "n-arrasto"; [M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep 1; "solta: $(Descreve $nb)"
  # e pelo espaco vazio ao lado das bolinhas
  $q = Canto $nb; $w = Faixa $nb; $x = $w.l + 14; $y = [int](($w.t + $w.b) / 2)
  [M]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 200; [M]::mouse_event(2, 0, 0, 0, 0); Start-Sleep -Milliseconds 80
  1..20 | ForEach-Object { [M]::SetCursorPos($x - $_ * 5, $y + $_ * 2) | Out-Null; Start-Sleep -Milliseconds 16 }
  [M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep 1; $d = Canto $nb
  "arrastada pelo espaco vazio: andou $($d.l - $q.l), $($d.t - $q.t)"
  if ($d.l -eq $q.l) { $falhas += "o espaco ao lado das bolinhas nao arrasta a janela" }
  # outra janela por cima cobre as bolinhas
  Start-Process explorer "C:\Windows"; Start-Sleep 5; $ex = (New-Object -ComObject Shell.Application).Windows() | Select-Object -Last 1
  if ($ex) { $he = [IntPtr]$ex.HWND; [J]::SetWindowPos($he, 0, 300, 160, 700, 420, 0x14) | Out-Null; [J]::SetForegroundWindow($he) | Out-Null; Start-Sleep 2; "Explorer: $(Descreve $he)"; Foto "o-duas-janelas"; $ex.Quit(); Start-Sleep 2 }
  $s0 = @(Sons).Count; $b = Bolinha $nb 0; if ($b) { Clique $b[0] $b[1] }; "amarela: minimizada $([F]::IsIconic($nb))"
  if (-not [F]::IsIconic($nb)) { $falhas += "a bolinha amarela nao minimizou" }
  [F]::ShowWindow($nb, 9) | Out-Null; Start-Sleep 2
  $b = Bolinha $nb 1; if ($b) { Clique $b[0] $b[1] }; Start-Sleep 1; "verde: maximizada $([J]::IsZoomed($nb)); $(Descreve $nb)"; Foto "p-maximizada"
  if (-not [J]::IsZoomed($nb)) { $falhas += "a bolinha verde nao maximizou" }
  $b = Bolinha $nb 1; if ($b) { Clique $b[0] $b[1] }; Start-Sleep 1; "verde de novo: maximizada $([J]::IsZoomed($nb))"
  $b = Bolinha $nb 2; if ($b) { Clique $b[0] $b[1] }; Start-Sleep 1; "vermelha: janela aberta $([J]::IsWindow($nb))"
  if ([J]::IsWindow($nb)) { $falhas += "a bolinha vermelha nao fechou" }
  $v = (Sons $s0) -join ", "; "sons da janela: $v"
  if ($v -ne "maximize-009 ao contrario (Janela), maximize-009 (Janela), maximize-009 ao contrario (Janela), select-004 (Botao)") { $falhas += "os sons da janela nao foram os esperados" }
}
Get-Process | Where-Object { $_.ProcessName -like "*notepad*" } | Stop-Process -Force

# um programa que desenha os proprios botoes e nao conta ao Windows onde eles ficam, como o Zed
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Windows.Forms.Primitives, System.Drawing.Common, System.Drawing.Primitives, System.ComponentModel.Primitives, Microsoft.Win32.SystemEvents @"
using System; using System.Drawing; using System.Windows.Forms;
public class Calada : Form {
  public Calada() { Text = "Janela calada"; StartPosition = FormStartPosition.Manual; Bounds = new Rectangle(120, 140, 700, 420); BackColor = Color.FromArgb(28, 34, 48); ResizeRedraw = true; }
  protected override void WndProc(ref Message m) {
    if (m.Msg == 0x83 && m.WParam != IntPtr.Zero) { m.Result = IntPtr.Zero; return; }
    if (m.Msg == 0x84) { m.Result = (IntPtr)1; return; }
    base.WndProc(ref m);
  }
  protected override void OnPaint(PaintEventArgs e) {
    int d = WindowState == FormWindowState.Maximized ? 8 : 0, x = ClientSize.Width - 20 - d, y = 16 + d; var g = e.Graphics;
    g.DrawLine(Pens.White, x - 5, y - 5, x + 5, y + 5); g.DrawLine(Pens.White, x - 5, y + 5, x + 5, y - 5);
    g.DrawRectangle(Pens.White, x - 41, y - 5, 10, 10); g.DrawLine(Pens.White, x - 77, y, x - 67, y);
  }
}
"@
# quanto as bolinhas demoram para vir, e quantas vezes elas somem depois disso
function Vigiar($h, $seg) {
  $c = [Diagnostics.Stopwatch]::StartNew(); $tem = $false; $veio = -1; $somem = 0
  while ($c.Elapsed.TotalSeconds -lt $seg) {
    [System.Windows.Forms.Application]::DoEvents(); $a = [bool](Faixa $h)
    if ($a -and $veio -lt 0) { $veio = $c.ElapsedMilliseconds }; if ($tem -and -not $a) { $somem++ }; $tem = $a; Start-Sleep -Milliseconds 10
  }
  [pscustomobject]@{ veio = $veio; somem = $somem; tem = $tem }
}
$fc = New-Object Calada; $fc.Show(); [M]::SetCursorPos(400, 400) | Out-Null; [M]::mouse_event(2, 0, 0, 0, 0); [M]::mouse_event(4, 0, 0, 0, 0); $v = Vigiar $fc.Handle 9
"janela que desenha os botoes: bolinhas depois de $($v.veio) ms, sumiram $($v.somem) vezes; $(Descreve $fc.Handle)"; Foto "p-calada"
if (-not $v.tem -or $v.somem -gt 0) { $falhas += "as bolinhas piscaram em uma janela que desenha os proprios botoes" }
$fc.WindowState = "Maximized"; $v = Vigiar $fc.Handle 6; "maximizada: sumiram $($v.somem) vezes; $(Descreve $fc.Handle)"
if (-not $v.tem -or $v.somem -gt 1) { $falhas += "as bolinhas piscaram ao maximizar uma janela que desenha os proprios botoes" }
$fc.Close(); Start-Sleep 1

$edge = "C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
if (Test-Path $edge) {
  Start-Process $edge "--no-first-run --no-default-browser-check --window-position=60,90 --window-size=800,500 about:blank"; Start-Sleep 9
  $he = Janela "msedge"; if ($he) { "Edge: $(Descreve $he)"; Mover 400 700; Foto "q-edge" }
  Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue; Start-Sleep 1
}

# janela de Arquivos, no modo escuro, por Windows+E
Set-ItemProperty $tema AppsUseLightTheme 0 -Type DWord; Set-ItemProperty $tema SystemUsesLightTheme 0 -Type DWord
function Combina($a, $b, $c = 0) { [F]::keybd_event($a, 0, 0, 0); if ($c) { [F]::keybd_event($c, 0, 0, 0) }; Start-Sleep -Milliseconds 50; Tecla $b 50; if ($c) { [F]::keybd_event($c, 0, 2, 0) }; [F]::keybd_event($a, 0, 2, 0); Start-Sleep -Milliseconds 400 }
SemAvisos; Combina 0x5B 0x45; Start-Sleep 6
$arq = [M]::FindWindow("CaisArquivos", [NullString]::Value)
"Windows+E: janela de Arquivos $($arq -ne 0), titulo '$([Q]::Titulo($arq))', na frente $(NaFrente), menu $([M]::IsWindowVisible($ini)), Explorador $([M]::FindWindow("CabinetWClass", [NullString]::Value))"
if ($arq -eq 0) { $falhas += "Windows+E nao abriu a janela de Arquivos" } else {
  "partes: $([Q]::Filhas($arq))"; Mover 500 700; Foto "s-arquivos"
  $q = Canto $arq; "lugar: $($q.l),$($q.t)-$($q.r),$($q.b)"
  Clique ($q.l + 90) ($q.t + 12 + 30 + 105); "lateral: '$([Q]::Titulo($arq))'"; Start-Sleep 1
  SemAvisos; [J]::SetForegroundWindow($arq) | Out-Null; Combina 0x11 0x4E 0x10; Start-Sleep 2; Foto "t-pasta-nova"
  0x43, 0x41, 0x49, 0x53 | ForEach-Object { Tecla $_ 40 }; Tecla 0x0D; Start-Sleep 2
  $docs = [Environment]::GetFolderPath("MyDocuments"); "pasta criada e com nome trocado: $(Test-Path "$docs\cais")"
  if (-not (Test-Path "$docs\cais")) { $falhas += "a pasta nova nao foi criada com o nome escrito" }
  Tecla 0x0D; Start-Sleep 2; "Enter entra na pasta: '$([Q]::Titulo($arq))'"
  Combina 0x12 0x25; Start-Sleep 2; "Alt+seta volta: '$([Q]::Titulo($arq))'"
  Clique ($q.l + 90) ($q.t + 12 + 30 + 75); Start-Sleep 1
  Clique ($q.l + 90) ($q.t + 12 + 210 + 30 + 45); Start-Sleep 1
  Clique ($q.r - 8 - 417) ($q.t + 27); Start-Sleep 1; Foto "u-detalhes"
  "disco: '$([Q]::Titulo($arq))'"
  # o que ocupa espaco: primeiro contando, depois pronto; clicar na maior pasta entra nela
  Clique ($q.r - 8 - 386) ($q.t + 27); Start-Sleep 1; Foto "gf-espaco-contando"; Start-Sleep 25; Foto "gg-espaco"
  $t0 = [Q]::Titulo($arq); Clique ($q.l + 420) ($q.t + 54 + 92 + 10); Start-Sleep 6; $t1 = [Q]::Titulo($arq); "maior pasta do disco: '$t1'"; Foto "gh-espaco-dentro"
  if ($t0 -eq $t1) { $falhas += "clicar na maior pasta nao entrou nela" }
  Combina 0x12 0x25; Start-Sleep 2; Clique ($q.r - 8 - 417) ($q.t + 27); Start-Sleep 1; "de volta: '$([Q]::Titulo($arq))'"
  Combina 0x11 0x46; 0x48, 0x4F, 0x53, 0x54, 0x53 | ForEach-Object { Tecla $_ 40 }; Start-Sleep 6; "busca: '$([Q]::Titulo($arq))'"; Foto "v-busca"
  Tecla 0x1B; Start-Sleep 2; "Esc volta: '$([Q]::Titulo($arq))'"
  Clique ($q.r - 260) ($q.b - 90) "d"; Start-Sleep 1; Foto "w-menu"; Tecla 0x1B; Start-Sleep 1
  Get-Process cais | Where-Object { $_.MainWindowHandle -eq $arq } | ForEach-Object { "memoria da janela de Arquivos: $([math]::Round($_.PrivateMemorySize64 / 1MB, 1)) MB" }
  [F]::PostMessage($arq, 0x10, 0, 0) | Out-Null; Start-Sleep 2
  "fechou: $(-not [J]::IsWindow($arq))"; Get-Content "$env:LOCALAPPDATA\Cais\arquivos.log" -Encoding utf8 -ErrorAction SilentlyContinue
}

# Alt+Tab do Cais, e o numero de mensagens na dock
Set-ItemProperty $tema AppsUseLightTheme 1 -Type DWord; Start-Sleep 1
function Segura($k) { [F]::keybd_event($k, 0, 0, 0); Start-Sleep -Milliseconds 40 }
function Solta($k) { [F]::keybd_event($k, 0, 2, 0); Start-Sleep -Milliseconds 40 }
function TituloDaFrente { [Q]::Titulo([F]::GetForegroundWindow()) }
Start-Process notepad; Start-Sleep 4; $nb = Janela "*notepad*"; [J]::SetWindowPos($nb, 0, 60, 90, 560, 380, 0x14) | Out-Null
Start-Process explorer "C:\Windows"; Start-Sleep 5; $ex = (New-Object -ComObject Shell.Application).Windows() | Select-Object -Last 1
if ($ex) { [J]::SetWindowPos([IntPtr]$ex.HWND, 0, 300, 160, 700, 420, 0x14) | Out-Null }
SemAvisos
$fm = New-Object System.Windows.Forms.Form; $fm.Text = "(3) Conversa de teste"; $fm.StartPosition = "Manual"; $fm.BackColor = "DarkOrange"
$fm.Bounds = New-Object System.Drawing.Rectangle 520, 260, 360, 300; $fm.Show(); $fm.Activate(); 1..30 | ForEach-Object { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
$troca = [M]::FindWindow("CaisTroca", "Cais - troca")
Mover $cx ($base - 35); Foto "x-numero"; [M]::mouse_event(0x800, 0, 0, 120, 0); Start-Sleep 1; "roda na dock: Cais aberto $(-not $p.HasExited)"; Mover 60 300
$t1 = TituloDaFrente
Segura 0x12; Tecla 0x09 30; Solta 0x12; Start-Sleep 1; $t2 = TituloDaFrente
Segura 0x12; Tecla 0x09 30; Solta 0x12; 1..10 | ForEach-Object { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }; $t3 = TituloDaFrente
"Alt+Tab rapido: '$t1' > '$t2' > '$t3'"
if ($t1 -eq $t2 -or $t3 -ne $t1) { $falhas += "o Alt+Tab rapido nao trocou de janela" }
Segura 0x12; Tecla 0x09 40; Start-Sleep 1; Foto "y-troca"; "troca visivel: $([M]::IsWindowVisible($troca)), na frente: $(NaFrente)"
if (-not [M]::IsWindowVisible($troca)) { $falhas += "o Alt+Tab do Cais nao apareceu" }
Tecla 0x27 40; Start-Sleep -Milliseconds 600; Foto "z-troca-andou"; Solta 0x12; Start-Sleep 1
"depois de andar mais uma: '$(TituloDaFrente)', troca visivel: $([M]::IsWindowVisible($troca))"
$t4 = TituloDaFrente; Segura 0x12; Tecla 0x09 40; Start-Sleep -Milliseconds 500; Tecla 0x1B 40; Solta 0x12; Start-Sleep 1
"desistir com Esc: '$(TituloDaFrente)', troca visivel: $([M]::IsWindowVisible($troca))"
if ((TituloDaFrente) -ne $t4 -or [M]::IsWindowVisible($troca)) { $falhas += "Esc nao desistiu do Alt+Tab" }
[F]::ShowWindow($nb, 6) | Out-Null; Start-Sleep 1; Segura 0x12; Tecla 0x09 40; Start-Sleep 1; Foto "za-troca-minimizada"; Tecla 0x1B 40; Solta 0x12; Start-Sleep 1
# em 3D, escolhido nos ajustes
function Palco { $h = [M]::FindWindow("CaisTroca", "Cais - palco"); $h -ne 0 -and [M]::IsWindowVisible($h) }
[M]::GetWindowRect($ilha, [ref]$r) | Out-Null; Clique ($cx + 40) $cy "d"; Clique ($cx - 118) ($r.t + 70); Clique $cx ($r.t + 478); Foto "gi-ajustes-troca"; Clique 60 660
Segura 0x12; Tecla 0x09 40; Start-Sleep 2; "Alt+Tab em 3D: $(Palco)"; Foto "gj-troca-3d"; if (-not (Palco)) { $falhas += "o Alt+Tab em 3D nao apareceu" }
Tecla 0x09 40; Start-Sleep 1; Foto "gk-troca-3d-andou"; Solta 0x12; Start-Sleep 1; "escolheu '$(TituloDaFrente)', palco ainda na tela: $(Palco)"; if (Palco) { $falhas += "o palco do Alt+Tab ficou na tela" }
Get-Content "$env:LOCALAPPDATA\Cais\cais.log" -Encoding utf8 | Select-String "3D|palco" | ForEach-Object { $_.Line }
# Windows+Tab: todas as janelas espalhadas
function Visao { $h = [M]::FindWindow("CaisVisao", "Cais - janelas"); $h -ne 0 -and [M]::IsWindowVisible($h) }
function WinTab { Segura 0x5B; Tecla 0x09 40; Solta 0x5B }
$t5 = TituloDaFrente; WinTab; Start-Sleep 2; "Windows+Tab: $(Visao), na frente: $(NaFrente)"; Foto "gl-visao"; if (-not (Visao)) { $falhas += "o Windows+Tab nao apareceu" }
Mover 900 420; Mover 960 440; Foto "gm-visao-marcada"; Tecla 0x1B 40; Start-Sleep 2; "Esc: na tela $(Visao), na frente '$(TituloDaFrente)'"
if ((Visao) -or (TituloDaFrente) -ne $t5) { $falhas += "Esc nao devolveu as janelas ao lugar" }
WinTab; Start-Sleep 1; foreach ($c in "conversa".ToUpper().ToCharArray()) { Tecla ([byte][char]$c) 30 }; Start-Sleep 1; Foto "gn-visao-busca"; Tecla 0x0D 40; Start-Sleep 2
"procurou e escolheu: '$(TituloDaFrente)', na tela $(Visao)"; if ((TituloDaFrente) -notlike "*Conversa de teste*" -or (Visao)) { $falhas += "a busca do Windows+Tab nao trouxe a janela" }
WinTab; Start-Sleep 1; WinTab; Start-Sleep 2; "abriu e fechou no atalho: na tela $(Visao)"; if (Visao) { $falhas += "o segundo Windows+Tab nao fechou" }
# as areas de trabalho: criar, levar uma janela arrastando e fechar, sem sair do Windows+Tab
function Quantas { $v = (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops").VirtualDesktopIDs; if ($v) { $v.Length / 16 } else { 1 } }
WinTab; Start-Sleep 1; Clique ($tela.Width - 93) 67; Start-Sleep 2; "nova area: $(Quantas), na tela $(Visao)"
if ((Quantas) -ne 2 -or -not (Visao)) { $falhas += "o botao Nova area nao criou uma area, ou fechou o Windows+Tab" }
foreach ($c in "conversa".ToUpper().ToCharArray()) { Tecla ([byte][char]$c) 30 }; Start-Sleep 1; $y0 = [int](($tela.Height + 98) / 2); [M]::SetCursorPos($cx, $y0) | Out-Null; Start-Sleep -Milliseconds 300; [M]::mouse_event(2, 0, 0, 0, 0)
1..25 | ForEach-Object { [M]::SetCursorPos($cx + [int](85 * $_ / 25), $y0 + [int]((145 - $y0) * $_ / 25)) | Out-Null; Start-Sleep -Milliseconds 15 }; Start-Sleep -Milliseconds 400; Foto "gq-visao-arrastando"
[M]::mouse_event(4, 0, 0, 0, 0); Start-Sleep 2; "arrastou a conversa: fora daqui $([N]::Escondida($fm.Handle)), na tela $(Visao)"
if (-not [N]::Escondida($fm.Handle) -or -not (Visao)) { $falhas += "arrastar nao levou a janela para a outra area" }
Tecla 0x1B 40; Start-Sleep 1; Foto "gr-visao-areas"; Clique ($cx + 148) 115; Start-Sleep 2; "fechou a area: $(Quantas), conversa fora daqui $([N]::Escondida($fm.Handle)), na tela $(Visao)"
if ((Quantas) -ne 1 -or [N]::Escondida($fm.Handle) -or -not (Visao)) { $falhas += "o x nao fechou a outra area, ou a janela dela nao voltou" }
Tecla 0x1B 40; Start-Sleep 2; if (Visao) { $falhas += "o Windows+Tab nao fechou depois de mexer nas areas" }
Get-Content $dia -Encoding utf8 | Where-Object { $_ -match "vis.o geral|reas de trab" } | Select-Object -Last 16
# a luz em volta da tela enquanto o Claude trabalha: ele deixa um recado ao lado do Cais
function Luz { $h = [M]::FindWindow("CaisLuz", "Cais - luz"); $h -ne 0 -and [M]::IsWindowVisible($h) }
$recado = "$(Split-Path (Resolve-Path $Exe))\claude.txt"; [IO.File]::WriteAllText($recado, "Instalando o Cais"); Start-Sleep 5; "luz do Claude: $(Luz)"; Foto "go-luz"
if (-not (Luz)) { $falhas += "a luz do Claude nao acendeu" }
$q = Get-Process -Id $p.Id; $a = $q.TotalProcessorTime.TotalMilliseconds; Start-Sleep 10; $q.Refresh(); $v = [math]::Round($q.TotalProcessorTime.TotalMilliseconds - $a); "com a luz acesa: $v ms de processador em 10 s"
if ($v -gt 500) { $falhas += "a luz do Claude gasta processador: $v ms em 10 s" }
[IO.File]::WriteAllText($recado, ""); Start-Sleep 4; "ele terminou: luz $(Luz)"; Foto "gp-luz-pronto"; if (Luz) { $falhas += "a luz do Claude nao apagou" }; Remove-Item $recado; Start-Sleep 5
$q = Get-Process -Id $p.Id; "memoria depois do Alt+Tab: $([math]::Round($q.PrivateMemorySize64 / 1MB, 1)) MB"
if ($ex) { $ex.Quit() }; $fm.Close(); $fm.Dispose(); [System.Windows.Forms.Application]::DoEvents()
Get-Process | Where-Object { $_.ProcessName -like "*notepad*" } | Stop-Process -Force; Start-Sleep 2

# jogo em tela cheia
SemAvisos
$f = New-Object System.Windows.Forms.Form
$f.FormBorderStyle = "None"; $f.StartPosition = "Manual"; $f.Bounds = $tela; $f.BackColor = "DarkGreen"; $f.Text = "Jogo"
$f.Show(); $f.Activate(); 1..10 | ForEach-Object { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
# um clique garante a vez: o Windows pode negar a troca de janela a quem nao foi usado agora
Clique 500 400; 1..20 | ForEach-Object { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
$s0 = @(Sons).Count; "em tela cheia (na frente: $(NaFrente)): ilha $([M]::IsWindowVisible($ilha)), dock $([M]::IsWindowVisible($dock))"
Foto "c-tela-cheia"
Segura 0x12; Tecla 0x09 40; Start-Sleep 1; "Alt+Tab no jogo: troca do Cais $([M]::IsWindowVisible($troca)), na frente $(NaFrente)"
if ([M]::IsWindowVisible($troca)) { $falhas += "o Alt+Tab do Cais apareceu em cima do jogo" }
Tecla 0x1B 40; Solta 0x12; Start-Sleep 1; $f.Activate(); [System.Windows.Forms.Application]::DoEvents()
WinTab; Start-Sleep 2; "Windows+Tab no jogo: o do Cais $(Visao), na frente $(NaFrente)"; if (Visao) { $falhas += "o Windows+Tab do Cais apareceu em cima do jogo" }
Tecla 0x1B 40; Start-Sleep 1; $f.Activate(); [System.Windows.Forms.Application]::DoEvents()
$v = (Sons $s0) -join ", "; if ($v) { $falhas += "o Cais fez barulho em cima do jogo: $v" }
$f.Close(); $f.Dispose(); [System.Windows.Forms.Application]::DoEvents(); Start-Sleep 3
"depois da tela cheia: ilha $([M]::IsWindowVisible($ilha)), dock $([M]::IsWindowVisible($dock))"
if (-not [M]::IsWindowVisible($ilha)) { $falhas += "a ilha nao voltou da tela cheia" }

# cada coisa que faz barulho ja aconteceu ao menos uma vez
"todos os sons: $((Sons | Group-Object | ForEach-Object { "$($_.Count)x $($_.Name)" }) -join ", ")"
foreach ($q in "Abrir", "Janela", "Chave", "Botao", "App", "Passar", "Escolher", "Faro", "Claude") { if (-not (Sons | Where-Object { $_ -like "*($q)" })) { $falhas += "nenhum som de $q" } }

# a tela de bloqueio
SemAvisos
function Mare { Get-CimInstance Win32_Process -Filter "Name='cais.exe'" | Where-Object { $_.CommandLine -like "*--mare*" } }
function Coberta { $s = New-Object System.Text.StringBuilder 64; [F]::GetClassName([F]::GetForegroundWindow(), $s, 64) | Out-Null; $s.ToString() -eq "CaisMare" }
function Diario($a, $t) { @(Get-Content "$env:LOCALAPPDATA\Cais\$a.log" -Encoding utf8 -ErrorAction SilentlyContinue | Select-String $t -SimpleMatch).Count }
function Espera($s, $ate) { for ($k = 0; $k -lt $s * 5 -and -not (& $ate); $k++) { Start-Sleep -Milliseconds 200 }; [bool](& $ate) }
function Bloquear { [F]::keybd_event(0x11, 0, 0, 0); [F]::keybd_event(0x12, 0, 0, 0); Tecla 0x4C 60; [F]::keybd_event(0x12, 0, 2, 0); [F]::keybd_event(0x11, 0, 2, 0); Espera 12 { Coberta } | Out-Null }
function AbaBloqueio { [M]::GetWindowRect($ilha, [ref]$r) | Out-Null; Clique ($cx + 40) $cy "d"; Clique ($cx + 177) ($r.t + 70) }
$n = Start-Process notepad -PassThru; Start-Sleep 3; $nb = Janela "*notepad*"
AbaBloqueio; Clique $cx ($r.t + 123); Foto "ha-ajustes-bloqueio"; Clique $cx ($r.t + 543); $v = Espera 12 { Coberta }; Start-Sleep 5; "so para ver: cobriu $v"; Foto "hb-mare"; if (-not $v) { $falhas += "a tela de bloqueio nao apareceu" }
Tecla 0x1B; "Esc tirou: $(Espera 8 { -not (Mare) }), na frente: $(NaFrente)"; if (Mare) { $falhas += "a tela de bloqueio nao saiu com uma tecla" }; Start-Sleep 1; Foto "hb-de-volta-aos-ajustes"; Clique 60 660
Bloquear; Start-Sleep 4; Tecla 0x5B; Start-Process "$env:windir\System32\charmap.exe"; Start-Sleep 3; "trancada, com a tecla Windows e outra janela abrindo: na frente $(NaFrente), cobre $(Coberta)"; Foto "hc-mare-trancada"
if (-not (Coberta)) { $falhas += "algo passou na frente da tela de bloqueio" }
0..9 | ForEach-Object { [M]::SetCursorPos(300 + 40 * $_, $base - 110 + 20 * ($_ % 2)) | Out-Null; Start-Sleep -Milliseconds 130 }; Foto "hd-mare-ondas"
# sem PIN nesta maquina, quem pede a senha e o Windows: ele tranca (de mentira), e a pessoa volta por la
$t = Diario "mare" "seria trancado"; Tecla 0x41; $v = Espera 5 { (Diario "mare" "seria trancado") -gt $t }; "uma tecla passou a vez para o Windows: $v"; if (-not $v) { $falhas += "a tela de bloqueio nao pediu para entrar" }
$h = [M]::FindWindow("CaisMare", [NullString]::Value); [F]::PostMessage($h, 0x2B1, 7, 0) | Out-Null; Start-Sleep 1; [F]::PostMessage($h, 0x2B1, 8, 0) | Out-Null
"destrancado, ela saiu: $(Espera 8 { -not (Mare) })"; if (Mare) { $falhas += "a tela de bloqueio ficou depois de o Windows destrancar" }
# encerrada a forca, o Windows se tranca
Bloquear; $t = Diario "cais" "seria trancado"; Mare | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }; $v = Espera 5 { (Diario "cais" "seria trancado") -gt $t }; "encerrada a forca, o Windows se tranca: $v"; if (-not $v) { $falhas += "encerrar a tela de bloqueio deixou o PC aberto" }
# travada, o Cais desiste dela e o Windows assume
Add-Type -Namespace S -Name N -MemberDefinition '[DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr h);'
Bloquear; $t = Diario "cais" "seria trancado"; $m = Get-Process -Id (Mare).ProcessId; [S.N]::NtSuspendProcess($m.Handle) | Out-Null; $v = Espera 40 { -not (Mare) }; "travada, o Cais desistiu dela: $v"
if (-not $v -or (Diario "cais" "seria trancado") -le $t) { $falhas += "uma tela de bloqueio travada prendeu a pessoa" }
# sem pedir o PIN, e a foto na tela do Windows
AbaBloqueio; Clique $cx ($r.t + 177); Clique $cx ($r.t + 273); Clique 60 660; $v = Espera 20 { (Diario "mare" "com a foto da mar") -gt 0 }; "foto na tela do Windows: $v"; if (-not $v) { $falhas += "a foto da mare nao foi para a tela do Windows" }
$t = Diario "mare" "seria trancado"; Bloquear; Start-Sleep 1; Tecla 0x20; $v = Espera 8 { -not (Mare) }; "sem PIN, uma tecla entra: $v"; if (-not $v -or (Diario "mare" "seria trancado") -gt $t) { $falhas += "sem PIN, uma tecla nao bastou" }
AbaBloqueio; Clique $cx ($r.t + 123); Clique $cx ($r.t + 273); Clique 60 660; $v = Espera 20 { (Diario "mare" "voltou a ser a de antes") -gt 0 }; "a imagem de antes voltou: $v"; if (-not $v) { $falhas += "a imagem de antes nao voltou para a tela do Windows" }
"--- diario da mare"; Get-Content "$env:LOCALAPPDATA\Cais\mare.log" -Encoding utf8
Get-Process charmap -ErrorAction SilentlyContinue | Stop-Process -Force; Get-Process | Where-Object { $_.ProcessName -like "*notepad*" } | Stop-Process -Force; Start-Sleep 2

# Explorer reiniciando
Stop-Process -Name explorer -Force; $vezes = @()
1..24 | ForEach-Object { Start-Sleep 1; $vezes += [J]::Barras() }
"barras depois de reiniciar o Explorer:"; $prev = ""; for ($k = 0; $k -lt $vezes.Count; $k++) { if ($vezes[$k] -ne $prev) { "  $($k + 1) s: $($vezes[$k])" }; $prev = $vezes[$k] }
"Explorer reiniciado, barra do Windows: $([J]::BarraDoWindows()), Cais aberto: $(-not $p.HasExited)"
if ([J]::BarraDoWindows()) { $falhas += "a barra voltou quando o Explorer reiniciou" }
Foto "d-explorer"

Mover 60 300; Start-Sleep 4
$q = Get-Process -Id $p.Id
$antes = $q.TotalProcessorTime.TotalMilliseconds; Start-Sleep 10; $q.Refresh()
"processador parado, em 10 s: $([math]::Round($q.TotalProcessorTime.TotalMilliseconds - $antes)) ms"
"memoria privada: $([math]::Round($q.PrivateMemorySize64 / 1MB, 1)) MB, em uso: $([math]::Round($q.WorkingSet64 / 1MB, 1)) MB"
Get-Process cais | Where-Object Id -ne $p.Id | ForEach-Object { "vigia: memoria privada $([math]::Round($_.PrivateMemorySize64 / 1MB, 1)) MB" }
"tamanho do arquivo: $([math]::Round((Get-Item $Exe).Length / 1MB, 2)) MB"

# versao nova deixada na pasta entra sozinha no lugar da antiga
# e uma janela de Arquivos de uma versao mais antiga ainda, aberta, nao atrapalha
$pasta = Split-Path (Resolve-Path $Exe); Copy-Item $Exe "$pasta\Cais-velho.exe"; $janela = Start-Process "$pasta\Cais-velho.exe" "--arquivos" -PassThru; Start-Sleep 4
Copy-Item $Exe "$pasta\Cais-novo.exe"; (Get-Item "$pasta\Cais-novo.exe").LastWriteTime = Get-Date
Start-Sleep 14
"troca de versao: a antiga saiu $($p.HasExited), sobrou arquivo novo $(Test-Path "$pasta\Cais-novo.exe"), velhos: $((Get-ChildItem "$pasta\Cais-velho*").Name)"
$n = Get-Process cais -ErrorAction SilentlyContinue | Where-Object { $_.Id -ne $p.Id } | Sort-Object StartTime | Select-Object -First 1
if (-not $p.HasExited -or -not $n) { $falhas += "a versao nova nao entrou no lugar" } else { $p = $n }
"ilha da versao nova: $([M]::IsWindowVisible([M]::FindWindow("CaisIlha", "Cais - ilha")))"; Start-Sleep 9
"velhos depois, com a janela antiga aberta $(-not $janela.HasExited): $((Get-ChildItem "$pasta\Cais-velho*").Name)"
if ($janela.HasExited) { $falhas += "a janela de Arquivos antiga nao ficou aberta para o teste" } else { Stop-Process -Id $janela.Id -Force }

[F]::PostMessage([M]::FindWindow("CaisCentral", "Cais"), 0x10, 0, 0) | Out-Null
if (-not $p.WaitForExit(5000)) { $falhas += "nao fechou quando pedi" }
Start-Sleep 1
"depois de fechar, ponteiro: $(Ponteiro)"; if ((Ponteiro) -ne $ponteiro0) { $falhas += "o ponteiro do Windows nao voltou ao fechar" }
"depois de fechar, barra do Windows: $(Barra), area livre: $(AreaLivre)"
if (-not (Barra)) { $falhas += "a barra do Windows nao voltou ao fechar" }

$aj = "$env:LOCALAPPDATA\Cais\ajustes.txt"
(Get-Content $aj -Encoding utf8) -replace "dock_esconder = .*", "dock_esconder = nunca" -replace "dock_lado = .*", "dock_lado = esquerda" -replace "cursor_brincar = .*", "cursor_brincar = sim" -replace "cursor_espera = .*", "cursor_espera = 2" | Set-Content $aj -Encoding utf8
$p = Start-Process $Exe -PassThru; [M]::SetCursorPos(560, 380) | Out-Null; Start-Sleep 5
"aberto de novo com a dock fixa na esquerda, barra do Windows: $(Barra), area livre: $(AreaLivre)"
if ((AreaLivre)[0] -ne 76) { $falhas += "a dock fixa na esquerda nao guardou o lugar dela" }
# o ponteiro sozinho brinca; com o mouse mexido, volta na hora
"ponteiro brincando: $(Ponteiro)"; $q = Get-Process -Id $p.Id; $antes = $q.TotalProcessorTime.TotalMilliseconds; $ini = Get-Date
$tira = New-Object System.Drawing.Bitmap 1920, 960; $gt = [System.Drawing.Graphics]::FromImage($tira)
0..31 | ForEach-Object { $gt.CopyFromScreen(440, 250, ($_ % 8) * 240, [math]::Floor($_ / 8) * 240, (New-Object System.Drawing.Size 240, 240)); Start-Sleep -Milliseconds 420 }
$q.Refresh(); "processador brincando: $([math]::Round(($q.TotalProcessorTime.TotalMilliseconds - $antes) / ((Get-Date) - $ini).TotalSeconds)) ms por segundo"
$gt.Dispose(); $m = New-Object System.IO.MemoryStream; $tira.Save($m, [System.Drawing.Imaging.ImageFormat]::Jpeg); $b64 = [Convert]::ToBase64String($m.ToArray())
for ($k = 0; $k -lt $b64.Length; $k += 4000) { Write-Host "FOTO|zb-brincadeiras|$($b64.Substring($k, [math]::Min(4000, $b64.Length - $k)))" }; $tira.Dispose()
$brincando = Ponteiro; [M]::SetCursorPos(600, 400) | Out-Null; Start-Sleep -Milliseconds 700; $voltou = Ponteiro
"ponteiro brincando: $brincando, depois de mexer: $voltou"
if ($brincando -eq $voltou) { $falhas += "o ponteiro nao brincou, ou nao voltou" }
Start-Sleep 4; "brincando de novo: $(Ponteiro)"
Stop-Process -Id $p.Id -Force; Start-Sleep 2
"depois de derrubar o app, ponteiro: $(Ponteiro)"; if ((Ponteiro) -ne $ponteiro0) { $falhas += "o ponteiro do Windows nao voltou quando o app foi derrubado" }
"depois de derrubar o app, barra do Windows: $(Barra), area livre: $(AreaLivre)"
if (-not (Barra)) { $falhas += "a barra do Windows nao voltou quando o app foi derrubado" }
Foto "9-depois"
if (Get-Process cais -ErrorAction SilentlyContinue) { $falhas += "sobrou um processo do Cais" }

# o assistente inteiro, com um Claude de mentira nesta maquina
$demo = "target\rapido\cais.exe"; $reg = "$env:TEMP\faro.log"; Remove-Item $reg, $cofre -ErrorAction SilentlyContinue
$sv = Start-Process python -ArgumentList "testes\servidor.py", "8123", $reg -PassThru -WindowStyle Hidden; Start-Sleep 2
(Get-Content $aj -Encoding utf8) -replace "^faro = .*", "faro = sim" -replace "^cursor_brincar = .*", "cursor_brincar = nao" -replace "^faro_lugar = .*", "faro_lugar = sim direita 74.0 baixo 0.0" -replace "^dock_lado = .*", "dock_lado = baixo" | Set-Content $aj -Encoding utf8
$env:CAIS_SERVIDOR = "127.0.0.1:8123"; "" | Set-Content "target\rapido\diagnostico.txt"
$p = Start-Process $demo -PassThru; Start-Sleep 9
function Permitir { $b = Balao; Clique ($b.l + 331) ($b.b - 85) }
function Pergunta($t) { if (-not (Balao).v) { $f = DoFaro "Faro"; Clique $f.x $f.y; Start-Sleep 1 }; $b = Balao; Clique ($b.l + 150) ($b.b - 32); Escreve $t; Tecla 0x0D }
$f1 = DoFaro "Faro"; Clique $f1.x $f1.y; Start-Sleep 1; [System.Windows.Forms.Clipboard]::SetText($chave); $b = Balao; Clique ($b.l + 70) ($b.t + 157); Start-Sleep 1
Pergunta "ABRE O NOTEPAD"; Start-Sleep -Milliseconds 700; Foto "zx-faro-1-pensando"; Start-Sleep 7; Foto "zx-faro-2-abriu"
$np = Get-Process | Where-Object { $_.ProcessName -like "*notepad*" }; "o Faro abriu o Bloco de Notas: $([bool]$np)"; if (-not $np) { $falhas += "o Faro nao abriu o Bloco de Notas" }
Pergunta "FECHA O NOTEPAD"; Start-Sleep 5; Foto "zx-faro-3-pergunta"
if (-not (Get-Process | Where-Object { $_.ProcessName -like "*notepad*" })) { $falhas += "o Faro fechou uma janela sem pedir" }
Permitir; Start-Sleep 5; Foto "zx-faro-4-fechou"
if (Get-Process | Where-Object { $_.ProcessName -like "*notepad*" }) { $falhas += "o Faro nao fechou a janela depois do sim" }
Pergunta "OLHA A TELA"; Start-Sleep 4; Permitir; Start-Sleep 6; Foto "zx-faro-5-tela"
Pergunta "O QUE OCUPA ESPACO"; Start-Sleep 6; Foto "zx-faro-5-espaco"
Pergunta "CONTA DO FAROL"; Start-Sleep -Milliseconds 500; Clique 60 200; Start-Sleep 4; Foto "zx-faro-6-recado"
Pergunta "ME LEMBRA"; Start-Sleep 4; Clique 60 200; Start-Sleep 9; Foto "zx-faro-7-lembrete"
# em tela cheia ele sai de vista
$fm = New-Object System.Windows.Forms.Form; $fm.FormBorderStyle = "None"; $fm.StartPosition = "Manual"; $fm.Bounds = $tela; $fm.BackColor = "DarkGreen"; $fm.Show(); $fm.Activate(); 1..10 | ForEach-Object { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
Clique 400 300; 1..20 | ForEach-Object { [System.Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 100 }
"Faro em tela cheia: $((DoFaro 'Faro').v), balao $((DoFaro 'balao do Faro').v)"; if ((DoFaro "Faro").v) { $falhas += "o Faro ficou por cima de uma tela cheia" }
$fm.Close(); $fm.Dispose(); [System.Windows.Forms.Application]::DoEvents(); Start-Sleep 3; "e depois: $((DoFaro 'Faro').v)"; if (-not (DoFaro "Faro").v) { $falhas += "o Faro nao voltou depois da tela cheia" }
# com uma janela por cima, ele so espia
$n = Start-Process notepad -PassThru; Start-Sleep 3; $nb = Janela "*notepad*"; [F]::ShowWindow($nb, 3) | Out-Null; Mover 300 300; Start-Sleep 3; Foto "zx-faro-8-espia"
Get-Process | Where-Object { $_.ProcessName -like "*notepad*" } | Stop-Process -Force; Start-Sleep 2
# sem ele, a conversa e na ilha, e a resposta que chega depois sai como notificacao
$f1 = DoFaro "Faro"; Clique $f1.x $f1.y "d"; $mn = [M]::FindWindow("CaisMenu", [NullString]::Value); $q = New-Object M+R; [M]::GetWindowRect($mn, [ref]$q) | Out-Null; Clique ([int](($q.l + $q.r) / 2)) ($q.b - 34 - 21); Start-Sleep 1
"Faro tirado pelo menu: $((DoFaro 'Faro').h -eq 0)"; if ((DoFaro "Faro").h -ne 0) { $falhas += "o menu nao tirou o Faro da tela" }
[F]::keybd_event(0x11, 0, 0, 0); [F]::keybd_event(0x10, 0, 0, 0); Tecla 0x20 60; [F]::keybd_event(0x10, 0, 2, 0); [F]::keybd_event(0x11, 0, 2, 0); Start-Sleep 2; Foto "zy-ilha-1-atalho"
Escreve "CONTA DE NOVO"; Tecla 0x0D; Start-Sleep -Milliseconds 600; Clique 60 200; Start-Sleep 5; Foto "zy-ilha-2-resposta"
"processador da versao de teste: $([math]::Round((Get-Process -Id $p.Id).TotalProcessorTime.TotalSeconds, 1)) s no total, memoria $([math]::Round((Get-Process -Id $p.Id).PrivateMemorySize64 / 1MB, 1)) MB"
"--- o que o Claude de mentira recebeu"; $rg = Get-Content $reg -Encoding utf8; $rg
$j = $rg | ForEach-Object { $_ | ConvertFrom-Json }
if (-not ($j | Where-Object { $_.fotos.Count -and $_.fotos[0] -gt 20000 })) { $falhas += "a foto da tela nao foi junto" } else {
  $b64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes("$reg.jpg")); for ($k = 0; $k -lt $b64.Length; $k += 4000) { Write-Host "FOTO|zz-o-que-o-claude-viu|$($b64.Substring($k, [math]::Min(4000, $b64.Length - $k)))" }
}
if (-not ($rg | Select-String "Total: ")) { $falhas += "o Faro nao mediu a pasta" }
if ($j | Where-Object { $_.fotos.Count -gt 1 }) { $falhas += "uma foto antiga foi mandada de novo" }
if (-not ($j | Where-Object { $_.tipos -contains "tool_result" -and $_.tipos -contains "thinking" })) { $falhas += "o pensamento nao voltou junto com o resultado da ferramenta" }
if ($j | Where-Object { @($_.tipos | Where-Object { $_ -eq "thinking" }).Count -gt 1 }) { $falhas += "um pensamento antigo foi mandado de novo" }
"--- diario da versao de teste"; Get-Content "target\rapido\diagnostico.txt" -Encoding utf8 | Select-String "claude|Faro" | Select-Object -Last 10 | ForEach-Object { $_.Line }
[F]::PostMessage([M]::FindWindow("CaisCentral", "Cais"), 0x10, 0, 0) | Out-Null; if (-not $p.WaitForExit(5000)) { $falhas += "a versao de teste nao fechou" ; Stop-Process -Id $p.Id -Force }
Stop-Process -Id $sv.Id -Force -ErrorAction SilentlyContinue; Remove-Item $cofre -ErrorAction SilentlyContinue; Remove-Item Env:CAIS_SERVIDOR
# o menu do botao direito em Arquivos: aparece o do Cais, e apagar por ele apaga mesmo
$dm = "$env:TEMP\so-um"; New-Item -ItemType Directory -Force $dm | Out-Null; "oi" | Set-Content "$dm\texto.txt"
$ja = Start-Process $Exe "--arquivos", $dm -PassThru; Start-Sleep 6; [M]::GetWindowRect([M]::FindWindow("CaisArquivos", [NullString]::Value), [ref]$r) | Out-Null
Clique ($r.l + 282) ($r.t + 104) "d"; Start-Sleep 1; $v = [M]::FindWindow("CaisMenuJanela", [NullString]::Value) -ne [IntPtr]::Zero; "menu do Cais em Arquivos: $v"; Foto "zz-menu"; if (-not $v) { $falhas += "o menu do Cais nao apareceu em Arquivos" }
Tecla 0x44; Start-Sleep 2; $v = Test-Path "$dm\texto.txt"; "apagado pelo menu: $(-not $v)"; if ($v) { $falhas += "apagar pelo menu nao apagou" }
Stop-Process -Id $ja.Id -Force -ErrorAction SilentlyContinue
# um programa pede onde salvar: a janela do Cais entra no lugar, e o nome digitado nela chega ao programa
@'
param($Pasta, $Saida)
Add-Type -AssemblyName System.Windows.Forms
$x = New-Object System.Windows.Forms.SaveFileDialog -Property @{ InitialDirectory = $Pasta; Filter = "Imagem PNG (*.png)|*.png|Tudo (*.*)|*.*"; FileName = "antigo" }
"$($x.ShowDialog()) : $($x.FileName)" | Set-Content $Saida
'@ | Set-Content "$env:TEMP\pede.ps1"
Remove-Item "$env:TEMP\pediu.txt" -ErrorAction SilentlyContinue
# antes, a barra de musica: aparece, manda tocar, e o Cais segue respondendo (sem placa de som a musica nao toca, e tudo bem)
$mus = [Environment]::GetFolderPath("MyMusic"); New-Item -ItemType Directory -Force $mus | Out-Null
$onda = New-Object byte[] 88244; $m = New-Object IO.BinaryWriter (New-Object IO.MemoryStream (, $onda)); $m.Write([Text.Encoding]::ASCII.GetBytes("RIFF")); $m.Write([int]88236); $m.Write([Text.Encoding]::ASCII.GetBytes("WAVEfmt ")); $m.Write([int]16); $m.Write([int16]1); $m.Write([int16]1); $m.Write([int]44100); $m.Write([int]88200); $m.Write([int16]2); $m.Write([int16]16); $m.Write([Text.Encoding]::ASCII.GetBytes("data")); $m.Write([int]88200); $m.Flush(); [IO.File]::WriteAllBytes("$mus\teste.wav", $onda)
"barra_de_musica = sim" | Add-Content "$env:LOCALAPPDATA\Cais\ajustes.txt" -Encoding utf8
$pc = Start-Process $Exe -PassThru; Start-Sleep 7
$hm = [M]::FindWindow("CaisMusica", [NullString]::Value); "barra de musica: $($hm -ne [IntPtr]::Zero)"; if ($hm -eq [IntPtr]::Zero) { $falhas += "a barra de musica nao apareceu" }
[M]::GetWindowRect($hm, [ref]$r) | Out-Null; Clique ($r.l + 162) ($r.t + 237); Start-Sleep 3; Foto "zz-musica"
$pc.Refresh(); "respondendo com musica: $($pc.Responding)"; if (-not $pc.Responding) { $falhas += "o Cais travou ao tocar" }
$pd = Start-Process pwsh -ArgumentList "-NoProfile", "-STA", "-WindowStyle", "Hidden", "-File", "$env:TEMP\pede.ps1", $dm, "$env:TEMP\pediu.txt" -PassThru; Start-Sleep 9
$v = [M]::FindWindow("CaisArquivos", [NullString]::Value) -ne [IntPtr]::Zero; "a do Cais no lugar da de salvar: $v"; Foto "zz-salvar"; if (-not $v) { $falhas += "a janela de salvar do Cais nao apareceu" }
foreach ($c in 0x4E, 0x4F, 0x56, 0x4F, 0x0D) { Tecla $c; Start-Sleep -Milliseconds 120 }; Start-Sleep 3
$v = if (Test-Path "$env:TEMP\pediu.txt") { Get-Content "$env:TEMP\pediu.txt" } else { "nada" }; "o programa recebeu: $v"; if ($v -notmatch "novo\.png$") { $falhas += "o nome escolhido no Cais nao chegou ao programa" }
Stop-Process -Id $pd.Id -Force -ErrorAction SilentlyContinue; [F]::PostMessage([M]::FindWindow("CaisCentral", "Cais"), 0x10, 0, 0) | Out-Null; if (-not $pc.WaitForExit(5000)) { Stop-Process -Id $pc.Id -Force }
"--- ajustes"; Get-Content "$env:LOCALAPPDATA\Cais\ajustes.txt" -Encoding utf8
"--- diario"; Get-Content "$env:LOCALAPPDATA\Cais\cais.log" -Encoding utf8
if ($falhas) { throw ($falhas -join "; ") }
"tudo certo"
