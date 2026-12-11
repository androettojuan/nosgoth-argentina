// Parchea PhosphorousLauncherComponent.dll para que ignore la dirección que le pasa el juego
// (el servidor viejo de Square Enix) y use su valor por defecto http://localhost:3000.
// Uso: node parchear-componente.js <carpeta del juego> [--revertir]
'use strict';
const fs = require('fs');
const path = require('path');

const juego = process.argv[2];
const revertir = process.argv.includes('--revertir');
const dll = path.join(juego, 'Binaries', 'Win32', 'PhosphorousLauncherComponent.dll');
const backup = dll + '.original';

if (revertir) {
  if (!fs.existsSync(backup)) { console.log('No hay copia original guardada.'); process.exit(1); }
  fs.copyFileSync(backup, dll);
  console.log('Restaurado el componente original.');
  process.exit(0);
}

const buf = fs.readFileSync(dll);
// IL de App.startSilent (offset 0x1e3c en la versión final de Steam).
// Cambio 1: "ldarg.1; brfalse.s +0x1A" -> "br.s +0x1B; nop"  (nunca usa el hostname recibido)
// Cambio 2: "ldarg.s 4" (useSecure) -> "ldc.i4.0; nop"        (siempre http/ws)
const parches = [
  { nombre: 'ignorar hostname', original: Buffer.from('03 2C 1A 03 6F BD 00 00 0A'.replace(/ /g, ''), 'hex'), nuevo: Buffer.from('2B 1B 00 03 6F BD 00 00 0A'.replace(/ /g, ''), 'hex') },
  { nombre: 'forzar http', original: Buffer.from('0E 04 80 54 00 00 04'.replace(/ /g, ''), 'hex'), nuevo: Buffer.from('16 00 80 54 00 00 04'.replace(/ /g, ''), 'hex') },
];

// Buscar sólo dentro del cuerpo de startSilent.
const inicio = 0x1e3c, fin = inicio + 0x60;
let cambios = 0;
for (const p of parches) {
  const zona = buf.subarray(inicio, fin);
  const i = zona.indexOf(p.original);
  const j = zona.indexOf(p.nuevo);
  if (i >= 0) { p.nuevo.copy(buf, inicio + i); cambios++; console.log('OK  ' + p.nombre); }
  else if (j >= 0) console.log('ya aplicado: ' + p.nombre);
  else { console.log('No reconozco esta versión del componente (' + p.nombre + '). No cambié nada.'); process.exit(1); }
}
if (cambios) {
  if (!fs.existsSync(backup)) fs.copyFileSync(dll, backup);
  fs.writeFileSync(dll, buf);
  console.log('Componente parcheado. Copia original: ' + backup);
}
