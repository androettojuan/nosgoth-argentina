// Prueba de humo: simula lo que hace el componente Phosphorous del juego.
// Uso: node prueba.js [puerto]   (con el emulador ya corriendo)
'use strict';
const http = require('http');
const crypto = require('crypto');
const PORT = Number(process.argv[2] || 3000);

function req(method, path, { cookie, body, headers = {} } = {}) {
  return new Promise((resolve, reject) => {
    const data = body ? JSON.stringify(body) : null;
    const r = http.request({ host: '127.0.0.1', port: PORT, method, path, headers: {
      ...(cookie ? { Cookie: cookie } : {}),
      ...(data ? { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(data) } : {}),
      ...headers,
    } }, (res) => {
      let t = ''; res.on('data', (c) => (t += c)); res.on('end', () => resolve({ status: res.statusCode, headers: res.headers, json: t ? JSON.parse(t) : null }));
    });
    r.on('error', reject);
    if (data) r.write(data);
    r.end();
  });
}

// Cliente WebSocket mínimo con cookies (como WebSocket4Net).
function wsConnect(cookie) {
  return new Promise((resolve, reject) => {
    const key = crypto.randomBytes(16).toString('base64');
    const r = http.request({ host: '127.0.0.1', port: PORT, path: '/', headers: {
      Connection: 'Upgrade', Upgrade: 'websocket', 'Sec-WebSocket-Version': '13', 'Sec-WebSocket-Key': key, Cookie: cookie,
    } });
    r.on('upgrade', (res, socket) => {
      const msgs = [];
      let buf = Buffer.alloc(0);
      socket.on('data', (d) => {
        buf = Buffer.concat([buf, d]);
        while (buf.length >= 2) {
          let len = buf[1] & 0x7f, off = 2;
          if (len === 126) { len = buf.readUInt16BE(2); off = 4; }
          if (buf.length < off + len) break;
          if ((buf[0] & 0x0f) === 1) msgs.push(JSON.parse(buf.subarray(off, off + len).toString()));
          buf = buf.subarray(off + len);
        }
      });
      resolve({ msgs, socket });
    });
    r.on('error', reject);
    r.end();
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let fallos = 0;
function check(nombre, cond) { console.log((cond ? 'OK   ' : 'FALLA') + ' ' + nombre); if (!cond) fallos++; }

(async () => {
  const a = await req('POST', '/user/login/steam?steamId=76561198000000001&appToken=7a82RgZz3Gr67f6ARU1A&stayLoggedIn=true');
  check('login steam devuelve 200 y cookie', a.status === 200 && /sid=/.test(a.headers['set-cookie']));
  check('login trae semData.session.account', !!a.json.semData.session.account.nickname);
  const ca = a.headers['set-cookie'][0].split(';')[0] + '; clientId=PhosphorousLauncherComponent.SEM.ClientId';

  const b = await req('POST', '/user/login/ltt?longTermToken=tokenB&appToken=x');
  const cb = b.headers['set-cookie'][0].split(';')[0];
  check('login ltt devuelve semId distinto', b.json.semId !== a.json.semId);

  const wa = await wsConnect(ca);
  const wb = await wsConnect(cb);
  check('WebSocket abre', !!wa && !!wb);

  const p = await req('POST', '/party', { cookie: ca });
  check('crear party', p.status === 200 && p.json.members.length === 1 && p.json.leader.semId === a.json.semId);

  await req('POST', '/party/member/invite?useSteam=false', { cookie: ca, body: { semIds: [String(b.json.semId)] } });
  await sleep(100);
  check('invitado recibe PartyInvite por WS', wb.msgs.some((m) => m.id === 'PartyInvite' && m.partyId === p.json.partyId));

  const j = await req('PUT', '/party/member?partyId=' + p.json.partyId, { cookie: cb });
  await sleep(100);
  check('unirse a la party', j.status === 200 && j.json.members.length === 2);
  check('líder recibe JoinParty', wa.msgs.some((m) => m.id === 'JoinParty' && m.semId === b.json.semId));

  await req('PUT', '/party/member/gamedata', { cookie: cb, body: { gameData: 'clase=Sentinel' } });
  await sleep(100);
  check('líder recibe GameData', wa.msgs.some((m) => m.id === 'GameData' && m.gameData === 'clase=Sentinel'));

  const f = await req('GET', '/friends', { cookie: ca });
  check('amigos', f.status === 200 && Array.isArray(f.json.friends));

  const mm = await req('POST', '/matchmaking', { cookie: ca, body: { data: JSON.stringify({ Type: 'PlayerMatchmakingStart', PlaylistId: 1 }) }, headers: { osenv: 'PROD' } });
  check('matchmaking 200', mm.status === 200);

  const ds = await req('POST', '/dedicated_server?serverId=srv1', { cookie: 'ds_info=tok' });
  const wds = await wsConnect('ds_info=tok; ds_serverId=srv1');
  check('registro servidor dedicado', ds.status === 200 && !!wds);

  await req('POST', '/__admin/notificar', { body: { a: 'jugador:' + a.json.semId, mensaje: { id: 'Matchmaking', responseJson: '{"prueba":1}' } } });
  await req('POST', '/__admin/notificar', { body: { a: 'servidor:srv1', mensaje: { id: 'Matchmaking', responseJson: '{"prueba":2}' } } });
  await sleep(100);
  check('notificación manual al jugador', wa.msgs.some((m) => m.id === 'Matchmaking'));
  check('notificación manual al servidor', wds.msgs.some((m) => m.id === 'Matchmaking'));

  const e = await req('GET', '/ruta/inventada');
  check('ruta desconocida responde 200 JSON', e.status === 200);
  const err = await req('GET', '/party');
  check('error sin sesión es JSON {code,message}', err.status === 401 && err.json.code === 401 && !!err.json.message);

  const est = await req('GET', '/__admin/estado');
  check('estado muestra 2 usuarios y 1 servidor', est.json.usuarios.length === 2 && est.json.servidores.length === 1);

  for (const w of [wa, wb, wds]) w.socket.destroy();
  console.log(fallos ? `\n${fallos} pruebas fallaron` : '\nTodas las pruebas pasaron');
  process.exit(fallos ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });
