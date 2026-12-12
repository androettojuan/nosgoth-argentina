// Emulación del "Online Suite" de Eidos (middleware beacon v5.1, OData v2 con JSON "verbose").
// El juego lo usa para perfil, personajes, cargas e inventario.
// Formato tomado de una captura de Life Is Strange (mismo middleware): docs/referencia-lis/.
'use strict';
const fs = require('fs');
const path = require('path');

const PREFIJO = '/os/game/';

function odata(res, status, d, extra = {}) {
  const body = d === undefined ? '' : JSON.stringify({ d });
  res.writeHead(status, {
    'Content-Type': 'application/json;charset=utf-8',
    'DataServiceVersion': '1.0;',
    'Cache-Control': 'no-cache',
    'Content-Length': Buffer.byteLength(body),
    ...extra,
  });
  res.end(body);
  return { status, body: body.slice(0, 300) };
}

// ------------------------------------------------------------------ catálogo de operaciones
// Nombres sacados de Nosgoth.exe. Método y parámetros: deducidos (se ajustan viendo el tráfico).
const POLICY = 'Policy.PUBLIC'; // Todo público: así el cliente no exige autenticación propia.
const P = (Name, Type = 'Edm.String') => ({ Name, Type, Mode: 'In' });
const OPS = [
  ['os_Ping', 'GET', 'Edm.Int64'],
  ['os_GetServiceInfo', 'GET'],
  ['os_GetStatus', 'GET', 'game.ClientInfo'],
  ['os_Authenticate', 'GET', 'Edm.Boolean', [P('s_uid')]],
  ['os_SubmitCrashDetail', 'POST'],
  ['os_SubmitCrashDump', 'POST'],
  ['AddMetric', 'GET'],
  ['AddMetrics', 'POST'],
  ['SEM_Login', 'GET', 'game.SEMSubmit', [P('s_type'), P('s_value')]],
  ['SEM_SubmitEmail', 'GET'],
  ['CreateUserProfile', 'GET', 'Edm.Boolean', [P('s_uid')]],
  ['DeleteUserProfile', 'GET', 'Edm.Boolean', [P('s_uid')]],
  ['GetUserProfileGameSpecific', 'GET', 'game.userprofile', [P('s_uid')], 'userprofiles'],
  ['UserProfile_Update', 'POST'],
  ['GetCharacters', 'GET', 'Collection(game.character)', [P('s_names'), P('s_uid')], 'characters'],
  ['GetCharacter', 'GET', 'game.character', [P('s_name'), P('s_uid')], 'characters'],
  ['CreateCharacter', 'POST', 'Edm.String', [P('s_uid'), P('s_name')]],
  ['Character_Update', 'POST', 'Edm.String', [P('s_uid'), P('s_name')]],
  ['GetItemOffer', 'GET', 'game.itemoffer', [P('i32_offerid', 'Edm.Int32'), P('s_uid'), P('s_language')], 'itemoffers'],
  ['UpdateCharacter', 'POST'],
  ['ReplaceCharacter', 'POST'],
  ['WriteCharacterStats', 'POST'],
  ['ReplaceCharacterStats', 'POST'],
  ['UpdateItem', 'POST'],
  ['GetTitleStorage', 'GET'],
  ['GetSteamOffers', 'GET'],
  ['GetImagesModifiedSince', 'GET', 'Edm.String', [P('i64_datetime', 'Edm.Int64')]],
  ['DownloadImage', 'GET'],
  ['PurchaseGemsFromSteam', 'POST'],
  ['FinalizeSteamTransaction', 'POST'],
  ['GetPerkOfTheDay', 'GET', 'Edm.String', [P('s_language'), P('s_timezone')]],
  ['UseItem', 'POST'],
  ['GetArchetypeModificationDate', 'GET'],
  ['DeleteItem', 'POST'],
  ['GenerateItem', 'POST'],
  ['GetAllItemTemplatesRaw', 'GET'],
  ['GetAllArchetypes', 'GET'],
  ['GrantReward', 'POST'],
  ['OpenChest', 'POST'],
  ['GetItem', 'GET'],
  ['GetItemTemplate', 'GET'],
  ['osNewTransaction', 'POST'],
  ['osGetConsumablesInfo', 'GET'],
  ['osCancelTransaction', 'POST'],
  ['osFinalizeTransaction', 'POST'],
  ['osGetIncompleteTransaction', 'GET'],
  // Operaciones que lanza el script (ServiceOperation_K). Si no están en el catálogo el cliente las
  // descarta ("Unable to validate service operation") y el script muestra errores como el "Access Denied".
  ['GetUserStatus', 'GET', 'Edm.String', [P('s_uid'), P('s_language')]],
  // Versión del servidor dedicado: la pide al autenticar a cada jugador que entra (si falla, lo expulsa).
  ['UserStatus_DS_Get', 'GET', 'Edm.String', [P('s_uid')]],
  ['GetWallet', 'GET', 'Edm.String', [P('s_uid')]],
  // Tienda: ofertas de ítems (una entrada por ítem; el juego lee cada campo como propiedad directa).
  ['GetItemOffers', 'GET', 'Collection(game.itemoffer)', [P('s_uid'), P('s_language')], 'itemoffers'],
  // Compra de una oferta de la tienda; el resultado es una transacción (i32_errorcode 0 = éxito).
  ['PurchaseItemWithGold', 'GET', 'Edm.String', [P('s_uid'), P('i32_offerid', 'Edm.Int32')]],
  ['PurchaseItemWithGems', 'GET', 'Edm.String', [P('s_uid'), P('i32_offerid', 'Edm.Int32')]],
  ['GetItemsFromTransaction', 'GET', 'Collection(game.inventoryitem)', [P('i64_txnid', 'Edm.Int64'), P('s_language')], 'inventoryitems'],
  ['GetTopSellersLast30Days', 'GET', 'Collection(game.itemoffer)', [P('s_uid'), P('i32_count', 'Edm.Int32'), P('s_class'), P('s_type')], 'itemoffers'],
  ['GetTopSellersLast7Days', 'GET', 'Collection(game.itemoffer)', [P('s_uid'), P('i32_count', 'Edm.Int32'), P('s_class'), P('s_type')], 'itemoffers'],
  ['GetServerTimeInSeconds', 'GET', 'Edm.String'],
  ['LeagueRanking_Settings_GetAll', 'GET', 'Edm.String'],
  ['ItemTemplates_Cache_GetUpdated', 'GET', 'Edm.String', [P('s_datetime')]],
  ['OnMainMenu', 'GET', 'Edm.String', [P('s_uid')]],
  // Fuera del catálogo a propósito: así el pedido falla en el cliente y el juego usa sus modos de configuración
  // (con una lista vacía exitosa quedan las tarjetas de modos vacías y no se puede buscar partida).
  // ['GetMatchmakingPlaylistsAndSeries', 'GET', 'Edm.String', [P('s_language')]],
  // Armería (inventario). Al procesarla, el script inicia sesión en el matchmaking (XPArchive_K.ProcessDownloadedItems).
  ['GetItems', 'GET', 'Collection(game.inventoryitem)', [P('s_uid'), P('s_type'), P('s_class'), P('s_language'), P('s_fields')], 'inventoryitems'],
];

// Tipo OData según el prefijo del nombre (convención del Online Suite: i32_, f_, s_, b_, ...).
function tipoPorPrefijo(nombre) {
  const p = nombre.split('_')[0];
  return { i16: 'Edm.Int16', i32: 'Edm.Int32', i64: 'Edm.Int64', f: 'Edm.Double', b: 'Edm.Boolean', d: 'Edm.DateTime', dto: 'Edm.DateTimeOffset' }[p] || 'Edm.String';
}

// Propiedades del perfil: todas las que el juego mandó alguna vez (el cliente descarta las no declaradas).
function propiedadesPerfil() {
  const nombres = new Set();
  const dir = path.join(DIR_DATOS, 'perfiles');
  if (fs.existsSync(dir)) {
    for (const f of fs.readdirSync(dir)) {
      try { Object.keys(JSON.parse(fs.readFileSync(path.join(dir, f), 'utf8'))).forEach((k) => nombres.add(k)); } catch (_) { /* ignorar */ }
    }
  }
  nombres.delete('_id');
  return [{ Name: '_id', Type: 'Edm.String', Nullable: false },
    ...[...nombres].sort().map((Name) => ({ Name, Type: tipoPorPrefijo(Name), Nullable: true }))];
}

// Más vendidos: las primeras ofertas que coinciden con la clase y el tipo pedidos (vacío = todos).
function masVendidos(ctx) {
  const clase = arg(ctx, 's_class') || '';
  const tipo = arg(ctx, 's_type') || '';
  return require('./tienda').ofertas()
    .filter((o) => (!clase || o.s_class === clase) && (!tipo || o.s_type === tipo))
    .slice(0, Number(arg(ctx, 'i32_count')) || 10);
}

// Campos que lee ServiceOperationResultItems_K.GetItem (los d_* se omiten: no hacen falta).
const CAMPOS_ITEM = ['i64_itemid', 'i32_templateid', 'i32_archetypeid', 'i32_quantity', 'i32_duration', 'i32_activation',
  'i32_expiration', 'i32_charge', 'i32_max_charge', 'i32_keytid', 'i32_enchant_templateid', 'i32_image_templateid',
  'b_deletable', 'b_stackable', 'b_tradable', 'b_permanent', 'b_base', 'b_named', 'b_starter', 'b_new',
  's_name', 's_class', 's_type', 's_subtype', 's_description', 's_warband', 's_unlock_description', 's_rarity',
  's_source_type', 's_source_subtype', 'f_discount', 's_reforged', 'a_contents'];

const BILLETERA_INICIAL = {
  i64_gold: 99999999, i64_gems: 9999999,
  i64_mats_common: 99999, i64_mats_uncommon: 99999, i64_mats_rare: 99999, i64_mats_exotic: 99999, i64_mats_mysterious: 99999,
};

// Ítem de inventario a partir de una oferta de la tienda.
function itemDeOferta(o, id) {
  return {
    i64_itemid: id, i32_templateid: o.i32_templateid, i32_archetypeid: o.i32_archetypeid, i32_quantity: 1, i32_duration: 0,
    i32_activation: 0, i32_expiration: 0, i32_charge: 0, i32_max_charge: 0, i32_keytid: 0, i32_enchant_templateid: 0,
    i32_image_templateid: o.i32_image_templateid, b_deletable: false, b_stackable: false, b_tradable: false, b_permanent: true,
    b_base: false, b_named: false, b_starter: false, b_new: false, s_name: o.s_name, s_class: o.s_class, s_type: o.s_type,
    s_subtype: o.s_subtype, s_description: o.s_description, s_warband: '', s_unlock_description: '', s_rarity: o.s_rarity,
    s_source_type: 'Store', s_source_subtype: '', f_discount: 0, s_reforged: '', a_contents: '[]',
  };
}

// Talentos: en el juego original se desbloqueaban subiendo de nivel la clase. Clases: Prophet, Vanguard, Scout,
// Beastmaster, Sentinel, Summoner y Deceiver se compraban (llave de acceso en el inventario).
// Como no hay progresión ni pagos, se regalan todos (una sola vez por cuenta).
function asegurarTalentos(uid) {
  const items = leerJson('inventarios', uid, []);
  const tienda = require('./tienda');
  const tiene = new Set(items.map((i) => tienda.clave(i)));  // por nombre+clase+tipo: no regalar variantes repetidas
  const faltan = [...tienda.ofertas().filter((o) => o.s_type !== 'Booster'), ...tienda.clavesDeClase()]
    .filter((o) => !tiene.has(tienda.clave(o)));
  if (!faltan.length) return;
  for (const o of faltan) items.push({ ...itemDeOferta(o, '9' + String(o.i32_templateid).padStart(15, '0')), s_source_type: 'Unlock' });
  guardarJson('inventarios', uid, items);
  console.log(`[${new Date().toISOString().slice(11, 23)}] inventario ${uid}: regalados ${faltan.length} ítems (todo desbloqueado)`);
}

// Compra: descuenta oro o runas y agrega el ítem al inventario guardado.
function comprar(ctx, res, moneda) {
  const uid = arg(ctx, 's_uid') || '0';
  const oferta = require('./tienda').porId(arg(ctx, 'i32_offerid'));
  const fallo = (codigo, texto) => odata(res, 200, { i32_errorcode: codigo, s_errortext: texto, i64_txnid: 0 });
  if (!oferta) return fallo(1, 'Oferta inexistente');
  const billetera = leerJson('billeteras', uid, BILLETERA_INICIAL);
  const campo = moneda === 'gold' ? 'i64_gold' : 'i64_gems';
  const precio = moneda === 'gold' ? oferta.i32_gold : oferta.i32_gems;
  if (billetera[campo] < precio) return fallo(2, 'Saldo insuficiente');
  billetera[campo] -= precio;
  guardarJson('billeteras', uid, billetera);
  const items = leerJson('inventarios', uid, []);
  const id = String(Date.now()) + String(items.length).padStart(3, '0');
  const nuevo = items.find((i) => i.i32_templateid === oferta.i32_templateid) || itemDeOferta(oferta, id);
  if (!items.includes(nuevo)) items.push(nuevo);
  guardarJson('inventarios', uid, items);
  guardarJson('transacciones', id, [nuevo]);
  console.log(`[${new Date().toISOString().slice(11, 23)}] tienda     ${uid} compró ${oferta.s_name} (plantilla ${oferta.i32_templateid}) por ${precio} ${moneda}`);
  return odata(res, 200, { i32_errorcode: 0, s_errortext: '', i64_txnid: Number(id) });
}

function propiedadesOferta() {
  const ej = require('./tienda').ofertas()[0] || {};
  return Object.keys(ej).map((Name) => ({ Name, Type: tipoPorPrefijo(Name), Nullable: Name !== 'i32_offerid' }));
}

function serviceInfo(ctx) {
  const FunctionImports = OPS.map(([Name, HttpMethod, ReturnType, Parameters, EntitySet]) => {
    const f = { Name };
    if (EntitySet) f.EntitySet = EntitySet;
    if (ReturnType) f.ReturnType = ReturnType;
    f.HttpMethod = HttpMethod;
    f.AuthPolicy = POLICY;
    if (Parameters) f.Parameters = Parameters;
    return f;
  });
  const S = (Name, Type = 'Edm.String') => ({ Name, Type, Nullable: true });
  return {
    Host: ctx.headers.host || 'localhost',
    Environment: 'PROD',
    ClientIP: '127.0.0.1',
    ClientCountryCode: 'AR', ClientCityName: '', ClientRegionCode: '', ClientZipCode: '',
    ClientLatitude: 0, ClientLongitude: 0, ClientMetroCode: 0, ClientAreaCode: 0,
    UserAgent: ctx.headers['user-agent'] || '',
    ServerTime: Math.floor(Date.now() / 1000),
    ConnectionKeepAliveMS: 20000,
    Metadata: {
      DataServiceVersion: '1.0',
      ClientConfiguration: {
        MetricsThreshold: '65536', MetricsPriorityThreshold: '4096',
        UsageTrackingEnabled: 'false', UsageTrackingMetricsEnabled: 'false',
        UsageTrackingSamplingInterval: '30000', UsageTrackingMetricsInterval: '300000',
      },
      Schemas: [{
        Namespace: 'game',
        EntityTypes: [
          { Name: 'os_player', Key: ['_id'], Properties: [{ Name: '_id', Type: 'Edm.String', Nullable: false }] },
          { Name: 'userprofile', Key: ['_id'], Properties: propiedadesPerfil() },
          { Name: 'character', Key: ['_id'], Properties: [{ Name: '_id', Type: 'Edm.String', Nullable: false }, S('s_uid'), S('s_name'), S('s_json'), S('i32_id', 'Edm.Int32'),
            ...Array.from({ length: 10 }, (_, i) => S('s_loadout_' + i))] },
          { Name: 'image', Key: ['_id'], Properties: [{ Name: '_id', Type: 'Edm.String', Nullable: false }, S('s_path'), S('d_last_update', 'Edm.DateTime')] },
          { Name: 'perk', Key: ['_id'], Properties: [{ Name: '_id', Type: 'Edm.String', Nullable: false }] },
          { Name: 'itemoffer', Key: ['i32_offerid'], Properties: propiedadesOferta() },
          { Name: 'inventoryitem', Key: ['i64_itemid'], Properties: CAMPOS_ITEM.map((Name) => ({ Name, Type: tipoPorPrefijo(Name), Nullable: Name !== 'i64_itemid' })) },
        ],
        ComplexTypes: [
          { Name: 'ClientInfo', Properties: [S('Host'), S('ClientIP'), S('UserAgent'), S('ServletVersion')] },
          { Name: 'SEMSubmit', Properties: [S('b_confirmed'), S('s_SEMID'), S('s_email'), S('s_facebookID'), S('s_longTermToken')] },
        ],
        EntityContainers: [{
          Name: 'gameEntities', IsDefaultEntityContainer: true,
          EntitySets: [
            { Name: 'os_players', EntityType: 'game.os_player', AuthPolicy: POLICY },
            { Name: 'userprofiles', EntityType: 'game.userprofile', AuthPolicy: POLICY },
            { Name: 'characters', EntityType: 'game.character', AuthPolicy: POLICY },
            { Name: 'images', EntityType: 'game.image', AuthPolicy: POLICY },
            { Name: 'perks', EntityType: 'game.perk', AuthPolicy: POLICY },
            { Name: 'itemoffers', EntityType: 'game.itemoffer', AuthPolicy: POLICY },
            { Name: 'inventoryitems', EntityType: 'game.inventoryitem', AuthPolicy: POLICY },
          ],
          FunctionImports,
        }],
      }],
    },
  };
}

// ------------------------------------------------------------------ respuestas
// Respuestas fijas editables sin tocar código: servidor/os-respuestas/<operacion>.json
// (el contenido es lo que va dentro de "d").
const DIR_RESP = path.join(__dirname, 'os-respuestas');
function respuestaArchivo(op) {
  const f = path.join(DIR_RESP, op + '.json');
  return fs.existsSync(f) ? JSON.parse(fs.readFileSync(f, 'utf8')) : undefined;
}

// ------------------------------------------------------------------ almacenamiento
const DIR_DATOS = path.join(__dirname, 'datos');
function leerJson(sub, id, porDefecto) {
  const f = path.join(DIR_DATOS, sub, String(id).replace(/[^\w.-]/g, '_') + '.json');
  return fs.existsSync(f) ? JSON.parse(fs.readFileSync(f, 'utf8')) : porDefecto;
}
function guardarJson(sub, id, valor) {
  const dir = path.join(DIR_DATOS, sub);
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, String(id).replace(/[^\w.-]/g, '_') + '.json'), JSON.stringify(valor, null, 1));
}

// Aplica una actualización de estadísticas: las claves con "_inc_" se suman, el resto se reemplaza.
function guardarPersonaje(ctx, res, op) {
  const uid = arg(ctx, 's_uid') || '0', nombre = arg(ctx, 's_name') || '';
  const pjs = leerJson('personajes', uid, {});
  const cuerpo = ctx.body && typeof ctx.body === 'object' ? ctx.body : {};
  const limpio = Object.fromEntries(Object.entries(cuerpo).filter(([k]) => !k.startsWith('__')));
  pjs[nombre] = Object.assign(pjs[nombre] || {}, limpio, { s_name: nombre });
  guardarJson('personajes', uid, pjs);
  console.log(`[personajes] ${op} ${uid}/${nombre}: ${JSON.stringify(cuerpo).slice(0, 1500)}`);
  return odata(res, 200, { [op]: JSON.stringify(pjs[nombre]) });
}

function aplicarStats(actual, cambios) {
  for (const [k, v] of Object.entries(cambios || {})) {
    if (k.startsWith('__')) continue;
    // "i32_inc_Kills_1001" significa "sumar a i32_Kills_1001".
    if (k.includes('_inc_')) {
      const real = k.replace('_inc_', '_');
      actual[real] = (Number(actual[real]) || 0) + (Number(v) || 0);
    } else actual[k] = v;
  }
  return actual;
}

// Los parámetros OData vienen como s_uid='valor' en la query.
function arg(ctx, nombre) {
  const v = ctx.query[nombre];
  if (v === undefined) return undefined;
  return v.replace(/^'(.*)'$/, '$1').replace(/''/g, "'");
}

// Estado de acceso del usuario: con acceso, sin baneo ni mantenimiento. El juego lee cada dato como una propiedad
// directa de la respuesta, con la ruta completa por nombre ("c_access.c_Game.b_access") y el booleano como entero 1.
function estadoDeAcceso(operacion) {
  const acceso = () => ({
    b_access: 1, s_cause: '',
    c_maintenance: { d_start: '', d_end: '', s_msg: '' },
    c_next_access: { d_start: '', d_end: '' },
    c_ban: { i32_seconds: 0 },
  });
  const estado = { c_access: { c_Game: acceso(), c_Nosgoth: acceso(), c_regional: acceso() } };
  const plano = { [operacion]: JSON.stringify(estado) };
  const aplanar = (obj, pre) => Object.entries(obj).forEach(([k, v]) => {
    if (v && typeof v === 'object') aplanar(v, pre + k + '.'); else plano[pre + k] = v;
  });
  aplanar(estado, '');
  // Con el parche de script (parchear-script.py) el juego busca "b_access.c_<Nombre>.b_access".
  for (const n of Object.keys(estado.c_access)) plano['b_access.' + n + '.b_access'] = 1;
  return plano;
}

const operaciones = {
  os_Ping: (ctx, res) => odata(res, 200, { os_Ping: Date.now() % 100000 }),
  os_GetServiceInfo: (ctx, res) => odata(res, 200, serviceInfo(ctx)),
  os_GetStatus: (ctx, res) => odata(res, 200, { __metadata: { type: 'game.ClientInfo' }, Host: ctx.headers.host, ClientIP: '127.0.0.1', UserAgent: ctx.headers['user-agent'] || '', ServletVersion: '5.1' }),
  CreateUserProfile: (ctx, res) => odata(res, 200, { CreateUserProfile: true }),
  // Devuelve el ticket en OS-AuthResponse (como hacía el servidor real) para que el cliente lo dé por válido.
  os_Authenticate: (ctx, res) => {
    const ticket = ctx.headers['os-authticketdata'] || Buffer.from('revival-' + (arg(ctx, 's_uid') || '0')).toString('base64');
    return odata(res, 200, { os_Authenticate: true }, { 'OS-AuthResponse': ticket });
  },
  SEM_Login: (ctx, res) => {
    const uid = arg(ctx, 's_value') || '0';
    // OData v2: un tipo complejo devuelto por una operación va envuelto con el nombre de la operación.
    return odata(res, 200, { SEM_Login: { __metadata: { type: 'game.SEMSubmit' }, b_confirmed: 'true', s_SEMID: uid, s_email: `${uid}@revival.local`, s_facebookID: '', s_longTermToken: 'ltt-' + uid } });
  },
  GetCharacters: (ctx, res) => {
    // Una fila por "<Clase>Loadouts" con s_loadout_0..N (texto con la carga). Las filas "<Clase>Stats" todavía no.
    const uid = arg(ctx, 's_uid') || '0';
    const pjs = leerJson('personajes', uid, {});
    const filas = Object.values(pjs).filter((c) => /Loadouts$/.test(c.s_name))
      .map((c) => ({ __metadata: { type: 'game.character' }, _id: uid + ':' + c.s_name, s_uid: uid, ...c }));
    return odata(res, 200, { results: filas });
  },
  // El juego crea un personaje por clase (s_name = clase, p. ej. "AssHuman") la primera vez; el cuerpo trae las cargas.
  CreateCharacter: (ctx, res) => guardarPersonaje(ctx, res, 'CreateCharacter'),
  Character_Update: (ctx, res) => guardarPersonaje(ctx, res, 'Character_Update'),
  GetItemOffer: (ctx, res) => {
    const o = require('./tienda').porId(Number(arg(ctx, 'i32_offerid')));
    return odata(res, 200, o ? { __metadata: { type: 'game.itemoffer' }, ...o } : { GetItemOffer: '' });
  },

  // Estado de acceso del usuario: con acceso, sin baneo ni mantenimiento.
  GetUserStatus: (ctx, res) => odata(res, 200, estadoDeAcceso('GetUserStatus')),
  // Versión del servidor dedicado: la pide al autenticar a cada jugador que entra (si no hay acceso, lo expulsa).
  UserStatus_DS_Get: (ctx, res) => odata(res, 200, estadoDeAcceso('UserStatus_DS_Get')),
  // Billetera: los valores van como propiedades directas de "d" (dentro de un texto JSON el juego no los ve).
  GetWallet: (ctx, res) => odata(res, 200, { GetWallet: '', ...leerJson('billeteras', arg(ctx, 's_uid') || '0', BILLETERA_INICIAL) }),
  PurchaseItemWithGold: (ctx, res) => comprar(ctx, res, 'gold'),
  PurchaseItemWithGems: (ctx, res) => comprar(ctx, res, 'gems'),
  // Después de comprar, el juego pide los ítems de la transacción para sumarlos al inventario sin recargar.
  GetItemsFromTransaction: (ctx, res) => odata(res, 200, { results: leerJson('transacciones', String(arg(ctx, 'i64_txnid') || '0').replace(/L$/i, ''), []) }),
  GetItemOffers: (ctx, res) => {
    const lista = require('./tienda').ofertas();
    // Formato de prueba (se lee en cada pedido, sin reiniciar): datos/formato-ofertas.txt
    const f = path.join(DIR_DATOS, 'formato-ofertas.txt');
    const formato = fs.existsSync(f) ? fs.readFileSync(f, 'utf8').trim() : 'results';
    const cuerpos = {
      array: lista,
      results_meta: { results: lista.map((o) => ({ __metadata: { uri: 'itemoffers(' + o.i32_offerid + ')', type: 'game.itemoffer' }, ...o })) },
      array_meta: lista.map((o, i) => ({ __metadata: { uri: 'GetItemOffers(' + i + ')', type: 'Offer' }, ...o })),
      results: { results: lista },
      a_templates: { GetItemOffers: '', a_templates: lista },
      a_offers: { GetItemOffers: '', a_offers: lista },
      texto: { GetItemOffers: JSON.stringify(lista) },
      texto_a: { GetItemOffers: JSON.stringify({ a_templates: lista }) },
    };
    return odata(res, 200, cuerpos[formato] || cuerpos.results);
  },
  GetServerTimeInSeconds: (ctx, res) => odata(res, 200, { GetServerTimeInSeconds: String(Math.floor(Date.now() / 1000)) }),
  LeagueRanking_Settings_GetAll: (ctx, res) => odata(res, 200, { LeagueRanking_Settings_GetAll: JSON.stringify({ i32_errorCode: 0, s_errorText: '', c_settings: {} }) }),
  ItemTemplates_Cache_GetUpdated: (ctx, res) => odata(res, 200, { ItemTemplates_Cache_GetUpdated: JSON.stringify({ a_templates: [] }) }),
  // Modos de juego disponibles para PLAY (playlists). Mapas y clases sacados de la tabla de nombres del juego.
  GetMatchmakingPlaylistsAndSeries: (ctx, res) => {
    const demora = Number(process.env.DEMORA_PLAYLISTS_MS || 8000);
    setTimeout(() => odata(res, 200, { GetMatchmakingPlaylistsAndSeries: '[]' }), demora);
    return { status: 200, body: `(lista vacía, demorada ${demora} ms)` };
  },
  GetItems: (ctx, res) => {
    const tipo = arg(ctx, 's_type') || '';
    const clase = arg(ctx, 's_class') || '';
    const uid = arg(ctx, 's_uid') || '0';
    asegurarTalentos(uid);
    const items = leerJson('inventarios', uid, [])
      .filter((i) => i && i.i64_itemid && (!tipo || i.s_type === tipo) && (!clase || i.s_class === clase));
    return odata(res, 200, { results: items });
  },
  OnMainMenu: (ctx, res) => odata(res, 200, { OnMainMenu: JSON.stringify({ i32_reward_tier_progress: 0 }) }),
  GetImagesModifiedSince: (ctx, res) => odata(res, 200, { GetImagesModifiedSince: '[]' }),
  GetPerkOfTheDay: (ctx, res) => odata(res, 200, { GetPerkOfTheDay: '{}' }),
  GetUserProfileGameSpecific: (ctx, res) => {
    const uid = arg(ctx, 's_uid') || '0';
    const perfil = leerJson('perfiles', uid, {});
    return odata(res, 200, { __metadata: { type: 'game.userprofile' }, _id: uid, ...perfil });
  },
  UserProfile_Update: (ctx, res) => {
    const uid = arg(ctx, 's_uid') || '0';
    guardarJson('perfiles', uid, aplicarStats(leerJson('perfiles', uid, {}), ctx.body));
    return odata(res, 200, { UserProfile_Update: true });
  },
  AddMetric: (ctx, res) => odata(res, 204),
  AddMetrics: (ctx, res) => odata(res, 204),
};

function manejar(ctx, res) {
  if (!ctx.path.startsWith(PREFIJO.slice(0, -1))) return null;
  const op = ctx.path.slice(PREFIJO.length).split('(')[0] || '(raiz)';
  const fijo = respuestaArchivo(op);
  if (fijo !== undefined) return Object.assign(odata(res, 200, fijo), { op, fuente: 'archivo' });
  const h = operaciones[op];
  if (h) return Object.assign(h(ctx, res), { op });
  // Operación sin implementar: 200 con un objeto vacío, queda registrada para estudiarla.
  return Object.assign(odata(res, 200, {}), { op, desconocida: true });
}

module.exports = { manejar, PREFIJO, OPS };
