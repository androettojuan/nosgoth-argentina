# Levanta todo el servidor privado de Nosgoth en esta PC: emulador del backend + servidor dedicado del juego.
# Además intenta abrir solo los puertos del router (UPnP) y arma Nosgoth-para-amigos.zip con la IP ya cargada.
# Uso:  powershell -ExecutionPolicy Bypass -File iniciar-servidor.ps1 [-IP 100.x.x.x] [-Puerto 3000] [-SinRouter] [-CerrarPuertos]
#   -IP: la dirección con la que te ven tus amigos. Si no se pasa, se elige sola:
#        Tailscale (100.x) > IP pública abierta por UPnP > red local.
#   -SinRouter: no tocar el router.   -CerrarPuertos: borra del router los puertos abiertos y sale.
#   -SinPublicar: no subir la IP a la página (servidor.txt en GitHub).
param([string]$IP = '', [int]$Puerto = 3000, [string]$Juego = 'D:\Juegos\SteamLibrary\steamapps\common\nosgoth',
      [switch]$SinRouter, [switch]$CerrarPuertos, [switch]$SinPublicar)
$ErrorActionPreference = 'Stop'

$puertosTcp = @(80, $Puerto, 10455)
$puertosUdp = @(7777, 27015)
$nombreRegla = 'Nosgoth privado'

# ¿La IP es privada / no alcanzable desde internet? (red local, CGNAT del proveedor, Tailscale)
function Test-IpPrivada([string]$ip) {
    return $ip -match '^(10\.|127\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.|100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.|169\.254\.)'
}

# Habla directo con el router por UPnP (herramientas\upnp.js). No usa el servicio de Windows, que no ve el router
# cuando la red estÃ¡ marcada como "pÃºblica". Devuelve las lÃ­neas del resultado (OK/ERROR/IP-EXTERNA/SIN-UPNP).
function Invoke-Upnp([string]$accion, [string]$ip) {
    if (-not (Get-Command node -ErrorAction SilentlyContinue) -or -not $ip) { return @('SIN-UPNP') }
    $lista = @($puertosTcp | ForEach-Object { "TCP:$_" }) + @($puertosUdp | ForEach-Object { "UDP:$_" })
    return @(& node (Join-Path $PSScriptRoot 'herramientas\upnp.js') $accion $ip @lista 2>$null)
}
if ($CerrarPuertos) {
    $ipC = (Get-NetIPConfiguration -ErrorAction SilentlyContinue | Where-Object { $_.IPv4DefaultGateway } | Select-Object -First 1).IPv4Address.IPAddress
    $r = Invoke-Upnp 'cerrar' $ipC
    if ($r -contains 'SIN-UPNP') { Write-Host 'No encontrÃ© un router con UPnP.' -ForegroundColor Yellow; exit 0 }
    Write-Host 'Puertos de Nosgoth cerrados en el router.' -ForegroundColor Green
    exit 0
}
if (-not (Get-Command node -ErrorAction SilentlyContinue)) {
    Write-Host 'Falta Node.js (https://nodejs.org).' -ForegroundColor Red
    exit 1
}

# IPs de esta PC: la de la red de la casa y, si hay, la de Tailscale.
$ips = @(Get-NetIPAddress -AddressFamily IPv4 -ErrorAction SilentlyContinue |
    Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' -and $_.InterfaceAlias -notlike 'vEthernet*' } |
    Select-Object -ExpandProperty IPAddress)
$ipTailscale = $ips | Where-Object { $_ -match '^100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.' } | Select-Object -First 1
$ipLocal = (Get-NetIPConfiguration -ErrorAction SilentlyContinue | Where-Object { $_.IPv4DefaultGateway } |
    ForEach-Object { $_.IPv4Address.IPAddress } | Select-Object -First 1)
if (-not $ipLocal) { $ipLocal = $ips | Where-Object { $_ -like '192.168.*' -or $_ -like '10.*' } | Select-Object -First 1 }

# Router: abrir los puertos por UPnP y averiguar la IP pública.
$ipPublica = $null
if (-not $SinRouter -and -not $IP -and -not $ipTailscale -and $ipLocal) {
    Write-Host 'Abriendo los puertos en el router (UPnP)...'
    $r = @(Invoke-Upnp 'abrir' $ipLocal)
    if ($r -contains 'SIN-UPNP' -or -not $r) {
        Write-Host '  El router no tiene UPnP activado. Activalo en su configuraciÃ³n, abrÃ­ los puertos a mano' -ForegroundColor Yellow
        Write-Host '  (TCP 80, 3000, 10455 y UDP 7777, 27015 hacia esta PC) o usen Tailscale.' -ForegroundColor Yellow
    } else {
        $ok = @($r | Where-Object { $_ -like 'OK *' }).Count
        $ext = ($r | Where-Object { $_ -like 'IP-EXTERNA *' } | Select-Object -First 1) -replace '^IP-EXTERNA\s*', ''
        if ($ext -match '^\d+\.\d+\.\d+\.\d+$') { $ipPublica = $ext }
        if ($ok -eq 5) { Write-Host "  Puertos abiertos en el router ($ok/5)." -ForegroundColor Green }
        else { Write-Host "  El router aceptÃ³ $ok de 5 puertos." -ForegroundColor Yellow }
        if ($ipPublica -and (Test-IpPrivada $ipPublica)) {
            Write-Host "  Pero el router recibe la IP $ipPublica, que no es pÃºblica: tu proveedor de internet (o un segundo" -ForegroundColor Yellow
            Write-Host '  router) estÃ¡ en el medio y desde afuera no se llega. Usen Tailscale (ver LEEME.md).' -ForegroundColor Yellow
            $ipPublica = $null
        }
    }
}
# Sin UPnP (puertos abiertos a mano en el router): averiguar la IP pública preguntándole a internet.
if (-not $SinRouter -and -not $IP -and -not $ipTailscale -and -not $ipPublica) {
    try {
        $r = (Invoke-RestMethod -TimeoutSec 5 -Uri 'https://api.ipify.org').ToString().Trim()
        if ($r -match '^\d+\.\d+\.\d+\.\d+$' -and -not (Test-IpPrivada $r)) {
            $ipPublica = $r
            Write-Host "  IP pública: $ipPublica (los puertos tienen que estar abiertos en el router hacia $ipLocal)." -ForegroundColor Cyan
        }
    } catch { Write-Host '  No pude averiguar la IP pública; queda la de la casa.' -ForegroundColor Yellow }
}

if (-not $IP) {
    if ($ipTailscale) { $IP = $ipTailscale }
    elseif ($ipPublica) { $IP = $ipPublica }
    else { $IP = $ipLocal }
}
if (-not $IP) { $IP = $ips | Select-Object -First 1 }

# Publicar la IP en la página (servidor.txt del repositorio, que GitHub Pages sirve): Jugar.bat la lee de ahí.
# Sólo IPs públicas, y sólo si cambió. -SinPublicar lo evita.
if (-not $SinPublicar -and $IP -and -not (Test-IpPrivada $IP) -and (Test-Path (Join-Path $PSScriptRoot '.git')) -and (Get-Command git -ErrorAction SilentlyContinue)) {
    $archivoIp = Join-Path $PSScriptRoot 'servidor.txt'
    $anterior = if (Test-Path $archivoIp) { (Get-Content $archivoIp -Raw).Trim() } else { '' }
    if ($anterior -ne $IP) {
        Set-Content -Path $archivoIp -Value $IP -Encoding ascii
        Push-Location $PSScriptRoot
        try {
            git add servidor.txt 2>&1 | Out-Null
            git commit -m "Servidor: IP actualizada" servidor.txt 2>&1 | Out-Null
            git push 2>&1 | Out-Null
            if ($LASTEXITCODE -eq 0) { Write-Host "IP publicada en la página ($IP). Tarda 1-2 minutos en verse." -ForegroundColor Green }
            else { Write-Host 'No pude publicar la IP nueva en GitHub (¿sin internet o sin sesión de gh?).' -ForegroundColor Yellow }
        } finally { Pop-Location }
    }
}

# Firewall de Windows: hace falta permitir la entrada (sólo se puede como administrador).
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not (Get-NetFirewallRule -DisplayName 'Nosgoth privado (TCP)' -ErrorAction SilentlyContinue)) {
    if ($admin) {
        New-NetFirewallRule -DisplayName 'Nosgoth privado (TCP)' -Direction Inbound -Protocol TCP -LocalPort $puertosTcp -Action Allow | Out-Null
        New-NetFirewallRule -DisplayName 'Nosgoth privado (UDP)' -Direction Inbound -Protocol UDP -LocalPort $puertosUdp -Action Allow | Out-Null
        Write-Host 'Reglas de firewall creadas (TCP 80, 3000, 10455; UDP 7777, 27015).' -ForegroundColor Green
    } else {
        Write-Host 'Aviso: faltan las reglas del firewall. Ejecutá Servidor.bat UNA vez como administrador para crearlas.' -ForegroundColor Yellow
    }
}

# Paquete para los amigos: el lanzador con la IP ya puesta (no tienen que escribir nada).
$zip = Join-Path $PSScriptRoot 'Nosgoth-para-amigos.zip'
$tmp = Join-Path $env:TEMP ('nosgoth-amigos-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory $tmp | Out-Null
foreach ($f in 'Jugar.bat', 'jugar.ps1', 'puente.ps1', 'parche-cliente.txt') { Copy-Item (Join-Path $PSScriptRoot $f) $tmp }
Set-Content -Path (Join-Path $tmp 'servidor.txt') -Value (@($IP, $ipLocal) | Where-Object { $_ } | Select-Object -Unique) -Encoding ascii
$leeme = @"
NOSGOTH - SERVIDOR PRIVADO

1. Tené Nosgoth instalado en Steam y Steam abierto.
2. Descomprimí esta carpeta donde quieras y hacé doble clic en Jugar.bat.
   La primera vez parchea el juego (guarda copia .original) y te deja un acceso
   directo "Nosgoth privado" en el escritorio para las próximas veces.
3. Si dice que el servidor no responde: avisale a quien aloja que abra su
   Servidor.bat. Si su IP cambió, te tiene que pasar este zip de nuevo.

Servidor: $IP
"@
Set-Content -Path (Join-Path $tmp 'LEEME.txt') -Value $leeme -Encoding utf8
Compress-Archive -Force -Path (Join-Path $tmp '*') -DestinationPath $zip
Remove-Item -Recurse -Force $tmp

# Emulador del backend (ventana aparte; cerrarla apaga el servidor).
Get-Process NosgothServidor -ErrorAction SilentlyContinue | Stop-Process -Force
$env:PUERTO = "$Puerto"
$env:HOST = '::'
$env:IP_SERVIDOR_JUEGO = $IP
$env:IP_LOCAL = $ipLocal
Start-Process node -ArgumentList "`"$(Join-Path $PSScriptRoot 'servidor\server.js')`"" -WorkingDirectory (Join-Path $PSScriptRoot 'servidor')
$listo = $false
for ($i = 0; $i -lt 30 -and -not $listo; $i++) {
    Start-Sleep 1
    try { Invoke-WebRequest -UseBasicParsing -TimeoutSec 2 -Uri "http://127.0.0.1:$Puerto/__admin/estado" | Out-Null; $listo = $true } catch { }
}
if (-not $listo) { Write-Host 'El emulador no arrancó (mirá su ventana).' -ForegroundColor Red; exit 1 }
Write-Host 'Emulador listo.' -ForegroundColor Green

# Servidor dedicado (NosgothServidor.exe) + parche del script de acceso en memoria (necesita Python).
& (Join-Path $PSScriptRoot 'herramientas\iniciar-dedicado.ps1') -Juego $Juego -Emulador "http://127.0.0.1:$Puerto"

Write-Host ''
Write-Host '=================================================================' -ForegroundColor Green
Write-Host " Servidor listo. IP para tus amigos: $IP" -ForegroundColor Green
if ($IP -eq $ipLocal) { Write-Host '   (es la IP de tu casa: sirve sólo para amigos conectados a tu misma red)' -ForegroundColor Yellow }
Write-Host " Mandales este archivo:  $zip"
Write-Host '   Ellos lo descomprimen y abren Jugar.bat. Nada más.'
Write-Host ' Vos jugás desde esta PC con Jugar.bat.'
Write-Host ' Para apagar: cerrá la ventana de node.'
Write-Host '=================================================================' -ForegroundColor Green
