# Abre Nosgoth apuntando al servidor privado.
# Uso:  powershell -ExecutionPolicy Bypass -File jugar.ps1 [-Servidor 192.168.1.50] [-Puerto 3000]
# Sin -Servidor usa el último que se usó (o lo pregunta la primera vez).
param(
    [string]$Servidor = '',
    [int]$Puerto = 3000,
    [int]$PuertoAvatares = 80,
    [string]$Juego = '',
    [string]$UrlServidor = 'https://androettojuan.github.io/nosgoth-argentina/servidor.txt',
    [string]$Extra = ''   # argumentos extra para Nosgoth.exe (por ejemplo "-log")
)
$ErrorActionPreference = 'Stop'

function Find-Nosgoth {
    $candidatas = @()
    $steam = (Get-ItemProperty 'HKCU:\Software\Valve\Steam' -ErrorAction SilentlyContinue).SteamPath
    if ($steam) {
        $vdf = Join-Path $steam 'steamapps\libraryfolders.vdf'
        $candidatas += (Join-Path $steam 'steamapps\common\nosgoth')
        if (Test-Path $vdf) {
            Select-String -Path $vdf -Pattern '"path"\s+"([^"]+)"' | ForEach-Object {
                $p = $_.Matches[0].Groups[1].Value -replace '\\\\', '\'
                $candidatas += (Join-Path $p 'steamapps\common\nosgoth')
            }
        }
    }
    foreach ($c in $candidatas) {
        if (Test-Path (Join-Path $c 'Binaries\Win32\Nosgoth.exe')) { return $c }
    }
    return $null
}

if (-not $Juego) { $Juego = Find-Nosgoth }
if (-not $Juego -or -not (Test-Path (Join-Path $Juego 'Binaries\Win32\Nosgoth.exe'))) {
    Write-Host 'No encontré Nosgoth instalado. Instalalo desde Steam o pasá la carpeta con -Juego "D:\...\nosgoth".' -ForegroundColor Red
    exit 1
}
$bin = Join-Path $Juego 'Binaries\Win32'

# Steam tiene que estar abierto: el juego inicia sesión con tu cuenta de Steam.
if (-not (Get-Process steam -ErrorAction SilentlyContinue)) {
    Write-Host 'Abrí Steam primero y volvé a ejecutar esto.' -ForegroundColor Yellow
    exit 1
}

# Caché de plantillas de ítems (tienda e inventario): el juego busca la local y, si falta, no usa la de fábrica.
$cache = Join-Path $Juego 'BCMPGame\Cache'
if (-not (Test-Path (Join-Path $cache 'TemplateCache_prodnet.sav'))) {
    Copy-Item (Join-Path $cache 'DefaultTemplateCache_prodnet.sav') (Join-Path $cache 'TemplateCache_prodnet.sav')
}

# Sin el launcher de Steam, el juego necesita saber su AppID.
$appid = Join-Path $bin 'steam_appid.txt'
if (-not (Test-Path $appid)) { Set-Content -Path $appid -Value '200110' -Encoding ascii }

# Parche del juego (direcciones del servidor y arreglos de inicio de sesión). Se guarda copia .original.
if (Get-Process Nosgoth -ErrorAction SilentlyContinue) {
    Write-Host 'Nosgoth ya está abierto. Cerralo y volvé a ejecutar esto.' -ForegroundColor Yellow
    exit 1
}
$parche = Join-Path $PSScriptRoot 'parche-cliente.txt'
if (Test-Path $parche) {
    $lineas = Get-Content $parche | Where-Object { $_ -and -not $_.StartsWith('#') } | ForEach-Object { , ($_ -split ' ') }
    foreach ($archivo in ($lineas | ForEach-Object { $_[0] } | Select-Object -Unique)) {
        $ruta = Join-Path $bin $archivo
        $bytes = [System.IO.File]::ReadAllBytes($ruta)
        $aplicar = @(); $yaEsta = 0
        foreach ($l in ($lineas | Where-Object { $_[0] -eq $archivo })) {
            $off = [Convert]::ToInt32($l[1], 16)
            $orig = [byte[]] -split ($l[2] -replace '..', '0x$& ')
            $nuevo = [byte[]] -split ($l[3] -replace '..', '0x$& ')
            $actual = $bytes[$off..($off + $orig.Length - 1)]
            if (-not (Compare-Object $actual $nuevo -SyncWindow 0)) { $yaEsta++ }
            elseif (-not (Compare-Object $actual $orig -SyncWindow 0)) { $aplicar += , @($off, $nuevo) }
            else {
                Write-Host "No reconozco esta versión de $archivo (offset $($l[1])). ¿Steam lo actualizó o lo verificó?" -ForegroundColor Red
                exit 1
            }
        }
        if ($aplicar.Count) {
            if (-not (Test-Path "$ruta.original")) { Copy-Item $ruta "$ruta.original" }
            foreach ($a in $aplicar) { [Array]::Copy($a[1], 0, $bytes, $a[0], $a[1].Length) }
            [System.IO.File]::WriteAllBytes($ruta, $bytes)
            Write-Host "Parcheado $archivo ($($aplicar.Count) cambios; copia en $archivo.original)." -ForegroundColor Cyan
        }
    }
} else {
    Write-Host 'Falta parche-cliente.txt al lado de jugar.ps1.' -ForegroundColor Red
    exit 1
}

# Dirección del servidor: la que se pasó, la que viene en el zip (servidor.txt al lado de este script, una IP
# por línea: pública/Tailscale y la de la red de la casa), la última usada o la que escriba el jugador.
$dir = Join-Path $env:APPDATA 'nosgoth-revival'
New-Item -ItemType Directory -Force $dir | Out-Null
$srvFile = Join-Path $dir 'servidor.txt'
$incluido = Join-Path $PSScriptRoot 'servidor.txt'
$candidatos = @()
if ($Servidor) { $candidatos = @($Servidor) }
else {
    # Si el servidor corre en esta misma PC (quien aloja), se usa directo.
    $propio = Get-NetTCPConnection -LocalPort $Puerto -State Listen -ErrorAction SilentlyContinue |
        Where-Object { (Get-Process -Id $_.OwningProcess -ErrorAction SilentlyContinue).ProcessName -eq 'node' }
    if ($propio) { $candidatos += '127.0.0.1' }
    # La IP vigente se publica en la página del servidor (así, si cambia, nadie tiene que bajar nada de nuevo).
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $web = (Invoke-WebRequest -UseBasicParsing -TimeoutSec 6 -Uri $UrlServidor).Content.Trim()
        if ($web -match '^[\w.\-:]+$') { $candidatos += $web }
    } catch { }
    if (Test-Path $incluido) { $candidatos += @(Get-Content $incluido | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }
    if (Test-Path $srvFile) { $candidatos += (Get-Content $srvFile -Raw).Trim() }
    $candidatos = @($candidatos | Where-Object { $_ } | Select-Object -Unique)
}
if (-not $candidatos) {
    $r = (Read-Host 'IP del servidor (la que te pasó quien lo aloja; Enter = esta PC)').Trim()
    $candidatos = @($(if ($r) { $r } else { '127.0.0.1' }))
}

# ¿Responde el servidor? Se usa la primera dirección que conteste.
$Servidor = $null
foreach ($c in $candidatos) {
    Write-Host "Buscando el servidor en $c ..."
    try { Invoke-WebRequest -UseBasicParsing -TimeoutSec 4 -Uri "http://${c}:${Puerto}/__admin/estado" | Out-Null; $Servidor = $c; break } catch { }
}
if (-not $Servidor) {
    Write-Host "El servidor no responde ($($candidatos -join ', ')). Avisale a quien aloja que abra Servidor.bat;" -ForegroundColor Red
    Write-Host 'si ya está abierto, puede que su IP haya cambiado: pedile el zip de nuevo.' -ForegroundColor Red
    Write-Host '(Para probar otra IP a mano: jugar.ps1 -Servidor <IP>)'
    exit 1
}
Set-Content -Path $srvFile -Value $Servidor -Encoding ascii
$local = $Servidor -match '^(127\.|localhost$|::1$)'
$base = "http://${Servidor}:${Puerto}"

# Token propio de este jugador (se genera una vez y se reutiliza).
$tokFile = Join-Path $dir 'token.txt'
if (-not (Test-Path $tokFile)) { Set-Content -Path $tokFile -Value ([guid]::NewGuid().ToString('N')) -Encoding ascii }
$token = (Get-Content $tokFile -Raw).Trim()

# Acceso directo en el escritorio para las próximas veces (una sola vez).
try {
    $acceso = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Nosgoth privado.lnk'
    if (-not (Test-Path $acceso)) {
        $sh = New-Object -ComObject WScript.Shell
        $lnk = $sh.CreateShortcut($acceso)
        $lnk.TargetPath = Join-Path $PSScriptRoot 'Jugar.bat'
        $lnk.WorkingDirectory = $PSScriptRoot
        $lnk.IconLocation = (Join-Path $bin 'Nosgoth.exe') + ',0'
        $lnk.WindowStyle = 1
        $lnk.Save()
        Write-Host 'Acceso directo "Nosgoth privado" creado en el escritorio.' -ForegroundColor Cyan
    }
    # "Mi perfil Nosgoth": página del servidor para cambiar nombre y foto (se rehace cada vez por si cambió la IP).
    $perfil = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Mi perfil Nosgoth.url'
    $nuevo = -not (Test-Path $perfil)
    Set-Content -Path $perfil -Encoding ascii -Value @("[InternetShortcut]", "URL=http://${Servidor}:${Puerto}/perfil#t=$token")
    if ($nuevo) { Write-Host 'Acceso directo "Mi perfil Nosgoth" creado en el escritorio (nombre y foto).' -ForegroundColor Cyan }
} catch { }

# El juego parcheado siempre habla con localhost: si el servidor está en otra PC, abrir el puente.
if (-not $local) {
    if (Get-NetTCPConnection -LocalPort 3000 -State Listen -ErrorAction SilentlyContinue) {
        Write-Host 'Algo ya usa el puerto 3000 en esta PC (¿otro puente u otro servidor abierto?). Cerralo primero.' -ForegroundColor Red
        exit 1
    }
    Start-Process powershell -WindowStyle Minimized -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
        "`"$(Join-Path $PSScriptRoot 'puente.ps1')`"", '-Servidor', $Servidor, '-Puerto', $Puerto, '-PuertoAvatares', $PuertoAvatares, '-MientrasCorra', 'Nosgoth')
    Start-Sleep 3
    $base = "http://localhost:3000"
    try { Invoke-WebRequest -UseBasicParsing -TimeoutSec 5 -Uri "$base/__admin/estado" | Out-Null }
    catch { Write-Host 'El puente no responde.' -ForegroundColor Red; exit 1 }
}

$argumentos = "-language=ENG -eims=`"$token`" -phAddress=$base $Extra".Trim()
Write-Host "Abriendo Nosgoth contra $base ..." -ForegroundColor Green
Write-Host "  $bin\Nosgoth.exe $argumentos"
Start-Process -FilePath (Join-Path $bin 'Nosgoth.exe') -ArgumentList $argumentos -WorkingDirectory $bin
