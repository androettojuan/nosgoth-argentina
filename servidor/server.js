// Emulador del backend Phosphorous de Nosgoth.
// Objetivo de esta versión: responder lo mínimo para que el juego avance y REGISTRAR
// todo lo que pide, para descubrir los formatos que faltan (ver docs/protocolo-phosphorous.md).
'use strict';
const http = require('http');
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { URL } = require('url');
const ws = require('./ws');
// El módulo del Online Suite se recarga si cambia el archivo (para experimentar sin reiniciar).
let osMtime = 0, osMod = null;
const onlineSuite = { manejar(ctx, res) {
  const f = require.resolve('./onlinesuite');
  const m = fs.statSync(f).mtimeMs;
  if (m !== osMtime) { delete require.cache[f]; osMod = require('./onlinesuite'); osMtime = m; }
  return osMod.manejar(ctx, res);
} };

const PORT = Number(process.env.PUERTO || 3000);
const DEMORA_LOGIN_MS = Number(process.env.DEMORA_LOGIN_MS || 0);
// '::' escucha en IPv6 e IPv4 a la vez (el componente usa "localhost", que puede ser ::1).
const HOST = process.env.HOST || '::';
const LOG_DIR = path.join(__dirname, 'logs');
fs.mkdirSync(LOG_DIR, { recursive: true });
const LOG_FILE = path.join(LOG_DIR, 'trafico-' + new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-') + '.jsonl');

// ---------------------------------------------------------------- registro
function log(tipo, datos) {
  const linea = { t: new Date().toISOString(), tipo, ...datos };
  fs.appendFileSync(LOG_FILE, JSON.stringify(linea) + '\n');
  const resumen = datos.resumen || '';
  console.log(`[${linea.t.slice(11, 23)}] ${tipo.padEnd(10)} ${resumen}`);
}

// ---------------------------------------------------------------- estado
let nextSemId = 1001;
let nextPartyId = 5001;
const usersBySemId = new Map();   // semId -> usuario
const usersByKey = new Map();     // 'steam:<id>' | 'eims:<tok>' | 'email:<x>' -> usuario
const sessions = new Map();       // sid -> semId
const parties = new Map();        // partyId -> { partyId, leader: semId, members: [semId], invites: Set }
const playerSockets = new Map();  // semId -> Set<WsConn>
const serverSockets = new Map();  // serverId -> Set<WsConn>
const origenJugador = new Map();  // semId -> IP desde la que abrió su WebSocket (para elegir qué IP darle del servidor)
const esLocal = (ip) => /^(127\.|::1$)/.test(String(ip || '').replace(/^::ffff:/, ''));
// Jugador de la misma red que el servidor: misma subred /24 que IP_LOCAL. La puerta de enlace queda afuera: hay routers
// que presentan las conexiones que entran de internet con su propia IP interna (y a ese jugador le toca la IP pública).
const esRedLocal = (ip) => {
  const o = String(ip || '').replace(/^::ffff:/, '');
  const local = process.env.IP_LOCAL || '';
  const red = local.split('.').slice(0, 3).join('.');
  if (!red || !o.startsWith(red + '.')) return false;
  return o !== (process.env.IP_PUERTA || red + '.1');
};
const servers = new Map();        // serverId -> { serverId, token, registradoEn }
const presence = new Map();       // semId -> [presence]

// Los usuarios se guardan en datos/usuarios.json: el número (semId) de cada jugador tiene que ser siempre el mismo,
// porque su inventario, personajes y billetera se guardan con ese número.
const USUARIOS_FILE = path.join(__dirname, 'datos', 'usuarios.json');
const AVATARES_DIR = path.join(__dirname, 'datos', 'avatares');
const PERSISTIR = ['semId', 'steamId', 'nickname', 'email', 'eims', 'avatarVer', 'claves'];

function guardarUsuarios() {
  const lista = [...usersBySemId.values()].map((u) => Object.fromEntries(PERSISTIR.map((k) => [k, u[k]])));
  fs.mkdirSync(path.dirname(USUARIOS_FILE), { recursive: true });
  fs.writeFileSync(USUARIOS_FILE + '.tmp', JSON.stringify(lista, null, 1));
  fs.renameSync(USUARIOS_FILE + '.tmp', USUARIOS_FILE);
}

function indexar(u, key) {
  for (const k of [key, 'steam:' + u.steamId, 'eims:' + u.eims]) {
    if (!k) continue;
    usersByKey.set(k, u);
    if (!u.claves.includes(k)) u.claves.push(k);
  }
}

function getOrCreateUser(key, datos) {
  let u = usersByKey.get(key);
  let cambio = false;
  if (!u) {
    const semId = nextSemId++;
    u = {
      semId,
      steamId: datos.steamId || String(76561190000000000n + BigInt(semId)),
      nickname: datos.nickname || ('Jugador' + semId),
      email: datos.email || `jugador${semId}@revival.local`,
      eims: datos.eims || ('eims-' + semId),
      avatarVer: 0,
      claves: [],
      partyId: null,
      gameData: '',
    };
    usersBySemId.set(semId, u);
    log('usuario', { resumen: `nuevo usuario ${u.nickname} (semId ${semId}, steamId ${u.steamId})`, usuario: u });
    cambio = true;
  }
  const antes = u.claves.length;
  indexar(u, key);
  if (cambio || u.claves.length !== antes) guardarUsuarios();
  return u;
}

try {
  for (const x of JSON.parse(fs.readFileSync(USUARIOS_FILE, 'utf8'))) {
    const u = { ...x, claves: x.claves || [], avatarVer: x.avatarVer || 0, partyId: null, gameData: '' };
    usersBySemId.set(u.semId, u);
    for (const k of u.claves) usersByKey.set(k, u); // alias guardados (otros tokens o ids del mismo jugador)
    indexar(u, null);
    if (u.semId >= nextSemId) nextSemId = u.semId + 1;
  }
} catch (e) {
  if (e.code !== 'ENOENT') console.log('No pude leer usuarios.json: ' + e.message);
}

// Avatar PNG de 64x64 generado en memoria (Gaia descarga el avatar; una URL vacía lo hace fallar).
const zlib = require('zlib');
function crearPng(w, h, r, g, b) {
  const crcTabla = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
  const crc = (bufs) => { let c = 0xffffffff; for (const bb of bufs) for (const x of bb) c = crcTabla[(c ^ x) & 0xff] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
  const chunk = (tipo, datos) => { const t = Buffer.from(tipo); const l = Buffer.alloc(4); l.writeUInt32BE(datos.length); const cc = Buffer.alloc(4); cc.writeUInt32BE(crc([t, datos])); return Buffer.concat([l, t, datos, cc]); };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr[8] = 8; ihdr[9] = 2;
  const fila = Buffer.alloc(1 + w * 3); for (let x = 0; x < w; x++) { fila[1 + x * 3] = r; fila[2 + x * 3] = g; fila[3 + x * 3] = b; }
  const crudo = Buffer.concat(Array.from({ length: h }, () => fila));
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(crudo)), chunk('IEND', Buffer.alloc(0))]);
}
const AVATAR_PNG = crearPng(64, 64, 120, 20, 20);
// La versión va en el nombre del archivo para que Gaia no use una foto vieja guardada en caché.
const avatarUrl = (u) => `http://localhost/avatar/${u.semId}-${u.avatarVer || 0}.png`;

function accountJson(u) {
  return {
    semId: u.semId,
    steamId: u.steamId,
    email: u.email,
    longTermToken: u.eims,
    semData: { session: { eims: u.eims, account: {
      nickname: u.nickname, country_code: 'AR', email_confirmed: 1, avatar_url: avatarUrl(u),
    } } },
    // Campos del formato del launcher / Gaia (UserJsonObject: semId, nickname, displayName, avatarUrl):
    id: String(u.semId), name: u.nickname, nickname: u.nickname, displayName: u.nickname, avatarUrl: avatarUrl(u),
  };
}

function playerJson(semId, p0) {
  const u = usersBySemId.get(semId);
  // Gaia (PartyUserObject) lee semId, platform y gamedata como texto: con números falla y el grupo queda sin ID.
  return { semId: String(semId), steamId: u ? u.steamId : '', platform: 'steam', name: u ? u.nickname : '', gameData: (p0 && p0.gamedata && p0.gamedata[semId]) || '' };
}

function partyJson(p, ctx) {
  // Gaia (cpprest, cabecera EIMS) lee los IDs como texto; el componente Phosphorous (.NET) los lee como números.
  const gaia = !!(ctx && ctx.headers && ctx.headers.eims);
  const usuario = (m) => {
    const j = playerJson(m, p);
    return gaia ? j : Object.assign(j, { semId: Number(j.semId) });
  };
  return {
    partyId: gaia ? String(p.partyId) : p.partyId,
    leader: usuario(p.leader),
    members: p.members.map(usuario),
    invites: gaia ? [...p.invites].map(String) : [...p.invites].map((m) => playerJson(m, p)),
  };
}

// ---------------------------------------------------------------- utilidades HTTP
function parseCookies(h) {
  const out = {};
  (h || '').split(';').forEach((p) => {
    const i = p.indexOf('=');
    if (i > 0) out[p.slice(0, i).trim()] = decodeURIComponent(p.slice(i + 1).trim());
  });
  return out;
}

function send(res, status, obj, extraHeaders = {}) {
  const body = obj === undefined ? '' : (typeof obj === 'string' ? obj : JSON.stringify(obj));
  res.writeHead(status, { 'Content-Type': 'application/json; charset=utf-8', 'Content-Length': Buffer.byteLength(body), ...extraHeaders });
  res.end(body);
  return { status, body };
}

function error(res, status, message) {
  // El componente revienta si el cuerpo de error no es JSON: siempre {code, message}.
  return send(res, status, { code: status, message });
}

function currentUser(ctx) {
  const sid = ctx.cookies.sid;
  if (sid && sessions.has(sid)) return usersBySemId.get(sessions.get(sid));
  const eims = ctx.headers.eims || ctx.cookies.EIMS || ctx.cookies.eims;
  if (eims && usersByKey.has('eims:' + eims)) return usersByKey.get('eims:' + eims);
  if (eims) return getOrCreateUser('eims:' + eims, { eims });
  return null;
}

function newSession(u) {
  const sid = crypto.randomBytes(12).toString('hex');
  sessions.set(sid, u.semId);
  return { 'Set-Cookie': `sid=${sid}; Path=/` };
}

// ---------------------------------------------------------------- notificaciones
function notifyPlayer(semId, msg) {
  const set = playerSockets.get(semId);
  const text = typeof msg === 'string' ? msg : JSON.stringify(msg);
  let n = 0;
  if (set) for (const c of set) if (c.send(text)) n++;
  log('ws-envio', { resumen: `-> jugador ${semId} (${n} conexiones): ${text.slice(0, 150)}`, semId, mensaje: text });
  return n;
}

function notifyServer(serverId, msg) {
  const set = serverSockets.get(serverId);
  const text = typeof msg === 'string' ? msg : JSON.stringify(msg);
  let n = 0;
  if (set) for (const c of set) if (c.send(text)) n++;
  log('ws-envio', { resumen: `-> servidor ${serverId} (${n} conexiones): ${text.slice(0, 150)}`, serverId, mensaje: text });
  return n;
}

// IP que se les da a los jugadores para entrar al servidor dedicado, según desde dónde se conectan:
// esta misma PC -> 127.0.0.1; la red de la casa -> IP_LOCAL; el resto (internet, Tailscale) -> IP_SERVIDOR_JUEGO
// (la pública o la de Tailscale). Sin variables se usa la que informó el servidor.
const matchmaker = require('./matchmaking').crear({
  log, notifyPlayer, notifyServer,
  // IPv4 que va en la reserva (la conexión real es por Steam P2P usando el id del game server; ver matchmaking.js).
  ipPublica: (sv, semId) => {
    const origen = origenJugador.get(semId);
    // Diagnóstico: datos/forzar-ip.txt obliga a dar esa IP a todos (para reproducir en la PC del servidor lo que ve un jugador de afuera).
    try { const f = fs.readFileSync(path.join(__dirname, 'datos', 'forzar-ip.txt'), 'utf8').trim(); if (f) return f; } catch (e) {}
    if (esLocal(origen)) return '127.0.0.1';
    if (process.env.IP_LOCAL && esRedLocal(origen)) return process.env.IP_LOCAL;
    return process.env.IP_SERVIDOR_JUEGO || (/^\d+\.\d+\.\d+\.\d+$/.test(sv.IP || '') && sv.IP !== '0.0.0.0' ? sv.IP : '127.0.0.1');
  },
});

function notifyParty(p, msg, exceptSemId) {
  for (const m of p.members) if (m !== exceptSemId) notifyPlayer(m, msg);
}

// ---------------------------------------------------------------- rutas
// Cada handler devuelve el resultado de send()/error().
const routes = {
  // --- login / sesión (componente in-game)
  'POST /user/login/steam': (ctx, res) => {
    const steamId = ctx.query.steamId;
    if (!steamId) return error(res, 400, 'steamId requerido');
    // El juego manda como "steamId" el número de jugador (semId) que obtuvo antes con su token: es el mismo usuario.
    const u = usersBySemId.get(Number(steamId)) || getOrCreateUser('steam:' + steamId, { steamId });
    // El script consulta el estado de la cuenta SEM (Online Suite) poco después de este login y se rinde
    // si todavía no llegó. Demoramos la respuesta para que el login SEM termine antes.
    const cuerpo = accountJson(u), cabeceras = newSession(u);
    setTimeout(() => send(res, 200, cuerpo, cabeceras), DEMORA_LOGIN_MS);
    return { status: 200, body: `(respuesta demorada ${DEMORA_LOGIN_MS} ms)` };
  },
  'POST /user/login/test': (ctx, res) => routes['POST /user/login/steam'](ctx, res),
  'POST /user/login/ltt': (ctx, res) => {
    const tok = ctx.query.longTermToken || 'anonimo';
    const u = getOrCreateUser('eims:' + tok, { eims: tok });
    return send(res, 200, accountJson(u), newSession(u));
  },
  'POST /user/login': (ctx, res) => {
    const email = ctx.query.email || 'anonimo@revival.local';
    const u = getOrCreateUser('email:' + email, { email });
    return send(res, 200, accountJson(u), newSession(u));
  },
  'GET /user/session_validate': (ctx, res) => {
    const u = currentUser(ctx);
    return u ? send(res, 200, accountJson(u)) : error(res, 401, 'Sesión inválida');
  },
  'POST /user/logout': (ctx, res) => send(res, 200, {}),
  // Formato launcher/Gaia: GET /user con cabecera EIMS
  'GET /user': (ctx, res) => {
    const u = currentUser(ctx);
    return u ? send(res, 200, accountJson(u)) : error(res, 401, 'Sin token EIMS');
  },
  'GET /users': (ctx, res) => {
    const ids = String(ctx.query.ids || '').split(',').filter(Boolean).map(Number);
    return send(res, 200, ids.map((id) => usersBySemId.get(id)).filter(Boolean).map(accountJson));
  },
  'GET /user/recentplayers': (ctx, res) => send(res, 200, []),

  // --- amigos: todos los usuarios conectados son "amigos" para simplificar
  'GET /friends': (ctx, res) => {
    const me = currentUser(ctx);
    const friends = [...usersBySemId.values()].filter((u) => !me || u.semId !== me.semId).map((u) => ({
      semId: u.semId, name: u.nickname, avatarUrl: '', steamId: u.steamId,
      isOnline: playerSockets.get(u.semId)?.size ? 1 : 0,
    }));
    return send(res, 200, { friends, requests: [] });
  },
  'GET /friends/search': (ctx, res) => send(res, 200, []),
  'PUT /friends': (ctx, res) => send(res, 200, {}),
  'PATCH /friends': (ctx, res) => send(res, 200, {}),
  'DELETE /friends': (ctx, res) => send(res, 200, {}),
  'POST /friends/chat': (ctx, res) => {
    const me = currentUser(ctx);
    const target = Number(ctx.query.targetUserId);
    if (me) notifyPlayer(target, { id: 'FriendChat', name: me.nickname, semId: me.semId, steamId: me.steamId, message: ctx.query.message || '' });
    return send(res, 200, {});
  },

  // --- party
  'POST /party': (ctx, res) => {
    const me = currentUser(ctx);
    if (!me) return error(res, 401, 'No autenticado');
    leaveParty(me, false);
    const p = { partyId: nextPartyId++, leader: me.semId, members: [me.semId], invites: new Set() };
    parties.set(p.partyId, p);
    me.partyId = p.partyId;
    return send(res, 200, partyJson(p, ctx));
  },
  'GET /party': (ctx, res) => {
    const me = currentUser(ctx);
    if (!me) return error(res, 401, 'No autenticado');
    let p = me.partyId && parties.get(me.partyId);
    if (!p) { // Si no tiene party, se le crea una propia (el juego parece esperar siempre una).
      p = { partyId: nextPartyId++, leader: me.semId, members: [me.semId], invites: new Set() };
      parties.set(p.partyId, p); me.partyId = p.partyId;
    }
    return send(res, 200, partyJson(p, ctx));
  },
  'PUT /party/member': (ctx, res) => joinPartyRoute(ctx, res, parties.get(Number(ctx.query.partyId))),
  'PUT /party/member/steam': (ctx, res) => {
    const leader = usersByKey.get('steam:' + ctx.query.leaderSteamId);
    return joinPartyRoute(ctx, res, leader && parties.get(leader.partyId));
  },
  'DELETE /party/member': (ctx, res) => {
    const me = currentUser(ctx);
    if (!me) return error(res, 401, 'No autenticado');
    if (ctx.query.semId) {
      const target = ctx.query.useSteam === 'true' ? usersByKey.get('steam:' + ctx.query.semId) : usersBySemId.get(Number(ctx.query.semId));
      if (target && target.semId !== me.semId) { leaveParty(target, true); return send(res, 200, {}); }
    }
    leaveParty(me, false);
    return send(res, 200, {});
  },
  'POST /party/member/invite': (ctx, res) => {
    const me = currentUser(ctx);
    const p = me && parties.get(me.partyId);
    if (!p) return error(res, 404, 'Party not found');
    const ids = (ctx.body && ctx.body.semIds) || [];
    for (const raw of ids) {
      const target = ctx.query.useSteam === 'true' ? usersByKey.get('steam:' + raw) : usersBySemId.get(Number(raw));
      if (!target) continue;
      p.invites.add(target.semId);
      notifyPlayer(target.semId, { id: 'PartyInvite', partyId: p.partyId, leaderName: me.nickname, leaderSteamId: me.steamId });
    }
    return send(res, 200, {});
  },
  'POST /party/member/reject': (ctx, res) => {
    const me = currentUser(ctx);
    const p = parties.get(Number(ctx.query.partyId));
    if (p && me) p.invites.delete(me.semId);
    return send(res, 200, {});
  },
  'POST /party/message': (ctx, res) => {
    const me = currentUser(ctx);
    const p = me && parties.get(me.partyId);
    if (p) notifyParty(p, { id: 'PartyChat', senderSemId: me.semId, senderSteamId: me.steamId, senderName: me.nickname, message: (ctx.body && ctx.body.message) || '' }, me.semId);
    return send(res, 200, {});
  },
  'PUT /party/member/gamedata': (ctx, res) => {
    const me = currentUser(ctx);
    if (!me) return error(res, 401, 'No autenticado');
    me.gameData = (ctx.body && ctx.body.gameData) || '';
    const p = parties.get(me.partyId);
    if (p) notifyParty(p, { id: 'GameData', semId: me.semId, steamId: me.steamId, name: me.nickname, gameData: me.gameData }, me.semId);
    return send(res, 200, {});
  },

  // --- presencia
  'PUT /presence': (ctx, res) => {
    const me = currentUser(ctx);
    if (me) presence.set(me.semId, [{ semId: me.semId, type: ctx.query.type || '', appName: ctx.query.appName || '', valueId: ctx.query.valueId || '', value: ctx.query.value || '' }]);
    return send(res, 200, {});
  },
  'GET /presence': (ctx, res) => {
    const me = currentUser(ctx);
    const id = Number(ctx.query.targetSemId) || (me && me.semId);
    return send(res, 200, presence.get(id) || []);
  },
  'POST /presence': (ctx, res) => send(res, 200, {}),

  // --- matchmaking: por ahora sólo se registra. La respuesta se manda a mano
  // con /__admin/notificar mientras descubrimos el formato.
  'POST /matchmaking': (ctx, res) => {
    const serverId = ctx.query.serverId || ctx.cookies.ds_serverId;
    const me = serverId ? null : currentUser(ctx);
    const quien = serverId ? `servidor ${serverId}` : (me ? `jugador ${me.semId}` : 'desconocido');
    let data = ctx.body && ctx.body.data;
    try { data = JSON.parse(data); } catch (_) { /* queda como string */ }
    log('matchmak', { resumen: `pedido de ${quien}: ${JSON.stringify(data).slice(0, 300)}`, quien, data });
    // La respuesta real viaja por el WebSocket; se manda un instante después de contestar el HTTP.
    setTimeout(() => {
      try { matchmaker.manejar({ data, serverId, me, semIdDe: (id) => (usersByKey.get('steam:' + id) || {}).semId }); }
      catch (e) { log('error', { resumen: 'matchmaking: ' + e.stack }); }
    }, 50);
    return send(res, 200, {});
  },
  'POST /dedicated_server': (ctx, res) => {
    const serverId = ctx.query.serverId;
    servers.set(serverId, { serverId, token: ctx.cookies.ds_info, registradoEn: new Date().toISOString() });
    log('servidor', { resumen: `servidor dedicado registrado: ${serverId}`, serverId, token: ctx.cookies.ds_info });
    return send(res, 200, {});
  },
  'DELETE /dedicated_server': (ctx, res) => {
    servers.delete(ctx.query.serverId);
    log('servidor', { resumen: `servidor dedicado dado de baja: ${ctx.query.serverId}` });
    return send(res, 200, {});
  },

  // --- otros
  'GET /entitlement': (ctx, res) => send(res, 200, [{ branchName: 'Production' }]),
  'GET /packages': (ctx, res) => send(res, 200, []),
  'GET /relationships': (ctx, res) => send(res, 200, []),
  'GET /conversations/user': (ctx, res) => send(res, 200, []),

  // Página que carga el launcher original (CEF) si se lo apunta acá.
  'GET /nosgoth': (ctx, res) => {
    const html = fs.readFileSync(path.join(__dirname, 'launcher.html'), 'utf8');
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end(html);
    return { status: 200, body: '(html)' };
  },

  // --- Mi perfil: nombre y foto de cada jugador (página en /perfil, el token va en la parte # de la dirección)
  'GET /perfil': (ctx, res) => {
    const html = fs.readFileSync(path.join(__dirname, 'perfil.html'));
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Content-Length': html.length });
    res.end(html);
    return { status: 200, body: '(html)' };
  },
  'GET /perfil/datos': (ctx, res) => {
    const u = usersByKey.get('eims:' + (ctx.headers['x-token'] || ''));
    if (!u) return error(res, 404, 'No encontré tu cuenta: entrá al juego al menos una vez con Jugar.bat.');
    return send(res, 200, { nickname: u.nickname, avatar: `/avatar/${u.semId}-${u.avatarVer || 0}.png` });
  },
  'POST /perfil/datos': (ctx, res) => {
    const u = usersByKey.get('eims:' + (ctx.headers['x-token'] || ''));
    if (!u) return error(res, 404, 'No encontré tu cuenta: entrá al juego al menos una vez con Jugar.bat.');
    const b = ctx.body || {};
    if (b.nickname !== undefined) {
      const nombre = String(b.nickname).trim();
      // El nombre viaja dentro de la URL del mapa (?Name=...): sin espacios ni signos que la rompan.
      if (!/^[\p{L}\p{N}_\-.]{3,20}$/u.test(nombre)) return error(res, 400, 'El nombre tiene que tener de 3 a 20 letras o números, sin espacios (podés usar _ - .).');
      u.nickname = nombre;
    }
    if (b.imagen) {
      const m = /^data:image\/png;base64,(.+)$/.exec(String(b.imagen));
      const png = m && Buffer.from(m[1], 'base64');
      if (!png || png.length > 400000 || png.readUInt32BE(0) !== 0x89504e47) return error(res, 400, 'La foto no es válida.');
      fs.mkdirSync(AVATARES_DIR, { recursive: true });
      fs.writeFileSync(path.join(AVATARES_DIR, u.semId + '.png'), png);
      u.avatarVer = (u.avatarVer || 0) + 1;
    }
    guardarUsuarios();
    log('usuario', { resumen: `perfil de ${u.semId} actualizado: ${u.nickname}${b.imagen ? ' (foto nueva)' : ''}` });
    return send(res, 200, { nickname: u.nickname, avatar: `/avatar/${u.semId}-${u.avatarVer || 0}.png` });
  },

  // --- administración (para experimentar)
  'GET /__admin/estado': (ctx, res) => send(res, 200, {
    usuarios: [...usersBySemId.values()].map((u) => ({ ...u, conexionesWs: playerSockets.get(u.semId)?.size || 0 })),
    parties: [...parties.values()].map(partyJson),
    matchmaking: { servidores: [...matchmaker.servidores.values()], tickets: [...matchmaker.tickets.values()] },
    servidores: [...servers.values()].map((s) => ({ ...s, conexionesWs: serverSockets.get(s.serverId)?.size || 0 })),
    log: LOG_FILE,
  }),
  // Cuerpo: { "a": "todos" | "jugador:<semId>" | "servidor:<serverId>", "mensaje": {...} }
  'POST /__admin/notificar': (ctx, res) => {
    const { a, mensaje } = ctx.body || {};
    if (!a || mensaje === undefined) return error(res, 400, 'Faltan "a" y "mensaje"');
    let n = 0;
    if (a === 'todos') { for (const id of playerSockets.keys()) n += notifyPlayer(id, mensaje); }
    else if (a.startsWith('jugador:')) n = notifyPlayer(Number(a.slice(8)), mensaje);
    else if (a.startsWith('servidor:')) n = notifyServer(a.slice(9), mensaje);
    return send(res, 200, { enviados: n });
  },
};

function joinPartyRoute(ctx, res, p) {
  const me = currentUser(ctx);
  if (!me) return error(res, 401, 'No autenticado');
  if (!p) return error(res, 404, 'Party not found');
  leaveParty(me, false);
  p.invites.delete(me.semId);
  if (!p.members.includes(me.semId)) p.members.push(me.semId);
  me.partyId = p.partyId;
  notifyParty(p, { id: 'JoinParty', semId: me.semId, name: me.nickname, steamId: me.steamId }, me.semId);
  return send(res, 200, partyJson(p, ctx));
}

function leaveParty(u, forced) {
  const p = u.partyId && parties.get(u.partyId);
  u.partyId = null;
  if (!p) return;
  p.members = p.members.filter((m) => m !== u.semId);
  notifyParty(p, { id: 'LeaveParty', semId: u.semId, name: u.nickname, steamId: u.steamId, forced });
  if (forced) notifyPlayer(u.semId, { id: 'LeaveParty', semId: u.semId, name: u.nickname, steamId: u.steamId, forced: true });
  if (p.members.length === 0) { parties.delete(p.partyId); return; }
  if (p.leader === u.semId) p.leader = p.members[0];
}

// ---------------------------------------------------------------- servidor HTTP
const server = http.createServer((req, res) => {
  const chunks = [];
  req.on('data', (c) => chunks.push(c));
  req.on('end', () => {
    const raw = Buffer.concat(chunks).toString('utf8');
    const url = new URL(req.url, 'http://x');
    // El componente no codifica la query: se parsea a mano para no perder caracteres.
    const query = {};
    (req.url.split('?')[1] || '').split('&').forEach((kv) => {
      if (!kv) return;
      const i = kv.indexOf('=');
      const k = i < 0 ? kv : kv.slice(0, i);
      const v = i < 0 ? '' : kv.slice(i + 1);
      try { query[decodeURIComponent(k)] = decodeURIComponent(v.replace(/\+/g, ' ')); } catch (_) { query[k] = v; }
    });
    let body = null;
    if (raw) {
      try { body = JSON.parse(raw); } catch (_) { body = Object.fromEntries(new URLSearchParams(raw)); }
    }
    const ctx = { method: req.method, path: url.pathname.replace(/\/+$/, '') || '/', query, body, raw, headers: req.headers, cookies: parseCookies(req.headers.cookie) };
    const key = `${req.method} ${ctx.path}`;
    // Administración sólo desde esta PC (el emulador puede quedar expuesto a internet); afuera sólo se ve si está vivo.
    if (ctx.path.startsWith('/__admin') && !esLocal(req.socket.remoteAddress)) {
      if (key === 'GET /__admin/estado') send(res, 200, { ok: true }); else error(res, 403, 'Sólo desde la PC del servidor');
      return;
    }
    const handler = routes[key];
    let result;
    try {
      if (ctx.path.startsWith('/avatar/')) {
        const semId = parseInt(ctx.path.slice(8), 10);
        let png = AVATAR_PNG;
        try { png = fs.readFileSync(path.join(AVATARES_DIR, semId + '.png')); } catch (_) { /* sin foto propia */ }
        res.writeHead(200, { 'Content-Type': 'image/png', 'Content-Length': png.length, 'Cache-Control': 'no-cache' });
        res.end(png);
        log('http', { resumen: `${key} -> 200 (avatar)` });
        return;
      }
      const os = onlineSuite.manejar(ctx, res);
      if (os) {
        // Las imágenes de ítems llegan de a cientos (una por producto): no se registran.
        if (os.op === 'DownloadImage') return;
        log(os.desconocida ? 'os-NUEVA' : 'os', {
          resumen: `${key}${req.url.includes('?') ? '?' + req.url.split('?')[1] : ''} -> ${os.status}${os.desconocida ? '  (operación no implementada)' : ''}`,
          metodo: req.method, url: req.url, cabeceras: req.headers, cuerpo: raw, respuesta: os,
        });
        return;
      }
      if (handler) result = handler(ctx, res);
      else result = send(res, 200, {}); // Ruta desconocida: 200 vacío y queda registrada para estudiarla.
    } catch (e) {
      result = error(res, 500, 'Error interno: ' + e.message);
    }
    if (!ctx.path.startsWith('/__admin')) {
      log(handler ? 'http' : 'http-NUEVA', {
        resumen: `${key}${req.url.includes('?') ? '?' + req.url.split('?')[1] : ''} -> ${result.status}${handler ? '' : '  (ruta no implementada)'}`,
        metodo: req.method, url: req.url, cabeceras: req.headers, cuerpo: raw.length > 4000 ? `(${raw.length} bytes)` : raw, respuesta: result,
      });
    }
  });
});

// Conexiones que no son HTTP válido (por ejemplo, alguien hablando TLS/HTTPS a este puerto).
server.on('clientError', (err, socket) => {
  log('http-ERROR', { resumen: `conexión inválida: ${err.code || err.message}${err.rawPacket ? ' primeros bytes ' + err.rawPacket.subarray(0, 12).toString('hex') : ''}` });
  try { socket.end('HTTP/1.1 400 Bad Request\r\n\r\n'); } catch (_) { /* nada */ }
});

server.on('upgrade', (req, socket) => {
  const cookies = parseCookies(req.headers.cookie);
  const url = req.url;
  let kind, id;
  if (cookies.ds_serverId || cookies.ds_info) {
    kind = 'servidor'; id = cookies.ds_serverId || 'sin-id';
  } else {
    const u = currentUser({ cookies, headers: req.headers });
    kind = 'jugador'; id = u ? u.semId : 0;
    origenJugador.set(id, socket.remoteAddress);
  }
  log('ws-abre', { resumen: `${kind} ${id} abrió WebSocket en ${url} desde ${socket.remoteAddress}`, url, cabeceras: req.headers });
  const conn = ws.accept(req, socket, (ev, data) => {
    if (ev === 'message') log('ws-recibe', { resumen: `<- ${kind} ${id}: ${String(data).slice(0, 200)}`, kind, id, mensaje: data });
    if (ev === 'close') {
      const map = kind === 'servidor' ? serverSockets : playerSockets;
      map.get(id)?.delete(conn);
      log('ws-cierra', { resumen: `${kind} ${id} cerró WebSocket (${data})` });
    }
  });
  if (!conn) return;
  const map = kind === 'servidor' ? serverSockets : playerSockets;
  if (!map.has(id)) map.set(id, new Set());
  map.get(id).add(conn);
});

// Gaia descarga los avatares ignorando el puerto de la URL (va al 80), así que también escuchamos ahí.
const PUERTO_AVATARES = Number(process.env.PUERTO_AVATARES || 80);
if (PUERTO_AVATARES && PUERTO_AVATARES !== PORT) {
  const server80 = http.createServer((req, res) => server.emit('request', req, res));
  server80.on('upgrade', (req, socket, head) => server.emit('upgrade', req, socket, head));
  server80.on('error', (e) => console.log(`No pude escuchar en el puerto ${PUERTO_AVATARES} (${e.code}); los avatares pueden fallar.`));
  server80.listen(PUERTO_AVATARES, HOST, () => console.log(`También escuchando en el puerto ${PUERTO_AVATARES} (avatares)`));
}

server.listen(PORT, HOST, () => {
  console.log(`Emulador Phosphorous escuchando en http://${HOST}:${PORT}`);
  console.log(`Registro de tráfico: ${LOG_FILE}`);
  console.log('Estado:   GET  /__admin/estado');
  console.log('Notificar: POST /__admin/notificar  {"a":"todos","mensaje":{...}}');
});
