# Cierra y vuelve a abrir el servidor dedicado de Nosgoth (NosgothServidor.exe) contra el emulador local.
# Escribe el PID en volcados\pid-servidor.txt. Log: Documentos\My Games\Nosgoth\BCMPGame\Logs\Servidor.log
param([int]$Puerto = 7777, [string]$Emulador = 'http://127.0.0.1:3000', [string]$Juego = 'D:\Juegos\SteamLibrary\steamapps\common\nosgoth')
$bin = Join-Path $Juego 'Binaries\Win32'
# Catálogo de ítems: sin TemplateCache_prodnet.sav el servidor carga 0 plantillas y rechaza todo el equipamiento.
$cache = Join-Path $Juego 'BCMPGame\Cache'
if (-not (Test-Path (Join-Path $cache 'TemplateCache_prodnet.sav'))) { Copy-Item (Join-Path $cache 'DefaultTemplateCache_prodnet.sav') (Join-Path $cache 'TemplateCache_prodnet.sav') }
Get-Process NosgothServidor -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 2
$s = Start-Process -FilePath "$bin\NosgothServidor.exe" -ArgumentList "server MPFrontEnd?game=BCMPGame.GameInfo_Lobby_K -port=$Puerto -unattended -log=Servidor.log -forcelogflush -phAddress=$Emulador" -WorkingDirectory $bin -PassThru -WindowStyle Minimized
$s.Id | Out-File -Encoding ascii (Join-Path $PSScriptRoot ('..' + [char]92 + 'volcados' + [char]92 + 'pid-servidor.txt'))
"servidor $($s.Id)"
# Parche en memoria del script de acceso (sin él, el dedicado expulsa a todos los jugadores al autenticarlos).
& py -3 (Join-Path $PSScriptRoot 'parchear-script.py') $s.Id 90 2>&1 | Select-Object -Last 1
