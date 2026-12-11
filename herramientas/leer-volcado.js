// Lee un minidump de Windows (x86) y muestra la excepción, registros, módulos y una pila aproximada.
// Uso: node leer-volcado.js <archivo.dmp>
'use strict';
const fs = require('fs');
const buf = fs.readFileSync(process.argv[2]);
if (buf.toString('latin1', 0, 4) !== 'MDMP') throw new Error('No es un minidump');

const nStreams = buf.readUInt32LE(8);
const dirRva = buf.readUInt32LE(12);
const streams = {};
for (let i = 0; i < nStreams; i++) {
  const o = dirRva + i * 12;
  streams[buf.readUInt32LE(o)] = { size: buf.readUInt32LE(o + 4), rva: buf.readUInt32LE(o + 8) };
}

function mdString(rva) {
  const len = buf.readUInt32LE(rva);
  return buf.toString('utf16le', rva + 4, rva + 4 + len);
}

// Módulos (stream 4)
const modules = [];
if (streams[4]) {
  const o = streams[4].rva, n = buf.readUInt32LE(o);
  for (let i = 0; i < n; i++) {
    const m = o + 4 + i * 108;
    const base = Number(buf.readBigUInt64LE(m)), size = buf.readUInt32LE(m + 8);
    modules.push({ base, size, name: mdString(buf.readUInt32LE(m + 20)).split('\\').pop() });
  }
}
const modOf = (a) => modules.find((m) => a >= m.base && a < m.base + m.size);
const fmt = (a) => { const m = modOf(a); return m ? `${m.name}+0x${(a - m.base).toString(16)}` : '0x' + a.toString(16); };

// Memoria (stream 9 = Memory64List, stream 5 = MemoryList)
const ranges = [];
if (streams[9]) {
  const o = streams[9].rva;
  const n = Number(buf.readBigUInt64LE(o));
  let data = Number(buf.readBigUInt64LE(o + 8));
  for (let i = 0; i < n; i++) {
    const d = o + 16 + i * 16;
    const start = Number(buf.readBigUInt64LE(d)), size = Number(buf.readBigUInt64LE(d + 8));
    ranges.push({ start, size, off: data });
    data += size;
  }
}
if (streams[5]) {
  const o = streams[5].rva, n = buf.readUInt32LE(o);
  for (let i = 0; i < n; i++) {
    const d = o + 4 + i * 16;
    ranges.push({ start: Number(buf.readBigUInt64LE(d)), size: buf.readUInt32LE(d + 8), off: buf.readUInt32LE(d + 12) });
  }
}
function read(addr, len) {
  const r = ranges.find((x) => addr >= x.start && addr + len <= x.start + x.size);
  return r ? buf.subarray(r.off + (addr - r.start), r.off + (addr - r.start) + len) : null;
}
function strAt(addr) {
  const b = read(addr, 160);
  if (!b) return '';
  const a = b.toString('latin1').match(/^[\x20-\x7e]{4,}/);
  const w = b.toString('utf16le').match(/^[\x20-\x7e]{3,}/);
  return (w && w[0].length > 3 ? 'W"' + w[0] + '"' : '') + (a ? ' A"' + a[0] + '"' : '');
}

// Excepción (stream 6)
const e = streams[6].rva;
const tid = buf.readUInt32LE(e);
const code = buf.readUInt32LE(e + 8);
const addr = Number(buf.readBigUInt64LE(e + 24));
const nParams = buf.readUInt32LE(e + 32);
const params = [];
for (let i = 0; i < nParams; i++) params.push(Number(buf.readBigUInt64LE(e + 40 + i * 8)));
const ctxRva = buf.readUInt32LE(e + 164);
console.log(`Hilo ${tid}  código 0x${code.toString(16)}  en ${fmt(addr)}  params ${params.map((p) => fmt(p)).join(' ')}`);

// Excepción C++ de MSVC (0xE06D7363): params = [magia, objeto, ThrowInfo]. Sacar nombres de tipo y mensaje.
if (code === 0xe06d7363 && params.length >= 3) {
  const obj = params[1], ti = params[2];
  const tiB = read(ti, 16);
  if (tiB) {
    const cta = tiB.readUInt32LE(12);
    const ctaB = read(cta, 4);
    const n = ctaB ? ctaB.readUInt32LE(0) : 0;
    for (let i = 0; i < n; i++) {
      const ct = read(cta + 4 + i * 4, 4).readUInt32LE(0);
      const td = read(ct + 4, 4).readUInt32LE(0);
      const nm = read(td + 8, 200);
      console.log('  tipo:', nm ? nm.toString('latin1').split('\0')[0] : '?');
    }
  } else console.log('  (ThrowInfo no está en el volcado)');
  // Mensaje: buscar cadenas en los primeros 64 bytes del objeto y en punteros que contenga.
  const ob = read(obj, 64);
  if (ob) {
    console.log('  objeto:', ob.toString('hex').replace(/(.{8})/g, '$1 '));
    // std::exception::what (+4) y std::string de cpprest json_exception (+12 puntero si capacidad > 15)
    for (const off of [4, 12]) {
      const p = ob.readUInt32LE(off);
      const b = read(p, 400);
      if (b) console.log(`  mensaje(+${off}):`, JSON.stringify(b.toString('latin1').split('\0')[0]));
    }
    for (let i = 0; i + 4 <= 64; i += 4) {
      const p = ob.readUInt32LE(i);
      const s = strAt(p) || strAt(obj + i);
      if (s) console.log(`   +${i}: ${s}`);
    }
  }
}

// CONTEXT x86
const c = ctxRva;
const reg = { edi: 0x9c, esi: 0xa0, ebx: 0xa4, edx: 0xa8, ecx: 0xac, eax: 0xb0, ebp: 0xb4, eip: 0xb8, esp: 0xc4 };
const R = {};
for (const [k, off] of Object.entries(reg)) R[k] = buf.readUInt32LE(c + off);
for (const [k, v] of Object.entries(R)) console.log(`  ${k} = ${fmt(v).padEnd(28)} ${strAt(v)}`);

// Bytes alrededor de EIP (para identificar la instrucción)
const code_ = read(R.eip - 16, 32);
if (code_) console.log('  código cerca de eip:', code_.toString('hex').replace(/(..)/g, '$1 '));

// Pila: valores que apuntan dentro de módulos (posibles direcciones de retorno) y cadenas.
console.log('\nPila (primeros 1500 dwords, sólo valores interesantes):');
const pila = read(R.esp, 6000) || Buffer.alloc(0);
for (let i = 0; i + 4 <= pila.length; i += 4) {
  const v = pila.readUInt32LE(i);
  const m = modOf(v);
  const s = m ? '' : strAt(v);
  if (m && (m.name === 'Nosgoth.exe' || /ph_|Gaia|Phos|msvc|clr|mscor/i.test(m.name))) console.log(`  esp+${i.toString(16).padStart(4)}  ${fmt(v)}`);
  else if (s && s.length > 8) console.log(`  esp+${i.toString(16).padStart(4)}  0x${v.toString(16)}  ${s}`);
}
