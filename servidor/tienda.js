// Catálogo de la tienda: una oferta por cada plantilla de ítem comprable del juego.
// volcados\plantillas.tsv sale de la caché de plantillas original (BCMPGame\Cache\DefaultTemplateCache_prodnet.sav,
// leída por el juego y volcada con herramientas\volcar-plantillas.py); volcados\arquetipos.tsv da los nombres.
const fs = require('fs');
const path = require('path');

const VOLCADOS = path.join(__dirname, '..', 'volcados');
// Tipos que no se venden sueltos (cofres, llaves, cupones, ítems internos).
const EXCLUIDOS = new Set(['RandomProperty', 'OnlineItem', 'WarbandReservation', 'Chest', 'Key', 'ClassAccessKey',
  'ClassUnlockToken', 'RunestoneDiscountCoupon', 'NameTag']);
const PRECIO = { Common: [500, 50], Uncommon: [1000, 100], Rare: [2000, 200], Epic: [4000, 400], Exotic: [8000, 800], Mysterious: [6000, 600] };

const RAREZA = { Common: 0, Uncommon: 1, Rare: 2, Epic: 3, Exotic: 4, Mysterious: 5 };
// Identidad de un ítem para el jugador: dos plantillas con el mismo nombre, clase y tipo se ven y funcionan igual.
const clave = (o) => [o.s_name, o.s_class, o.s_type].join('|');

let cache = null;

function leerTsv(nombre) {
  return fs.readFileSync(path.join(VOLCADOS, nombre), 'utf8').split(/\r?\n/).filter(Boolean).map((l) => l.split('\t'));
}

function catalogo() {
  if (cache) return cache;
  const nombres = new Map(leerTsv('arquetipos.tsv').map(([id, , ruta]) => [Number(id), (ruta || '').split('.').pop()]));
  const lista = [];
  for (const [tid, aid, , tipo, subtipo, clase, rareza, , , desc, nombreEn, descEn] of leerTsv('plantillas.tsv')) {
    const t = Number(tid);
    const a = Number(aid);
    // Las llaves de clase no se venden, pero se regalan (ver clavesDeClase): quedan en el catálogo interno.
    if (!t || !a || !tipo || (EXCLUIDOS.has(tipo) && tipo !== 'ClassAccessKey')) continue;
    const [oro, gemas] = PRECIO[rareza] || PRECIO.Common;
    lista.push({
      i32_templateid: t, i32_archetypeid: a, b_permanent: true, b_active: true, i32_quantity: 1, i32_duration: 0, i32_expiry: 0,
      s_name: nombreEn || nombres.get(a) || tipo + ' ' + t, s_description: descEn || desc || '', s_unlock_description: '',
      s_class: clase || '', s_type: tipo, s_subtype: subtipo || '',
      i32_offerid: t, i32_gold: oro, i32_gems: gemas, b_already_rented_gold: false, b_already_rented_gems: false,
      s_rarity: rareza || 'Common', i32_starttime: 0, i32_endtime: 0, i32_purchase_limit: 0, i32_purchase_count: 0,
      i32_image_templateid: t, s_img: '',
      // Sub-ítems: texto JSON que el script parsea con GetJsonObject (ParseSubItems lee i32_templateid, b_permanent, i32_duration).
      a_templates: JSON.stringify([{ i32_templateid: t, b_permanent: true, i32_duration: 0 }]),
    });
  }
  // El catálogo original trae el mismo ítem varias veces (una plantilla por rareza, reediciones de eventos...).
  // Acá no hay bonificaciones por rareza, así que son idénticos: queda uno solo por nombre, clase y tipo
  // Se elige el que tiene icono (sin-icono.txt: plantillas para las que el juego no trae imagen; casi todas son las
  // variantes Uncommon/Rare), después el que tiene descripción y, entre esos, el de menor rareza (el ítem base).
  const mejor = new Map();
  let sinIcono = new Set();
  try { sinIcono = new Set(fs.readFileSync(path.join(__dirname, 'sin-icono.txt'), 'utf8').split(/\s+/).filter(Boolean).map(Number)); } catch (e) {}
  const puntaje = (o) => (sinIcono.has(o.i32_templateid) ? 0 : 1000) + (o.s_description ? 100 : 0) - (RAREZA[o.s_rarity] || 0);
  for (const o of lista) {
    const k = clave(o); const v = mejor.get(k);
    if (!v || puntaje(o) > puntaje(v)) mejor.set(k, o);
  }
  cache = lista.filter((o) => mejor.get(clave(o)) === o);
  return cache;
}

function ofertas() {
  // Límite opcional para pruebas: datos/max-ofertas.txt
  const f = path.join(__dirname, 'datos', 'max-ofertas.txt');
  const max = fs.existsSync(f) ? Number(fs.readFileSync(f, 'utf8').trim()) : 0;
  const lista = catalogo().filter((o) => !EXCLUIDOS.has(o.s_type));
  return max > 0 ? lista.slice(0, max) : lista;
}

function porId(offerId) {
  return ofertas().find((o) => o.i32_offerid === Number(offerId));
}

// Llaves de acceso de cada clase ("allows you to play as the X class while in your inventory"): Prophet, Vanguard,
// Scout, Beastmaster, Sentinel, Summoner, Deceiver. Sin el artefacto genérico "Class Unlock Artifact".
function clavesDeClase() {
  return catalogo().filter((o) => o.s_type === 'ClassAccessKey' && o.s_class !== 'ClassAccessKey');
}

module.exports = { ofertas, porId, clavesDeClase, clave };
