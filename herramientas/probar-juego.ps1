# Abre el juego contra el emulador local, espera a que se cierre (o hasta $Segundos) y muestra el tráfico /os.
param([int]$Segundos = 30)
Get-Process Nosgoth -ErrorAction SilentlyContinue | Stop-Process -Force
& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot '..\jugar.ps1') -Servidor 127.0.0.1 -Puerto 3000 | Out-Null
$t0 = Get-Date
Start-Sleep 3
while ((Get-Process Nosgoth -ErrorAction SilentlyContinue) -and ((Get-Date) - $t0).TotalSeconds -lt $Segundos) { Start-Sleep -Milliseconds 500 }
$vivo = [bool](Get-Process Nosgoth -ErrorAction SilentlyContinue)
"juego: $(if ($vivo) { 'sigue abierto' } else { 'se cerró' }) a los $([int]((Get-Date)-$t0).TotalSeconds)s"
$env:MSYS_NO_PATHCONV = '1'
node (Join-Path $PSScriptRoot 'ver-log.js') 25
