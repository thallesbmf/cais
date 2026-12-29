# Manda uma notificacao de verdade, como um programa qualquer. Roda no PowerShell que vem com o Windows.
param([string]$Xml, [string]$Etiqueta = "", [switch]$Contar)
$quem = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
if ($Contar) { "na central do Windows: $([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory($quem).Count)"; return }
$d = New-Object Windows.Data.Xml.Dom.XmlDocument
$d.LoadXml((Get-Content $Xml -Raw -Encoding UTF8))
$t = New-Object Windows.UI.Notifications.ToastNotification $d
if ($Etiqueta) { $t.Tag = $Etiqueta; $t.Group = "teste" }
$n = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($quem)
"mandada; avisos do app: $($n.Setting)"
$n.Show($t)
