// Muestra el último registro de tráfico del emulador.
// Uso: node ver-log.js [cantidad de líneas] [filtro de url]
'use strict';
const fs = require('fs');
const path = require('path');
const dir = path.join(__dirname, '..', 'servidor', 'logs');
const archivo = fs.readdirSync(dir).filter((f) => f.endsWith('.jsonl')).sort().pop();
const n = Number(process.argv[2] || 40);
const filtro = process.argv[3] || '';
const lineas = fs.readFileSync(path.join(dir, archivo), 'utf8').trim().split('\n').map((l) => JSON.parse(l));
for (const x of lineas.slice(-n)) {
  if (filtro && !(x.url || '').includes(filtro)) continue;
  console.log(x.t.slice(11, 23), x.tipo, x.resumen || '');
  if (filtro) {
    console.log('   cabeceras:', JSON.stringify(x.cabeceras));
    if (x.cuerpo) console.log('   cuerpo:', x.cuerpo.slice(0, 1500));
  }
}
