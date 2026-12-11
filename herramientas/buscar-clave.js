// Busca dentro de Nosgoth.exe una clave AES que descifre Coalesced_INT.bin (AES-ECB, típico de UE3).
// Uso: node buscar-clave.js <Nosgoth.exe> <Coalesced_INT.bin>
'use strict';
const fs = require('fs');
const crypto = require('crypto');
const [exePath, coalPath] = process.argv.slice(2);
const exe = fs.readFileSync(exePath);
const head = fs.readFileSync(coalPath).subarray(0, 64);

// Descifrado correcto: los primeros 64 bytes son casi todo texto (rutas "..\..\BCMPGame\Config\...").
function plausible(p) {
  let printable = 0, zeros = 0;
  for (let i = 0; i < p.length; i++) {
    if (p[i] >= 0x20 && p[i] < 0x7f) printable++;
    else if (p[i] === 0) zeros++;
  }
  return printable + zeros >= 58 && printable >= 30;
}

const variantes = [['aes-256-ecb', 32], ['aes-128-ecb', 16], ['aes-192-ecb', 24]];
let probadas = 0;
for (const [alg, len] of variantes) {
  const vistos = new Set();
  for (let i = 0; i + len <= exe.length; i++) {
    const key = exe.subarray(i, i + len);
    let zeros = 0; for (let j = 0; j < len; j++) if (key[j] === 0) zeros++;
    if (zeros > len / 4) continue;
    const k = key.toString('latin1');
    if (vistos.has(k)) continue;
    vistos.add(k);
    probadas++;
    const d = crypto.createDecipheriv(alg, key, null);
    d.setAutoPadding(false);
    const p = d.update(head);
    if (plausible(p)) {
      console.log(`${alg} offset 0x${i.toString(16)} clave=${key.toString('hex')}`);
      console.log(JSON.stringify(p.toString('latin1')));
      process.exit(0);
    }
  }
  console.error(`${alg}: sin resultado (${probadas} probadas)`);
}
process.exit(1);
