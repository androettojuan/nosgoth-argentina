// Cuenta y muestra apariciones de textos (ASCII y UTF-16) en un volcado de memoria.
// Uso: node buscar-en-volcado.js <volcado.bin> <texto> [<texto>...]
const fs = require('fs');
const d = fs.readFileSync(process.argv[2]);
for (const t of process.argv.slice(3)) {
  for (const enc of ['latin1', 'utf16le']) {
    const p = Buffer.from(t, enc);
    let i = d.indexOf(p), n = 0;
    const ej = [];
    while (i >= 0 && n < 100000) {
      n++;
      if (ej.length < 3) ej.push([i, d.subarray(Math.max(0, i - 100), i + 200).toString(enc).replace(/[^\x20-\x7e]/g, '.')]);
      i = d.indexOf(p, i + 1);
    }
    console.log(`${t} [${enc}] ${n}`);
    for (const [pos, e] of ej) console.log(`   @${pos.toString(16)} ${e}`);
  }
}
