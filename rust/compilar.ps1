# Compila el servidor y el lanzador sin Visual Studio y deja los .exe en ..\bin\
#
#   .\compilar.ps1            versión final (optimizada)
#   .\compilar.ps1 -Pruebas   además corre todas las pruebas
#
# Necesita solo Rust (rustup). La primera vez agrega el toolchain windows-gnu con sus herramientas LLVM.
# Cómo funciona sin Visual Studio:
#   - Enlaza con rust-lld (viene con Rust) en vez de link.exe (ver .cargo\config.toml).
#   - El dlltool que trae Rust necesita un ensamblador que no viene incluido: se usa el de LLVM
#     (llvm-ar.exe copiado con el nombre dlltool.exe, que así se comporta como llvm-dlltool).
#   - Los sombreadores de la ventana (GPUI/D3D11) se compilan con d3dcompiler_47.dll de Windows en vez de fxc.exe
#     del SDK (crates\sombreadores).
param([switch]$Pruebas)

$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$toolchain = 'stable-x86_64-pc-windows-gnu'

function Invoke-Paso([string]$titulo, [scriptblock]$accion) {
    Write-Host "== $titulo" -ForegroundColor Cyan
    & $accion
    if ($LASTEXITCODE -ne 0) { throw "Falló: $titulo" }
}

Invoke-Paso 'Toolchain de Rust' { rustup toolchain install $toolchain --profile minimal --component llvm-tools }

# dlltool de LLVM
$sysroot = (& rustup run $toolchain rustc --print sysroot).Trim()
$llvmBin = Join-Path $sysroot 'lib\rustlib\x86_64-pc-windows-gnu\bin'
$herramientas = Join-Path $env:USERPROFILE '.herramientas\llvm-dlltool'
New-Item -ItemType Directory -Force $herramientas | Out-Null
$dlltool = Join-Path $herramientas 'dlltool.exe'
$llvmAr = Join-Path $llvmBin 'llvm-ar.exe'
if (-not (Test-Path $dlltool) -or (Get-Item $llvmAr).LastWriteTime -gt (Get-Item $dlltool).LastWriteTime) {
    Copy-Item $llvmAr $dlltool -Force
}
$env:PATH = "$herramientas;$env:PATH"

# Sombreadores
$hlsl = Get-ChildItem (Join-Path $env:USERPROFILE '.cargo\registry\src\*\gpui_renderer_d3d11-*\src\shaders.hlsl') -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $hlsl) {
    Invoke-Paso 'Descargando dependencias' { cargo "+$toolchain" fetch }
    $hlsl = Get-ChildItem (Join-Path $env:USERPROFILE '.cargo\registry\src\*\gpui_renderer_d3d11-*\src\shaders.hlsl') | Select-Object -First 1
}
$sombreadores = Join-Path $PSScriptRoot 'target\sombreadores'
Invoke-Paso 'Sombreadores' { cargo "+$toolchain" run -q --release -p sombreadores -- $hlsl.FullName $sombreadores }
$env:GPUI_SHADERS_DIR = $sombreadores

if ($Pruebas) {
    Invoke-Paso 'Pruebas' { cargo "+$toolchain" test --workspace }
}
Invoke-Paso 'Compilando' { cargo "+$toolchain" build --release -p nosgoth-servidor -p nosgoth-lanzador }

$bin = Join-Path (Split-Path $PSScriptRoot -Parent) 'bin'
New-Item -ItemType Directory -Force $bin | Out-Null
$salida = Join-Path $PSScriptRoot 'target\x86_64-pc-windows-gnu\release'
Copy-Item (Join-Path $salida 'nosgoth-servidor.exe') (Join-Path $bin 'NosgothServidorArgentina.exe') -Force
Copy-Item (Join-Path $salida 'NosgothArgentina.exe') (Join-Path $bin 'NosgothArgentina.exe') -Force
Write-Host "Listo: $bin" -ForegroundColor Green
