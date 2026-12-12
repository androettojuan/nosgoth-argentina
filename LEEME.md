# Nosgoth — servidor privado (experimental)

Estado (2026-12-09): **ya se puede jugar una partida privada** en la misma PC: emulador + servidor dedicado
(`NosgothServidor.exe`, generado por `herramientas\parchear-exe.js`) + juego. Falta probarlo con otra PC.

Tienda (2026-12-10): **tienda completa y compras andando** — 910 ítems del catálogo original (armas, habilidades,
perks, armaduras, estandartes, animaciones, boosters) con 99.999.999 de oro y 9.999.999 runas por cuenta. Lo comprado
queda en `servidor\datos\inventarios\<uid>.json` y la billetera en `servidor\datos\billeteras\<uid>.json`
(borrá ese archivo para volver al saldo inicial). Ver `docs\tienda-2026-12-10.jpg`.

Prueba rápida local: `node servidor\server.js` (puerto 3000) → `herramientas\iniciar-dedicado.ps1` →
`herramientas\reiniciar-cliente.ps1` → PLAY → Private Match → Start Private Server → START SERVER → FORCE START.

## Uso (jugar con amigos)

Probado el 2026-12-10 en la misma PC a través de la IP de red y el puente: login, tienda, Armería, sala y partida.
Falta probarlo con otra PC de verdad.

**Quien aloja** (Steam abierto): doble clic en `Servidor.bat` (la primera vez con clic derecho → *Ejecutar como
administrador*, así crea las reglas del firewall). Hace todo solo:
- elige la IP para los amigos: Tailscale (100.x) si está instalado; si no, intenta abrir los puertos del router
  por UPnP y usa la IP pública (avisa si el proveedor tiene CGNAT y no se puede); si no, la IP de la casa;
- arma **`Nosgoth-para-amigos.zip`** con el lanzador y `servidor.txt` (esa IP + la de la casa) ya cargado;
- levanta el emulador y el servidor de partidas. A cada jugador le da la IP del servidor de partidas según desde
  dónde se conecta (esta PC → 127.0.0.1, la casa → `IP_LOCAL`, el resto → `IP_SERVIDOR_JUEGO`).

**Cada amigo** (Steam abierto, Nosgoth instalado): descomprime el zip y abre `Jugar.bat`. Nada que escribir:
- parchea el juego con `parche-cliente.txt` (guarda copia `.original`; el juego tiene que estar cerrado);
- prueba las IPs de `servidor.txt` y usa la primera que contesta (queda en `%APPDATA%\nosgoth-revival\servidor.txt`);
- crea el acceso directo "Nosgoth privado" en el escritorio;
- abre `puente.ps1` minimizado: el juego parcheado siempre habla con `localhost:3000` (Online Suite) y
  `localhost:80` (avatares), y el puente reenvía eso a la PC del que aloja. Se cierra solo cuando se cierra el juego.

**Red:** la misma casa anda directo. Desde otras casas: **Tailscale** (todos instalados y en la misma cuenta/red;
es lo único que anda si el proveedor tiene CGNAT) o los puertos abiertos en el router hacia la PC que aloja
(TCP 80, 3000 y 10455, UDP 7777 y 27015), por UPnP o a mano. El lanzador le habla directo al router
(`herramientas\upnp.js`), porque Windows no lo detecta cuando la red está marcada como pública. Ojo con las reglas
cargadas a mano: cada puerto tiene que ir a su **mismo** puerto en la PC (una regla que mandaba todo al 80 dejaba
entrar al servidor pero no a las salas). Steam tiene que estar abierto antes de arrancar el servidor. `iniciar-servidor.ps1 -CerrarPuertos` borra los puertos abiertos por UPnP.
Desde afuera, `/__admin/*` sólo responde `{"ok":true}` en `estado` (el resto, 403).

Opciones útiles: `jugar.ps1 -Servidor <IP> [-Puerto 3000] [-PuertoAvatares 80]`,
`iniciar-servidor.ps1 [-IP <ip>] [-Puerto 3000] [-SinRouter] [-CerrarPuertos]`.

Notas:
- Los talentos (perks) se regalan todos: en el original se ganaban por nivel de clase y acá no hay progresión.
- Si se reinicia el emulador con el servidor de partidas abierto, se asumen sus puertos de siempre (7777/10455).
- `jugar.ps1` crea `steam_appid.txt` en `Binaries\Win32` y un token por jugador en
  `%APPDATA%\nosgoth-revival\token.txt`. La cuenta se identifica por el Steam de cada uno.

## Para investigar

- Registro de tráfico: `servidor\logs\trafico-*.jsonl` (una línea JSON por pedido).
  Las rutas que el emulador no conoce aparecen como `http-NUEVA`.
- Estado: `GET http://localhost:3000/__admin/estado`
- Mandar una notificación a mano (por ejemplo, probar formatos de matchmaking):

```powershell
Invoke-RestMethod -Method Post -Uri http://localhost:3000/__admin/notificar -ContentType 'application/json' -Body '{"a":"jugador:1001","mensaje":{"id":"Matchmaking","responseJson":"{}"}}'
```

- Prueba del emulador: `node servidor\prueba.js 3000` (con el emulador corriendo).

### Tienda e inventario (cómo funciona)

- Listas en Online Suite: la operación se declara `Collection(game.<tipo>)` con su EntitySet en `$metadata`
  y responde `{"d":{"results":[...]}}`; si se declara `Edm.String`, el juego junta todo en una sola fila.
  Con el tipo declarado, los `b_*` van como `true/false` (con `Edm.String`, como 1/0).
- Catálogo: `volcados\plantillas.tsv` (1100 plantillas: id, arquetipo, tipo, clase, rareza, nombre y
  descripción en inglés) sale de la caché que trae el juego (`BCMPGame\Cache\DefaultTemplateCache_prodnet.sav`,
  cifrada) leída en memoria con `herramientasolcar-plantillas.py`. El juego sólo carga la caché local
  `TemplateCache_prodnet.sav`: `jugar.ps1` y `reiniciar-cliente.ps1` copian la de fábrica con ese nombre.
- `servidor\tienda.js` arma una oferta por plantilla; `a_templates` es un **texto** JSON con
  `[{i32_templateid, b_permanent, i32_duration}]` (el script lo parsea; sin eso vuelca la lista entera al log).
- Operaciones: `GetWallet`, `GetItemOffers`, `GetTopSellersLast30Days/7Days`, `PurchaseItemWithGold/Gems`
  (`s_uid`, `i32_offerid`; responde `i32_errorcode`, `s_errortext`, `i64_txnid`), `GetItemsFromTransaction`
  (`i64_txnid`) y `GetItems` (colección `inventoryitem`).
- Truco para descubrir parámetros: declarar la operación sin parámetros; el juego escribe en `Launch.log`
  "Given N parameters:" con sus nombres.

## Archivos

- `servidor/server.js` — emulador (Node.js, sin dependencias). `servidor/ws.js` — WebSocket.
- `servidor/launcher.html` — página para el launcher original si se lo apunta acá.
- `decompilado/` — código descompilado de los componentes .NET. `docs/` — especificación.
