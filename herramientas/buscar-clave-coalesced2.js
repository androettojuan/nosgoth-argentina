// Segunda pasada: claves guardadas como texto (base64, hex de 64 caracteres, UTF-16) en un archivo o volcado.
// Uso: node buscar-clave-coalesced2.js <archivo> <Coalesced_INT.bin>
const fs = require('fs');
const crypto = require('crypto');
const datos = fs.readFileSync(process.argv[2]);
const bloque = fs.readFileSync(process.argv[3]).subarray(0, 32);

function plausible(d) {
  const n = d.readInt32LE(0), largo = d.readInt32LE(4);
  return (n > 0 && n < 5000 && Math.abs(largo) > 0 && Math.abs(largo) < 512) || d.includes(Buffer.from('..\\'));
}
const vistos = new Set();
function probarClave(clave, origen) {
  for (const k of [clave, clave.subarray(0, 32)]) {
    for (const modo of ['aes-256-ecb', 'aes-128-ecb']) {
      const largo = modo === 'aes-256-ecb' ? 32 : 16;
      if (k.length < largo) continue;
      const kk = k.subarray(0, largo);
      const id = modo + kk.toString('hex');
      if (vistos.has(id)) continue;
      vistos.add(id);
      const dc = crypto.createDecipheriv(modo, kk, null);
      dc.setAutoPadding(false);
      const d = dc.update(bloque);
      if (plausible(d)) console.log('CANDIDATA', modo, origen, JSON.stringify(kk.toString('latin1')), d.toString('hex'));
    }
  }
}

// Cadenas ASCII y UTF-16LE de 16 a 128 caracteres.
const re8 = /[\x20-\x7e]{16,128}/g;
const texto8 = datos.toString('latin1');
let m, n = 0;
const cadenas = [];
while ((m = re8.exec(texto8))) cadenas.push([m[0], '8@' + m.index.toString(16)]);
const texto16 = datos.toString('utf16le');
const re16 = /[\x20-\x7e]{16,128}/g;
while ((m = re16.exec(texto16))) cadenas.push([m[0], '16@' + (m.index * 2).toString(16)]);
const texto16b = datos.subarray(1).toString('utf16le');
while ((m = re16.exec(texto16b))) cadenas.push([m[0], '16@' + (m.index * 2 + 1).toString(16)]);

for (const [c, origen] of cadenas) {
  n++;
  // tal cual (cada ventana de 32 y 16 caracteres)
  for (let i = 0; i + 16 <= c.length; i++) probarClave(Buffer.from(c.slice(i, i + 32), 'latin1'), origen + '+' + i);
  // base64
  for (const b of c.match(/[A-Za-z0-9+/]{22,}={0,2}/g) || []) {
    const buf = Buffer.from(b, 'base64');
    if (buf.length >= 16) for (let i = 0; i + 16 <= buf.length; i++) probarClave(buf.subarray(i), origen + ' b64');
  }
  // hex
  for (const h of c.match(/[0-9a-fA-F]{32,}/g) || []) probarClave(Buffer.from(h.slice(0, 64), 'hex'), origen + ' hex');
}
console.log(`cadenas ${n}, claves probadas ${vistos.size}`);
