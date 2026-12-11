# Arma el zip público para descargar desde la página (sin IP adentro: Jugar.bat la lee de la web).
# Uso: powershell -ExecutionPolicy Bypass -File herramientas\armar-descarga.ps1   ->  dist\Nosgoth-Argentina.zip
$ErrorActionPreference = 'Stop'
$raiz = Split-Path $PSScriptRoot -Parent
$dist = Join-Path $raiz 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$tmp = Join-Path $env:TEMP ('nosgoth-descarga-' + [guid]::NewGuid().ToString('N'))
$carpeta = Join-Path $tmp 'Nosgoth-Argentina'
New-Item -ItemType Directory -Force $carpeta | Out-Null
foreach ($f in 'Jugar.bat', 'jugar.ps1', 'puente.ps1', 'parche-cliente.txt') { Copy-Item (Join-Path $raiz $f) $carpeta }
$leeme = @"
NOSGOTH - SERVIDOR ARGENTINO (proyecto de fans, no oficial)
https://androettojuan.github.io/nosgoth-argentina/

CÓMO JUGAR
1. Tené Nosgoth instalado en Steam y Steam abierto.
2. Hacé doble clic en Jugar.bat.
   - La primera vez parchea el juego para que hable con este servidor
     (guarda una copia de cada archivo como .original).
   - Busca la IP del servidor en la página, así que no tenés que escribir nada.
   - Te deja en el escritorio "Nosgoth privado" (para jugar) y
     "Mi perfil Nosgoth" (para cambiar tu nombre y tu foto).
3. Tu cuenta es tu Steam: se crea sola la primera vez que entrás.

PARA VOLVER EL JUEGO A COMO ESTABA
En Steam: clic derecho en Nosgoth > Propiedades > Archivos instalados >
"Verificar integridad de los archivos". O renombrá los .original.

TODO EL CÓDIGO ES ABIERTO
https://github.com/androettojuan/nosgoth-argentina
Los .ps1 y .bat se pueden abrir con el Bloc de notas para ver qué hacen.
"@
Set-Content -Path (Join-Path $carpeta 'LEEME.txt') -Value $leeme -Encoding utf8
$zip = Join-Path $dist 'Nosgoth-Argentina.zip'
Compress-Archive -Force -Path $carpeta -DestinationPath $zip
Remove-Item -Recurse -Force $tmp
Write-Host "Listo: $zip"
