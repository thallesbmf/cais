# Teste curto do que esta sendo feito agora: o Windows+Tab.
param([string]$Exe = "target\rapido\cais.exe")
$ErrorActionPreference = "Continue"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Text; using System.Runtime.InteropServices;
public static class F {
  public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, int d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr d, int x, int y, int w, int a, uint f);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern bool SystemParametersInfo(uint a, uint b, string r, uint f);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  public static string Classe(IntPtr h) { var s = new StringBuilder(200); GetClassName(h, s, 200); return s.ToString(); }
  public static string Titulo(IntPtr h) { var s = new StringBuilder(200); GetWindowText(h, s, 200); return s.ToString(); }
}
"@
[F]::SetProcessDPIAware() | Out-Null
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force; Start-Sleep 3 } catch { "sem mudar a tela: $_" }
$tela = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; "tela: $tela"
$cod = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq "image/jpeg"
function Mandar($i, $n, $q = 86L) {
  $m = New-Object System.IO.MemoryStream; $p = New-Object System.Drawing.Imaging.EncoderParameters 1
  $p.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), $q
  $i.Save($m, $cod, $p); $b64 = [Convert]::ToBase64String($m.ToArray())
  for ($k = 0; $k -lt $b64.Length; $k += 4000) { Write-Host "FOTO|$n|$($b64.Substring($k, [math]::Min(4000, $b64.Length - $k)))" }
}
function Captura { $i = New-Object System.Drawing.Bitmap $tela.Width, $tela.Height; $g = [System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen($tela.Location, [System.Drawing.Point]::Empty, $tela.Size); $g.Dispose(); $i }
function Foto($n) { $i = Captura; Mandar $i $n; $i.Dispose() }
# varias fotos seguidas, em uma folha so
function Filme($n, $quantas = 12) {
  $v = 1..$quantas | ForEach-Object { Captura }; $w = 640; $h = [int](640 * $tela.Height / $tela.Width)
  $o = New-Object System.Drawing.Bitmap ($w * 4), ($h * [math]::Ceiling($quantas / 4)); $g = [System.Drawing.Graphics]::FromImage($o)
  0..($quantas - 1) | ForEach-Object { $g.DrawImage($v[$_], ($_ % 4) * $w, [math]::Floor($_ / 4) * $h, $w, $h); $v[$_].Dispose() }; $g.Dispose(); Mandar $o $n 78L; $o.Dispose()
}
function Segura($k) { [F]::keybd_event($k, 0, 0, 0); Start-Sleep -Milliseconds 40 }
function Solta($k) { [F]::keybd_event($k, 0, 2, 0) }
function Tecla($k, $ms = 40) { [F]::keybd_event($k, 0, 0, 0); Start-Sleep -Milliseconds $ms; [F]::keybd_event($k, 0, 2, 0) }
function Frente { [F]::Titulo([F]::GetForegroundWindow()) }
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 2
Set-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize" EnableTransparency 1 -Type DWord
New-Item -ItemType Directory -Force "$env:LOCALAPPDATA\Cais" | Out-Null
"cursor_brincar = nao`nbotoes = sim`nbotoes_ordem = mac`nmedidores = nao`nbarra_de_musica = nao`ngesto_na_camera = nao`nwhatsapp = sim`nnotas_tempo = 12`narquivos = sim`ndock_esconder = nunca" | Set-Content "$env:LOCALAPPDATA\Cais\ajustes.txt" -Encoding utf8
$env:CAIS_TESTE = 1
$dia = "$(Split-Path (Resolve-Path $Exe))\diagnostico.txt"; "" | Set-Content $dia
$env:CAIS_ZAP_PRESO = "1"
$env:CAIS_ZAP_TESTE = "1"
$p = Start-Process $Exe -PassThru; Start-Sleep 7
function Vai($x, $y) { [F]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -Milliseconds 120; [F]::SetCursorPos($x + 1, $y) | Out-Null; Start-Sleep -Milliseconds 300 }
function Clica($x, $y, $b = 2) { Vai $x $y; [F]::mouse_event($b, 0, 0, 0, 0); Start-Sleep -Milliseconds 70; [F]::mouse_event($b * 2, 0, 0, 0, 0); Start-Sleep -Milliseconds 700 }
function Escreve($t) { foreach ($c in $t.ToUpper().ToCharArray()) { Tecla ([byte][char]$c) 30; Start-Sleep -Milliseconds 40 } }
function Onde($c) { $h = [F]::FindWindow($c, [NullString]::Value); $r = New-Object F+R; [F]::GetWindowRect($h, [ref]$r) | Out-Null; $r }
function Pedaco($n, $x, $y, $w, $h) { $i = New-Object System.Drawing.Bitmap $w, $h; $g = [System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen($x, $y, 0, 0, (New-Object System.Drawing.Size $w, $h)); $g.Dispose(); Mandar $i $n 90L; $i.Dispose() }
function P($n, $x = 360, $y = 0, $w = 1200, $h = 900) { Pedaco $n $x $y $w $h }
function Filhos { $c = Get-CimInstance Win32_Process; $z = $c | Where-Object { $_.CommandLine -match "--zap" }; $w = $c | Where-Object { $_.Name -eq "msedgewebview2.exe" -and $_.CommandLine -match "Cais" }; $m = (@($z) + @($w) | Where-Object { $_ } | ForEach-Object { (Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue).PrivateMemorySize64 } | Measure-Object -Sum).Sum; "processos: janela $(@($z | Where-Object { $_ }).Count), navegador $(@($w | Where-Object { $_ }).Count), $([int]($m / 1MB)) MB" }
function Fecha { [F]::PostMessage([F]::FindWindow("CaisCentral", "Cais"), 0x10, 0, 0) | Out-Null; "fechou: $($p.WaitForExit(6000))" }
Vai 900 760; Foto "a0-tela"; Filhos
Clica 960 14 8; Start-Sleep 1; Clica 960 70; Start-Sleep 1; Clica 1210 230; Start-Sleep 1; Clica 1019 70; Start-Sleep 1; P "a1-widgets"; Clica 300 880; Start-Sleep 1
$zx = 1072; $apaga = 699
Clica $zx 14; Start-Sleep 11; "na frente: $(Frente)"; $h = [F]::FindWindow("CaisWhatsApp", [NullString]::Value); [F]::PostMessage($h, 0x10, 0, 0) | Out-Null
$sp = [F]::FindWindow("#32770", "System Properties"); if ($sp -ne [IntPtr]::Zero) { [F]::PostMessage($sp, 0x10, 0, 0) | Out-Null }
Start-Sleep 7; P "b0-nota" 560 0 800 200; Clica 900 34; Start-Sleep 2; "depois do clique na nota: $(Frente)"; Foto "c0-aberta"; [F]::PostMessage($h, 0x10, 0, 0) | Out-Null; Start-Sleep 16; Foto "c1-outro-caminho"; Filhos
$q = Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match "--zap" -or ($_.Name -eq "msedgewebview2.exe" -and $_.CommandLine -match "Cais") }; function Gasto { ($q | ForEach-Object { (Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue).TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum }; $a = Gasto; Start-Sleep 8; "escondida: $([int]((Gasto) - $a)) ms de processador em 8 s"
Clica 960 14 8; Start-Sleep 1; P "c2-ajustes"; Clica 1096 ($apaga); Start-Sleep 1; P "c3-certeza"; Clica 1096 ($apaga); Start-Sleep 9; P "c4-apagado"
"pasta ainda existe: $(Test-Path "$env:LOCALAPPDATA\Cais\whatsapp")"; Filhos
"ajustes: $((Get-Content "$env:LOCALAPPDATA\Cais\ajustes.txt" | Where-Object { $_ -match "whats" }) -join '; ')"
Fecha; Start-Sleep 2; Filhos
"--- log"; Get-Content "$env:LOCALAPPDATA\Cais\cais.log" -Encoding utf8 | Where-Object { $_ -match "whats|abriu|parou" } | Select-Object -Last 14
