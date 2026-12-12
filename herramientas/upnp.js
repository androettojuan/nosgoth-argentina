// Abre (o cierra) puertos en el router por UPnP hablándole directo, sin el servicio de Windows
// (que no ve el router cuando la red está marcada como "pública").
// Uso: node upnp.js abrir|cerrar|listar <ip-local> [TCP:80 TCP:3000 UDP:7777 ...]
const dgram = require('dgram'), http = require('http');
const [,, accion = 'listar', ipLocal, ...puertos] = process.argv;
const TIPOS = ['urn:schemas-upnp-org:service:WANIPConnection:1', 'urn:schemas-upnp-org:service:WANPPPConnection:1', 'urn:schemas-upnp-org:service:WANIPConnection:2'];

function descubrir() {
  return new Promise((ok) => {
    const s = dgram.createSocket({ type: 'udp4', reuseAddr: true }); const urls = new Set();
    s.on('message', (m) => { const l = /^location:\s*(\S+)/im.exec(m.toString()); if (l) urls.add(l[1]); });
    s.bind(0, ipLocal || undefined, () => {
      for (const st of ['urn:schemas-upnp-org:device:InternetGatewayDevice:1', ...TIPOS])
        s.send(`M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: "ssdp:discover"\r\nMX: 2\r\nST: ${st}\r\n\r\n`, 1900, '239.255.255.250');
    });
    setTimeout(() => { s.close(); ok([...urls]); }, 3000);
  });
}
function pedir(url, opciones = {}, cuerpo) {
  return new Promise((ok, mal) => {
    const r = http.request(url, { timeout: 6000, ...opciones }, (res) => { let d = ''; res.on('data', (c) => (d += c)); res.on('end', () => ok({ estado: res.statusCode, texto: d })); });
    r.on('error', mal); r.on('timeout', () => r.destroy(new Error('sin respuesta'))); r.end(cuerpo);
  });
}
async function servicio() {
  for (const u of await descubrir()) {
    try {
      const { texto } = await pedir(u);
      for (const t of TIPOS) {
        const i = texto.indexOf(`<serviceType>${t}</serviceType>`); if (i < 0) continue;
        const c = /<controlURL>([^<]+)<\/controlURL>/.exec(texto.slice(i)); if (!c) continue;
        return { tipo: t, control: new URL(c[1], u).href };
      }
    } catch (e) {}
  }
  return null;
}
async function soap(sv, accion, args) {
  const xml = `<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:${accion} xmlns:u="${sv.tipo}">${Object.entries(args).map(([k, v]) => `<${k}>${v}</${k}>`).join('')}</u:${accion}></s:Body></s:Envelope>`;
  return pedir(sv.control, { method: 'POST', headers: { 'Content-Type': 'text/xml; charset="utf-8"', SOAPAction: `"${sv.tipo}#${accion}"`, 'Content-Length': Buffer.byteLength(xml) } }, xml);
}
const campo = (t, n) => (new RegExp(`<${n}>([^<]*)</${n}>`).exec(t) || [])[1];

(async () => {
  const sv = await servicio();
  if (!sv) { console.log('SIN-UPNP'); process.exit(2); }
  const ext = await soap(sv, 'GetExternalIPAddress', {});
  console.log('IP-EXTERNA ' + (campo(ext.texto, 'NewExternalIPAddress') || ''));
  let fallos = 0;
  for (const p of puertos) {
    const [proto, num] = p.toUpperCase().split(':');
    const base = { NewRemoteHost: '', NewExternalPort: num, NewProtocol: proto };
    const r = accion === 'cerrar' ? await soap(sv, 'DeletePortMapping', base)
      : await soap(sv, 'AddPortMapping', { ...base, NewInternalPort: num, NewInternalClient: ipLocal, NewEnabled: 1, NewPortMappingDescription: 'Nosgoth', NewLeaseDuration: 0 });
    const bien = r.estado === 200; if (!bien) fallos++;
    console.log(`${bien ? 'OK' : 'ERROR'} ${accion} ${proto} ${num}${bien ? '' : ' (' + (campo(r.texto, 'errorDescription') || r.estado) + ')'}`);
  }
  if (accion === 'listar') for (let i = 0; i < 64; i++) {
    const r = await soap(sv, 'GetGenericPortMappingEntry', { NewPortMappingIndex: i }); if (r.estado !== 200) break;
    console.log(`MAPEO ${campo(r.texto, 'NewProtocol')} ${campo(r.texto, 'NewExternalPort')} -> ${campo(r.texto, 'NewInternalClient')}:${campo(r.texto, 'NewInternalPort')} ${campo(r.texto, 'NewPortMappingDescription')}`);
  }
  process.exit(fallos ? 1 : 0);
})();
