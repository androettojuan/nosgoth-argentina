# Cierra y vuelve a abrir el servidor dedicado de Nosgoth (NosgothServidor.exe) contra el emulador local.
# Escribe el PID en volcados\pid-servidor.txt. Log: Documentos\My Games\Nosgoth\BCMPGame\Logs\Servidor.log
param([int]$Puerto = 7777, [string]$Emulador = 'http://127.0.0.1:3000', [string]$Juego = 'D:\Juegos\SteamLibrary\steamapps\common\nosgoth')
$bin = Join-Path $Juego 'Binaries\Win32'
# Catálogo de ítems: sin TemplateCache_prodnet.sav el servidor carga 0 plantillas y rechaza todo el equipamiento.
$cache = Join-Path $Juego 'BCMPGame\Cache'
if (-not (Test-Path (Join-Path $cache 'TemplateCache_prodnet.sav'))) { Copy-Item (Join-Path $cache 'DefaultTemplateCache_prodnet.sav') (Join-Path $cache 'TemplateCache_prodnet.sav') }
# Steam tiene que estar abierto ANTES que el servidor: si no, "Steam Client API initialized 0", el servidor no se
# registra en el emulador y el juego dice "NoServers". (El juego abre Steam solo; el servidor dedicado no.)
if (-not (Get-Process steam -ErrorAction SilentlyContinue)) {
  Write-Host ' Abriendo Steam (hace falta para el servidor de partidas)...' -ForegroundColor Yellow
  Start-Process 'steam://open/main'
  $fin = (Get-Date).AddSeconds(90)
  while ((Get-Date) -lt $fin -and -not (Get-Process steamwebhelper -ErrorAction SilentlyContinue)) { Start-Sleep 2 }
  Start-Sleep 20
}
Get-Process NosgothServidor -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep 2
$s = Start-Process -FilePath "$bin\NosgothServidor.exe" -ArgumentList "server MPFrontEnd?game=BCMPGame.GameInfo_Lobby_K -port=$Puerto -unattended -log=Servidor.log -forcelogflush -phAddress=$Emulador" -WorkingDirectory $bin -PassThru -WindowStyle Minimized
$s.Id | Out-File -Encoding ascii (Join-Path $PSScriptRoot ('..' + [char]92 + 'volcados' + [char]92 + 'pid-servidor.txt'))
"servidor $($s.Id)"
# Parche en memoria del script de acceso (sin él, el dedicado expulsa a todos los jugadores al autenticarlos).
& py -3 (Join-Path $PSScriptRoot 'parchear-script.py') $s.Id 90 2>&1 | Select-Object -Last 1

# Comprobar que el servidor pudo hablar con Steam.
$log = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'My Games\Nosgoth\BCMPGame\Logs\Servidor.log'
$fin = (Get-Date).AddSeconds(40); $linea = $null
while ((Get-Date) -lt $fin -and -not $linea) { Start-Sleep 2; $linea = Select-String -Path $log -Pattern 'Steam Client API initialized (\d)' -ErrorAction SilentlyContinue | Select-Object -First 1 }
if ($linea -and $linea.Matches[0].Groups[1].Value -eq '0') {
  Write-Host ''
  Write-Host ' ATENCION: el servidor de partidas no pudo conectarse con Steam.' -ForegroundColor Red
  Write-Host ' Las partidas van a decir "NoServers". Abri Steam, espera a que inicie sesion' -ForegroundColor Red
  Write-Host ' y volve a abrir "Servidor Nosgoth".' -ForegroundColor Red
}