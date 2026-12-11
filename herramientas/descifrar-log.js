// Busca en Nosgoth.exe la clave AES con la que el juego cifra las líneas "*:" del log y las descifra.
// Uso: node descifrar-log.js <log> [clave]
const fs = require('fs'), crypto = require('crypto');
const exe = 'D:/Juegos/SteamLibrary/steamapps/common/nosgoth/Binaries/Win32/Nosgoth.exe';
const log = fs.readFileSync(process.argv[2], 'utf8');
const lineas = [...log.matchAll(/^(\[[\d.]+\]) \*: (\S+)\s*$/gm)].map((m) => [m[1], Buffer.from(m[2], 'base64')]);
function probar(clave, buf) {
  for (const alg of ['aes-256-ecb', 'aes-128-ecb']) {
    const k = clave.subarray(0, alg === 'aes-256-ecb' ? 32 : 16);
    if (k.length < (alg === 'aes-256-ecb' ? 32 : 16)) continue;
    try {
      const d = crypto.createDecipheriv(alg, k, null); d.setAutoPadding(false);
      const out = Buffer.concat([d.update(buf), d.final()]);
      const a = out.toString('latin1'), w = out.toString('utf16le');
      const ok = (s) => (s.match(/[\x20-\x7e]/g) || []).length >= s.length * 0.85;
      if (ok(a)) return [alg, a]; if (ok(w)) return [alg, w];
    } catch (e) {}
  }
}
let clave = process.argv[3] && Buffer.from(process.argv[3], 'latin1');
if (!clave) {
  const d = fs.readFileSync(exe); const muestra = lineas[0][1];
  const vistos = new Set();
  for (const m of d.toString('latin1').matchAll(/[\x21-\x7e]{16,64}/g)) {
    for (const n of [32, 16]) for (let i = 0; i + n <= m[0].length; i += (m[0].length > 40 ? 64 : 1)) {
      const c = m[0].slice(i, i + n); if (vistos.has(c)) continue; vistos.add(c);
      const r = probar(Buffer.from(c.padEnd(32, '\0'), 'latin1'), muestra);
      if (r) { console.log('CLAVE:', c, r[0]); clave = Buffer.from(c.padEnd(32, '\0'), 'latin1'); break; }
    }
    if (clave) break;
  }
}
if (!clave) { console.log('no encontré la clave'); process.exit(1); }
for (const [t, b] of lineas) { const r = probar(clave, b); console.log(t, r ? r[1].replace(/\0+$/, '') : '(?)'); }
