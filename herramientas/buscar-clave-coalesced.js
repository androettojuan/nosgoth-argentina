// Busca la clave AES-256 (ECB) de Coalesced_*.bin probando cada ventana de 32 bytes del ejecutable.
// Uso: node buscar-clave-coalesced.js <Nosgoth.exe o volcado> <Coalesced_INT.bin> [todo [paso]]
// Primero prueba ventanas de texto imprimible (las claves de UE3 suelen ser texto); con "todo", todas.
const fs = require('fs');
const crypto = require('crypto');
const exe = fs.readFileSync(process.argv[2]);
const bloque = fs.readFileSync(process.argv[3]).subarray(0, 16);
const todo = process.argv[4] === 'todo';
const paso = Number(process.argv[5] || 1);

function plausible(d) {
  // Formato conocido: int32 cantidad de archivos, int32 largo del nombre, "..\..\" ...
  const n = d.readInt32LE(0);
  const largo = d.readInt32LE(4);
  // Estricto (en un volcado de cientos de MB lo laxo da cientos de falsos positivos): cantidad y largo razonables
  // y el nombre que empieza en el byte 8 es texto (ASCII, o UTF-16 si el largo es negativo).
  if (!(n > 0 && n < 5000 && largo !== 0 && Math.abs(largo) < 400)) return false;
  const resto = d.subarray(8, 16);
  return largo > 0 ? resto.every((b) => b >= 0x20 && b < 0x7f) : [0, 2, 4, 6].every((i) => resto[i] >= 0x20 && resto[i] < 0x7f && resto[i + 1] === 0);
}

function probar(off) {
  const clave = exe.subarray(off, off + 32);
  const dc = crypto.createDecipheriv('aes-256-ecb', clave, null);
  dc.setAutoPadding(false);
  const d = dc.update(bloque);
  if (plausible(d)) {
    console.log('CANDIDATA en 0x' + off.toString(16), JSON.stringify(clave.toString('latin1')), clave.toString('hex'), d.toString('hex'));
    return true;
  }
  return false;
}

const imprimible = (b) => b >= 0x20 && b < 0x7f;
let corrida = 0, probadas = 0;
for (let i = 0; i + 32 <= exe.length; i += (todo ? paso : 1)) {
  if (todo) { probadas++; probar(i); continue; }
  corrida = imprimible(exe[i + 31]) ? corrida + 1 : 0;
  if (corrida >= 32) { probadas++; probar(i); }
  if (i % 5000000 === 0) process.stderr.write(`${(i / exe.length * 100).toFixed(0)}% `);
}
console.log(`\nprobadas ${probadas}`);
