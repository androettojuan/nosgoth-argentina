// Genera parche-cliente.txt comparando los archivos parcheados del juego con sus copias .original.
// jugar.ps1 lo aplica en la PC de cada jugador (sin Node). Formato por línea:
//   <archivo> <offset hex> <bytes originales hex> <bytes nuevos hex>
// Uso: node generar-parche-cliente.js <carpeta del juego> [salida]
'use strict';
const fs = require('fs');
const path = require('path');
const juego = process.argv[2];
const salida = process.argv[3] || path.join(__dirname, '..', 'parche-cliente.txt');
const bin = path.join(juego, 'Binaries', 'Win32');
const lineas = ['# Parche de Nosgoth para el servidor privado (lo aplica jugar.ps1). archivo offset original nuevo'];
for (const archivo of ['Nosgoth.exe', 'PhosphorousLauncherComponent.dll']) {
  const a = fs.readFileSync(path.join(bin, archivo + '.original'));
  const b = fs.readFileSync(path.join(bin, archivo));
  if (a.length !== b.length) throw new Error('Distinto tamaño: ' + archivo);
  let i = 0, tramos = 0;
  while (i < a.length) {
    if (a[i] === b[i]) { i++; continue; }
    // Juntar diferencias separadas por menos de 8 bytes iguales en un mismo tramo.
    let f = i;
    for (let k = i; k < a.length && k - f <= 8; k++) if (a[k] !== b[k]) f = k;
    lineas.push(`${archivo} ${i.toString(16)} ${a.subarray(i, f + 1).toString('hex')} ${b.subarray(i, f + 1).toString('hex')}`);
    tramos++;
    i = f + 1;
  }
  console.log(`${archivo}: ${tramos} tramos`);
}
fs.writeFileSync(salida, lineas.join('\r\n') + '\r\n');
console.log('Escrito ' + salida);
