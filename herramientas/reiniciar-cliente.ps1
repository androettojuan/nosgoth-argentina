# Cierra el cliente de Nosgoth (no el servidor dedicado), lo vuelve a abrir contra el emulador local y lo trae al frente.
# Escribe el PID en volcados\pid-cliente.txt
$bin = 'D:\Juegos\SteamLibrary\steamapps\common\nosgoth\Binaries\Win32'
Get-Process Nosgoth -ErrorAction SilentlyContinue | Stop-Process -Force
# Caché de plantillas de ítems: el juego busca la local en BCMPGame\Cache y, si falta, no usa la que trae de fábrica.
$cache = Join-Path (Split-Path (Split-Path $bin)) 'BCMPGame\Cache'
if (-not (Test-Path "$cache\TemplateCache_prodnet.sav")) { Copy-Item "$cache\DefaultTemplateCache_prodnet.sav" "$cache\TemplateCache_prodnet.sav" }
Start-Sleep 2
$tok = (Get-Content "$env:APPDATA\nosgoth-revival\token.txt" -Raw).Trim()
$c = Start-Process -FilePath "$bin\Nosgoth.exe" -ArgumentList "-language=ENG -eims=`"$tok`" -phAddress=http://127.0.0.1:3000 -forcelogflush" -WorkingDirectory $bin -PassThru
$c.Id | Out-File -Encoding ascii (Join-Path $PSScriptRoot ('..' + [char]92 + 'volcados' + [char]92 + 'pid-cliente.txt'))
Start-Sleep 45
Add-Type -Namespace W -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c); [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);'
[W.U]::ShowWindow($c.MainWindowHandle, 9) | Out-Null
[W.U]::SetForegroundWindow($c.MainWindowHandle) | Out-Null
Start-Sleep 2
$c.Id | Out-File -Encoding ascii (Join-Path $PSScriptRoot '..\volcados\pid-cliente.txt')
"cliente $($c.Id)"
