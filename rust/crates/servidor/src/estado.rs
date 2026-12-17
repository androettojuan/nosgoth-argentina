//! Estado del servidor: cuentas, sesiones, grupos, conexiones WebSocket, presencia y matchmaking.
//!
//! Todo lo que cambia vive en [`Interno`], detrás de un único `Mutex`: los pedidos son cortos y nunca esperan con el
//! candado tomado, así que no hace falta nada más fino. Si un pedido entra en pánico con el candado tomado, el
//! siguiente lo recupera igual (no queda "envenenado").

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Result;
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use crate::almacen::Almacen;
use crate::config::Config;
use crate::matchmaking::Matchmaker;
use crate::registro::{Registro, recortar};
use crate::tienda::Tienda;
use crate::usuarios::{DatosNuevos, PartyId, SemId, Usuarios};

/// Primer número de grupo.
const PRIMER_PARTY_ID: PartyId = 5001;

/// Una conexión WebSocket abierta: se le mandan textos por el canal.
pub struct Conexion {
    pub id: u64,
    pub tx: UnboundedSender<String>,
}

/// A quién pertenece un WebSocket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destino {
    Jugador(SemId),
    /// Servidor dedicado del juego (se identifica con la cookie `ds_serverId`).
    Servidor(String),
}

impl std::fmt::Display for Destino {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Destino::Jugador(id) => write!(f, "jugador {id}"),
            Destino::Servidor(id) => write!(f, "servidor {id}"),
        }
    }
}

#[derive(Default)]
pub struct Conexiones {
    pub jugadores: HashMap<SemId, Vec<Conexion>>,
    pub servidores: HashMap<String, Vec<Conexion>>,
}

impl Conexiones {
    pub fn de_jugador(&self, id: SemId) -> usize {
        self.jugadores.get(&id).map_or(0, Vec::len)
    }

    pub fn de_servidor(&self, id: &str) -> usize {
        self.servidores.get(id).map_or(0, Vec::len)
    }

    /// Manda un aviso a todas las conexiones de un jugador. Devuelve a cuántas llegó.
    pub fn a_jugador(&self, reg: &Registro, id: Option<SemId>, mensaje: &Value) -> usize {
        let texto = texto_de_mensaje(mensaje);
        let n = id
            .and_then(|i| self.jugadores.get(&i))
            .map_or(0, |v| v.iter().filter(|c| c.tx.send(texto.clone()).is_ok()).count());
        let quien = id.map_or_else(|| "?".to_string(), |i| i.to_string());
        reg.evento(
            "ws-envio",
            format!("-> jugador {quien} ({n} conexiones): {}", recortar(&texto, 150)),
            json!({ "semId": id, "mensaje": texto }),
        );
        n
    }

    /// Manda un aviso a un servidor dedicado. Devuelve a cuántas conexiones llegó.
    pub fn a_servidor(&self, reg: &Registro, id: &str, mensaje: &Value) -> usize {
        let texto = texto_de_mensaje(mensaje);
        let n = self.servidores.get(id).map_or(0, |v| v.iter().filter(|c| c.tx.send(texto.clone()).is_ok()).count());
        reg.evento(
            "ws-envio",
            format!("-> servidor {id} ({n} conexiones): {}", recortar(&texto, 150)),
            json!({ "serverId": id, "mensaje": texto }),
        );
        n
    }
}

/// Grupo de jugadores (party).
#[derive(Debug, Clone)]
pub struct Party {
    pub id: PartyId,
    pub lider: SemId,
    pub miembros: Vec<SemId>,
    pub invitados: Vec<SemId>,
}

/// Servidor dedicado registrado por `POST /dedicated_server`.
#[derive(Debug, Clone, Serialize)]
pub struct ServidorRegistrado {
    #[serde(rename = "serverId")]
    pub server_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(rename = "registradoEn")]
    pub registrado_en: String,
}

/// Texto que se manda por un WebSocket: los textos van tal cual, el resto como JSON.
pub fn texto_de_mensaje(mensaje: &Value) -> String {
    match mensaje {
        Value::String(s) => s.clone(),
        otro => otro.to_string(),
    }
}

pub struct Interno {
    pub usuarios: Usuarios,
    pub sesiones: HashMap<String, SemId>,
    pub parties: BTreeMap<PartyId, Party>,
    proximo_party: PartyId,
    pub conexiones: Conexiones,
    proxima_conexion: u64,
    /// IP desde la que cada jugador abrió su WebSocket (para elegir qué IP darle del servidor de partidas).
    pub origen: HashMap<SemId, IpAddr>,
    pub servidores: IndexMap<String, ServidorRegistrado>,
    pub presencia: HashMap<SemId, Vec<Value>>,
    pub mm: Matchmaker,
}

impl Interno {
    pub fn nuevo(usuarios: Usuarios) -> Interno {
        Interno {
            usuarios,
            sesiones: HashMap::new(),
            parties: BTreeMap::new(),
            proximo_party: PRIMER_PARTY_ID,
            conexiones: Conexiones::default(),
            proxima_conexion: 1,
            origen: HashMap::new(),
            servidores: IndexMap::new(),
            presencia: HashMap::new(),
            mm: Matchmaker::default(),
        }
    }

    // ------------------------------------------------------------------ cuentas y sesiones

    /// Busca o crea la cuenta de una clave. Si no se puede guardar el archivo, la cuenta queda igual en memoria
    /// (y se avisa en el registro): el jugador puede seguir jugando.
    pub fn obtener_o_crear(&mut self, reg: &Registro, clave: &str, datos: DatosNuevos) -> Option<SemId> {
        match self.usuarios.obtener_o_crear(clave, datos) {
            Ok((id, nuevo)) => {
                if nuevo && let Some(u) = self.usuarios.get(id) {
                    reg.evento(
                        "usuario",
                        format!("nuevo usuario {} (semId {}, steamId {})", u.nickname, u.sem_id, u.steam_id),
                        json!({ "usuario": u }),
                    );
                }
                Some(id)
            }
            Err(e) => {
                reg.aviso("error", format!("cuentas: {e:#}"));
                self.usuarios.por_clave(clave)
            }
        }
    }

    /// Usuario del pedido: por la cookie de sesión `sid`, o por el token EIMS (cabecera `eims` o cookie `EIMS`/`eims`).
    /// Con un token desconocido se crea la cuenta (es la primera vez que entra ese jugador).
    pub fn usuario_actual(
        &mut self,
        reg: &Registro,
        cookies: &HashMap<String, String>,
        cabecera_eims: Option<&str>,
    ) -> Option<SemId> {
        if let Some(id) = cookies.get("sid").and_then(|sid| self.sesiones.get(sid)) {
            return Some(*id);
        }
        let eims = cabecera_eims
            .or_else(|| cookies.get("EIMS").map(String::as_str))
            .or_else(|| cookies.get("eims").map(String::as_str))
            .filter(|e| !e.is_empty())?
            .to_string();
        let clave = format!("eims:{eims}");
        self.usuarios.por_clave(&clave).or_else(|| {
            self.obtener_o_crear(reg, &clave, DatosNuevos { eims: Some(eims), ..Default::default() })
        })
    }

    /// Abre una sesión y devuelve la cabecera `Set-Cookie`.
    pub fn nueva_sesion(&mut self, id: SemId) -> String {
        let sid = comun::aleatorio::hex(12);
        self.sesiones.insert(sid.clone(), id);
        format!("sid={sid}; Path=/")
    }

    /// Cuenta en el formato del componente Phosphorous del juego y de Gaia (launcher).
    pub fn cuenta_json(&self, id: SemId) -> Value {
        let Some(u) = self.usuarios.get(id) else { return Value::Null };
        json!({
            "semId": u.sem_id,
            "steamId": u.steam_id,
            "email": u.email,
            "longTermToken": u.eims,
            "semData": { "session": { "eims": u.eims, "account": {
                "nickname": u.nickname, "country_code": "AR", "email_confirmed": 1, "avatar_url": u.url_avatar(),
            } } },
            // Campos del formato del launcher / Gaia (UserJsonObject: semId, nickname, displayName, avatarUrl):
            "id": u.sem_id.to_string(), "name": u.nickname, "nickname": u.nickname, "displayName": u.nickname,
            "avatarUrl": u.url_avatar(),
        })
    }

    /// Jugador dentro de un grupo. Gaia (PartyUserObject) lee semId, platform y gamedata como texto.
    fn jugador_json(&self, id: SemId) -> serde_json::Map<String, Value> {
        let u = self.usuarios.get(id);
        let mut m = serde_json::Map::new();
        m.insert("semId".into(), json!(id.to_string()));
        m.insert("steamId".into(), json!(u.map(|u| u.steam_id.as_str()).unwrap_or("")));
        m.insert("platform".into(), json!("steam"));
        m.insert("name".into(), json!(u.map(|u| u.nickname.as_str()).unwrap_or("")));
        m.insert("gameData".into(), json!(""));
        m
    }

    /// Grupo en JSON. Gaia (cabecera EIMS, cpprest) lee los ids como texto; el componente Phosphorous (.NET) como
    /// números.
    pub fn party_json(&self, p: &Party, gaia: bool) -> Value {
        let usuario = |m: SemId| {
            let mut j = self.jugador_json(m);
            if !gaia {
                j.insert("semId".into(), json!(m));
            }
            Value::Object(j)
        };
        let invitados: Vec<Value> = if gaia {
            p.invitados.iter().map(|i| json!(i.to_string())).collect()
        } else {
            p.invitados.iter().map(|&i| Value::Object(self.jugador_json(i))).collect()
        };
        json!({
            "partyId": if gaia { json!(p.id.to_string()) } else { json!(p.id) },
            "leader": usuario(p.lider),
            "members": p.miembros.iter().map(|&m| usuario(m)).collect::<Vec<_>>(),
            "invites": invitados,
        })
    }

    // ------------------------------------------------------------------ grupos

    /// Crea un grupo nuevo con el jugador como líder (saliendo del que tuviera).
    pub fn crear_party(&mut self, reg: &Registro, id: SemId) -> PartyId {
        self.salir_de_party(reg, id, false);
        let party_id = self.proximo_party;
        self.proximo_party += 1;
        self.parties.insert(party_id, Party { id: party_id, lider: id, miembros: vec![id], invitados: Vec::new() });
        if let Some(u) = self.usuarios.get_mut(id) {
            u.party_id = Some(party_id);
        }
        party_id
    }

    /// Grupo actual del jugador; si no tiene, se le crea uno propio (el juego espera tener siempre uno).
    pub fn party_de(&mut self, reg: &Registro, id: SemId) -> PartyId {
        match self.usuarios.get(id).and_then(|u| u.party_id).filter(|p| self.parties.contains_key(p)) {
            Some(p) => p,
            None => self.crear_party(reg, id),
        }
    }

    /// Mete al jugador en el grupo `party_id` (saliendo del suyo) y avisa a los demás miembros.
    pub fn unirse_a_party(&mut self, reg: &Registro, id: SemId, party_id: PartyId) {
        let ya_esta = self.usuarios.get(id).and_then(|u| u.party_id) == Some(party_id);
        if !ya_esta {
            self.salir_de_party(reg, id, false);
        }
        let Some(p) = self.parties.get_mut(&party_id) else { return };
        p.invitados.retain(|&i| i != id);
        if !p.miembros.contains(&id) {
            p.miembros.push(id);
        }
        if let Some(u) = self.usuarios.get_mut(id) {
            u.party_id = Some(party_id);
        }
        let aviso = self.aviso_de_jugador("JoinParty", id, None);
        self.notificar_party(reg, party_id, &aviso, Some(id));
    }

    /// Saca al jugador de su grupo. `forzado`: lo echó el líder (también se le avisa a él).
    pub fn salir_de_party(&mut self, reg: &Registro, id: SemId, forzado: bool) {
        let Some(party_id) = self.usuarios.get_mut(id).and_then(|u| u.party_id.take()) else { return };
        let Some(p) = self.parties.get_mut(&party_id) else { return };
        p.miembros.retain(|&m| m != id);
        let aviso = self.aviso_de_jugador("LeaveParty", id, Some(forzado));
        self.notificar_party(reg, party_id, &aviso, None);
        if forzado {
            self.notificar_jugador(reg, Some(id), &aviso);
        }
        let Some(p) = self.parties.get_mut(&party_id) else { return };
        if p.miembros.is_empty() {
            self.parties.remove(&party_id);
        } else if p.lider == id {
            p.lider = p.miembros[0];
        }
    }

    /// Aviso con los datos de un jugador (`JoinParty`, `LeaveParty`...).
    fn aviso_de_jugador(&self, tipo: &str, id: SemId, forzado: Option<bool>) -> Value {
        let u = self.usuarios.get(id);
        let mut v = json!({
            "id": tipo,
            "semId": id,
            "name": u.map(|u| u.nickname.as_str()).unwrap_or(""),
            "steamId": u.map(|u| u.steam_id.as_str()).unwrap_or(""),
        });
        if let Some(f) = forzado {
            v["forced"] = json!(f);
        }
        v
    }

    // ------------------------------------------------------------------ avisos por WebSocket

    /// Registra una conexión WebSocket y devuelve su número.
    pub fn registrar_conexion(&mut self, destino: &Destino, tx: UnboundedSender<String>) -> u64 {
        let id = self.proxima_conexion;
        self.proxima_conexion += 1;
        let conexion = Conexion { id, tx };
        match destino {
            Destino::Jugador(j) => self.conexiones.jugadores.entry(*j).or_default().push(conexion),
            Destino::Servidor(s) => self.conexiones.servidores.entry(s.clone()).or_default().push(conexion),
        }
        id
    }

    pub fn quitar_conexion(&mut self, destino: &Destino, id: u64) {
        match destino {
            Destino::Jugador(j) => {
                if let Some(v) = self.conexiones.jugadores.get_mut(j) {
                    v.retain(|c| c.id != id);
                    if v.is_empty() {
                        self.conexiones.jugadores.remove(j);
                    }
                }
            }
            Destino::Servidor(s) => {
                if let Some(v) = self.conexiones.servidores.get_mut(s) {
                    v.retain(|c| c.id != id);
                    if v.is_empty() {
                        self.conexiones.servidores.remove(s);
                    }
                }
            }
        }
    }

    pub fn notificar_jugador(&self, reg: &Registro, id: Option<SemId>, mensaje: &Value) -> usize {
        self.conexiones.a_jugador(reg, id, mensaje)
    }

    pub fn notificar_servidor(&self, reg: &Registro, id: &str, mensaje: &Value) -> usize {
        self.conexiones.a_servidor(reg, id, mensaje)
    }

    /// Avisa a todos los miembros de un grupo (menos a `excepto`).
    pub fn notificar_party(&self, reg: &Registro, party_id: PartyId, mensaje: &Value, excepto: Option<SemId>) {
        let Some(p) = self.parties.get(&party_id) else { return };
        for &m in p.miembros.iter().filter(|&&m| Some(m) != excepto) {
            self.notificar_jugador(reg, Some(m), mensaje);
        }
    }
}

/// Estado compartido por todos los pedidos.
pub struct Estado {
    pub config: Config,
    pub registro: Registro,
    pub tienda: Tienda,
    pub almacen: Almacen,
    interno: Mutex<Interno>,
}

impl Estado {
    /// Carga las cuentas y prepara el registro. Falla si `usuarios.json` está dañado (no se lo pisa).
    pub fn nuevo(config: Config) -> Result<Arc<Estado>> {
        let registro = match Registro::en(&config.dir_logs(), config.consola) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("No pude crear el registro de tráfico en {} ({e}); sigo sin archivo.", config.dir_logs().display());
                Registro::sin_archivo(config.consola)
            }
        };
        let almacen = Almacen::en(config.dir_datos());
        let usuarios = Usuarios::cargar(almacen.archivo_usuarios())?;
        Ok(Arc::new(Estado {
            registro,
            tienda: Tienda::incluida(),
            almacen,
            interno: Mutex::new(Interno::nuevo(usuarios)),
            config,
        }))
    }

    pub fn bloquear(&self) -> MutexGuard<'_, Interno> {
        self.interno.lock().unwrap_or_else(|e| e.into_inner())
    }
}
