// Cambia en Nosgoth.exe las direcciones del "Online Suite" de Eidos por el emulador local.
// Uso: node parchear-exe.js <carpeta del juego> [--revertir]
'use strict';
const fs = require('fs');
const path = require('path');

const juego = process.argv[2];
const exe = path.join(juego, 'Binaries', 'Win32', 'Nosgoth.exe');
const backup = exe + '.original';

if (process.argv.includes('--revertir')) {
  if (!fs.existsSync(backup)) { console.log('No hay copia original guardada.'); process.exit(1); }
  fs.copyFileSync(backup, exe);
  console.log('Restaurado Nosgoth.exe original.');
  process.exit(0);
}

const cambios = [
  ['https://blackcloth.os.eidos.com', 'http://localhost:3000/os'],
  ['https://notification.os.eidos.com/game/', 'http://localhost:3000/notif/game/'],
];

const buf = fs.readFileSync(exe);
let hechos = 0;
for (const [viejo, nuevo] of cambios) {
  if (nuevo.length > viejo.length) throw new Error('El reemplazo es más largo que el original: ' + nuevo);
  const v = Buffer.from(viejo + '\0', 'latin1');
  const i = buf.indexOf(v);
  if (i < 0) {
    if (buf.indexOf(Buffer.from(nuevo + '\0', 'latin1')) >= 0) { console.log('ya aplicado: ' + nuevo); continue; }
    console.log('No encontré ' + viejo + '. No cambié nada.');
    process.exit(1);
  }
  const n = Buffer.alloc(v.length, 0);
  Buffer.from(nuevo, 'latin1').copy(n);
  n.copy(buf, i);
  hechos++;
  console.log(`OK  ${viejo} -> ${nuevo} (offset ${i})`);
}
// Parches de código (offset en el archivo, bytes originales -> nuevos).
const parchesCodigo = [
  {
    // UOnlineSuite_K::GetSEMAccountStatus: si el login SEM todavía está pendiente (-1), informar "cuenta OK".
    // El script lo consulta antes de que termine el login SEM y, si no está, muestra "Access Denied".
    nombre: 'estado SEM pendiente = OK',
    offset: 0xa6645a,
    original: '83f8ff746785c07504b0015e',
    nuevo: '83f8ff740485c07504b0015e',
  },
  {
    // GetSEMAccountStatus cuando la cuenta SEM todavía no existe (el Online Suite aún no arrancó):
    // devolver "cuenta OK" (mov al,1) en vez de "desconocido" (xor al,al).
    nombre: 'estado SEM sin cuenta = OK',
    offset: 0xa67ef8,
    original: '8b54240832c08802c20800',
    nuevo: '8b542408b0018802c20800',
  },
  {
    // Inicio de Phosphorous en el servidor dedicado: exige que la API "game server" de Steam ya esté iniciada,
    // pero eso ocurre después; sin esto el servidor queda sin Phosphorous y nunca se registra en el matchmaker.
    // Se hace que mire siempre la API de cliente de Steam (jne -> nop nop).
    nombre: 'Phosphorous en servidor dedicado',
    offset: 0xa7c4e2,
    original: '7505a1443f9901',
    nuevo: '9090a1443f9901',
  },
  {
    // Phosphorous_K.RegisterServer: el token del servidor dedicado es una constante compilada que en el cliente
    // público quedó vacía ("Invalid token! Unable to register dedicated server."). Se apunta a L"Engine".
    nombre: 'token del servidor dedicado',
    offset: 0xa3e4fd,
    original: '68bc527401',
    nuevo: '6874524701',
  },
  {
    // Mismo token vacío en la baja del servidor dedicado (UnregisterServer).
    nombre: 'token del servidor dedicado (baja)',
    offset: 0xa3e6e5,
    original: '6884537401',
    nuevo: '6874524701',
  },
  {
    // Mismo token vacío en los pedidos de matchmaking del servidor dedicado (sin esto no se envían).
    nombre: 'token del servidor dedicado (matchmaking)',
    offset: 0xa3e8d2,
    original: '68dc547401',
    nuevo: '6874524701',
  },
];
for (const p of parchesCodigo) {
  const actual = buf.subarray(p.offset, p.offset + p.original.length / 2).toString('hex');
  if (actual === p.nuevo) { console.log('ya aplicado: ' + p.nombre); continue; }
  if (actual !== p.original) { console.log(`No reconozco el código para "${p.nombre}" (${actual}). No cambié nada.`); process.exit(1); }
  Buffer.from(p.nuevo, 'hex').copy(buf, p.offset);
  hechos++;
  console.log('OK  ' + p.nombre);
}

if (hechos) {
  if (!fs.existsSync(backup)) fs.copyFileSync(exe, backup);
  fs.writeFileSync(exe, buf);
  console.log('Nosgoth.exe parcheado. Copia original: ' + backup);
}

// Copia para el servidor dedicado: mismos parches + otros puertos locales de Phosphorous (45311/45312 en vez de
// 45301/45302), para que el servidor y el juego puedan correr a la vez en la misma PC.
{
  const servidor = path.join(juego, 'Binaries', 'Win32', 'NosgothServidor.exe');
  const off = 0xa4e9d5;
  const original = '8b8f800000008b564c8b808000000051' + '8b4e486a015251';
  const nuevo = 'ffb7800000008b80800000006a01ba00b10000524a5290';
  const actual = buf.subarray(off, off + original.length / 2).toString('hex');
  if (actual !== original) { console.log(`No reconozco el código de los puertos de Phosphorous (${actual}); no generé NosgothServidor.exe.`); process.exit(1); }
  const copia = Buffer.from(buf);
  Buffer.from(nuevo, 'hex').copy(copia, off);
  // Sólo en el servidor: sin cuenta del Online Suite una función devuelve NULL y la llamada siguiente crashea justo
  // después de registrarse. Se desvía a un hueco de relleno que devuelve 0 si el puntero es NULL.
  // (En el cliente este desvío hace que el juego se cierre al llegar al menú; por eso no va en Nosgoth.exe.)
  for (const [o, orig, nue] of [[0xa664fe, '8bc8', 'eb13'], [0xa66513, 'cccccccccccccccc', '85c074f88bc8ebe5']]) {
    const a = copia.subarray(o, o + orig.length / 2).toString('hex');
    if (a === nue) continue;
    if (a !== orig) { console.log(`No reconozco el código del servidor en ${o.toString(16)} (${a}); no generé NosgothServidor.exe.`); process.exit(1); }
    Buffer.from(nue, 'hex').copy(copia, o);
  }
  // --- API de "game server" de Steam -------------------------------------------------------------------------
  // El exe público no trae la llamada a SteamGameServer_Init (código de servidor recortado), así que las globales
  // GSteamworksGameServerInitialized (0x1993f48), GSteamGameServer (0x1993f68), ...Stats (0x1993f70),
  // ...Networking (0x1993f7c) y ...Utils (0x1993f80) quedan en 0 y el servidor no puede escuchar por sockets de Steam.
  // Se agrega un trozo de código en el hueco final de .text que la llama justo después de SteamAPI_Init.
  {
    const BASE = 0x400000, DELTA = 0xc00; // .text: RVA 0x1000 <-> archivo 0x400
    const peOff = copia.readUInt32LE(0x3c);
    // Sin ASLR: el código agregado usa direcciones absolutas.
    copia.writeUInt16LE(copia.readUInt16LE(peOff + 24 + 70) & ~0x40, peOff + 24 + 70);
    // .text ocupa todo su tamaño en archivo (así el hueco final queda mapeado como código).
    const secOff = peOff + 24 + copia.readUInt16LE(peOff + 20);
    if (copia.toString('latin1', secOff, secOff + 5) !== '.text') { console.log('No encontré .text'); process.exit(1); }
    copia.writeUInt32LE(copia.readUInt32LE(secOff + 16), secOff + 8);
    const cuevaRva = 0xf8ad04, cuevaVa = BASE + cuevaRva, fin = 0xf8ae00;
    const IAT = { SteamAPI_Init: 0x138bc1c, LoadLibraryA: 0x138b3a8, GetProcAddress: 0x138b290, SteamGameServer: 0x138bc34 };
    const puertoJuego = 7777, puertoSteam = 8766, puertoConsulta = 27015, modoServidor = 2; // eServerModeAuthentication
    const b = []; const arreglos = []; const textos = {};
    const d32 = (v) => { b.push(v & 255, (v >>> 8) & 255, (v >>> 16) & 255, (v >>> 24) & 255); };
    const pushTexto = (t) => { b.push(0x68); arreglos.push([b.length, t]); d32(0); };
    const callIat = (a) => { b.push(0xff, 0x15); d32(a); };
    const guardarEax = (a) => { b.push(0xa3); d32(a); };
    const obtener = (nombre) => { pushTexto(nombre); b.push(0x56, 0xff, 0xd7); }; // push nombre; push esi; call edi
    callIat(IAT.SteamAPI_Init);                 // la llamada original
    b.push(0x60);                               // pushad
    pushTexto('steam_api'); callIat(IAT.LoadLibraryA); b.push(0x8b, 0xf0);   // esi = módulo
    b.push(0x8b, 0x3d); d32(IAT.GetProcAddress);                              // edi = GetProcAddress
    obtener('SteamGameServer_Init');
    pushTexto('1.0.0.0'); b.push(0x6a, modoServidor);
    b.push(0x68); d32(puertoConsulta); b.push(0x68); d32(puertoJuego); b.push(0x68); d32(puertoSteam); b.push(0x6a, 0);
    b.push(0xff, 0xd0, 0x83, 0xc4, 0x18);       // call eax; add esp,24
    b.push(0x84, 0xc0, 0x74); const salto = b.length; b.push(0); // test al,al; jz fin
    callIat(IAT.SteamGameServer); guardarEax(0x1993f68);
    obtener('SteamGameServerNetworking'); b.push(0xff, 0xd0); guardarEax(0x1993f7c);
    obtener('SteamGameServerStats'); b.push(0xff, 0xd0); guardarEax(0x1993f70);
    obtener('SteamGameServerUtils'); b.push(0xff, 0xd0); guardarEax(0x1993f80);
    b.push(0xc7, 0x05); d32(0x1993f48); d32(1); // GSteamworksGameServerInitialized = 1
    b[salto] = b.length - (salto + 1);
    b.push(0x61);                               // popad
    b.push(0xe9); d32((BASE + 0x944ced) - (cuevaVa + b.length + 4)); // volver
    for (const [pos, t] of arreglos) {
      if (!(t in textos)) { textos[t] = cuevaVa + b.length; for (const c of Buffer.from(t + '\0', 'latin1')) b.push(c); }
      const v = textos[t]; b[pos] = v & 255; b[pos + 1] = (v >>> 8) & 255; b[pos + 2] = (v >>> 16) & 255; b[pos + 3] = (v >>> 24) & 255;
    }
    if (cuevaRva + b.length > fin) { console.log('El código agregado no entra en el hueco (' + b.length + ' bytes).'); process.exit(1); }
    const hueco = copia.subarray(cuevaRva - DELTA, fin - DELTA);
    if (hueco.some((x) => x !== 0)) { console.log('El hueco de .text no está vacío; no generé NosgothServidor.exe.'); process.exit(1); }
    Buffer.from(b).copy(copia, cuevaRva - DELTA);
    // Gancho: "call [SteamAPI_Init]" (6 bytes) -> "jmp cueva; nop"
    const gancho = 0x944ce7 - DELTA;
    if (copia.subarray(gancho, gancho + 6).toString('hex') !== 'ff151cbc3801') { console.log('No reconozco la llamada a SteamAPI_Init.'); process.exit(1); }
    const rel = cuevaVa - (BASE + 0x944ce7 + 5);
    Buffer.from([0xe9, rel & 255, (rel >>> 8) & 255, (rel >>> 16) & 255, (rel >>> 24) & 255, 0x90]).copy(copia, gancho);
    // Beacon anfitrión (TCP): crear un socket normal en vez de uno P2P de Steam. El cliente, cuando el servidor es
    // dedicado, se conecta por TCP común a ServerIP:BeaconPort; con el socket P2P el puerto nunca se abre.
    const bea = 0x83436e - DELTA;
    if (copia.subarray(bea, bea + 2).toString('hex') !== 'ffd2') { console.log('No reconozco la consulta de P2P del beacon.'); process.exit(1); }
    Buffer.from('33c0', 'hex').copy(copia, bea);
    // Sockets de Steam (constructor en RVA 0x954900): crearlos con la identidad y la interfaz de red del GAME SERVER
    // (GSteamGameServer->GetSteamID y GSteamGameServerNetworking) en vez de las del usuario. Sin esto el servidor
    // escucha con el id del usuario, el cliente se conecta al id del game server y la conexión al mapa queda muda.
    for (const [rva, viejo, nuevo] of [
      [0x954908, '8b0d543f9901', '8b0d683f9901'], // GSteamUser -> GSteamGameServer
      [0x954917, '8b4008', '8b4028'],             // GetSteamID: entrada 2 de ISteamUser -> entrada 10 de ISteamGameServer
      [0x95493e, '8b3d783f9901', '8b3d7c3f9901'], // GSteamNetworking -> GSteamGameServerNetworking
    ]) {
      const o = rva - DELTA;
      if (copia.subarray(o, o + viejo.length / 2).toString('hex') !== viejo) { console.log('No reconozco el constructor de sockets de Steam en ' + rva.toString(16)); process.exit(1); }
      Buffer.from(nuevo, 'hex').copy(copia, o);
    }
    // CreateInternetGame: publicar siempre el servidor en Steam (la opción bPublishGameServer viene apagada).
    const pub = 0x9760cf - DELTA;
    if (copia.subarray(pub, pub + 6).toString('hex') !== '0f84fc000000') { console.log('No reconozco el salto de bPublishGameServer.'); process.exit(1); }
    Buffer.alloc(6, 0x90).copy(copia, pub);
  }
  if (!fs.existsSync(servidor) || !fs.readFileSync(servidor).equals(copia)) {
    fs.writeFileSync(servidor, copia);
    console.log('Generado ' + servidor);
  } else console.log('NosgothServidor.exe ya está al día.');
}
