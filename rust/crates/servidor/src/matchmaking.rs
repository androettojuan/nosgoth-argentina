//! Matchmaker mínimo de Nosgoth (mensajes `MatchmakingData_*_K` del UnrealScript).
//!
//! El juego manda `POST /matchmaking` con `{"data":"<JSON>"}`; el JSON trae `Type`. La respuesta no va en el HTTP
//! sino por el WebSocket de Phosphorous: `{"id":"Matchmaking","responseJson":"<JSON con Type>"}`.
//!
//! Flujo:
//! - servidor dedicado: `ServerRegister` → `GenericResponse`; `ServerUpdate` / `ServerPing` periódicos.
//! - jugador: `PlayerStateRequest` → `PlayerStateResponse`;
//!   `PlayerMatchmakingStart` → `TicketStatus` → `TicketValidationRequest` (al servidor) →
//!   servidor: `TicketValidationResponse` → `PlayerMatchmakingReservation` (a cada jugador del ticket).
//!   Si el servidor no contesta la validación a tiempo, la reserva se manda igual.
//!
//! OJO: el `Type` no siempre es el nombre de la clase (ver `docs/mensajes-matchmaking-crudo.txt`):
//! el servidor dedicado manda `GameServerRegister`, `GameServerUpdate`...; la reserva es
//! `PlayerMatchmakingReservation` y el estado del ticket `TicketStatus`.

use std::collections::BTreeMap;

use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::usuarios::SemId;

/// Un servidor que no se reportó en este tiempo no recibe jugadores.
const SERVIDOR_VIVO_MS: i64 = 120_000;
/// Los tickets viejos se olvidan.
const TICKET_VIGENTE_MS: i64 = 3_600_000;

fn ahora_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Valor "falso" al estilo de JavaScript (ausente, null, false, 0 o texto vacío).
fn es_falso(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => !b,
        Some(Value::Number(n)) => n.as_f64() == Some(0.0),
        Some(Value::String(s)) => s.is_empty(),
        Some(_) => false,
    }
}

/// Texto de un id del juego (puede venir como texto o número).
fn texto(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Servidor dedicado visto por el matchmaker. Los campos que manda el juego se guardan tal cual.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "PascalCase")]
pub struct ServidorMM {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id_steam: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_name: Option<Value>,
    #[serde(rename = "IP", skip_serializing_if = "Option::is_none")]
    pub ip: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_port: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beacon_port: Option<Value>,
    #[serde(rename = "BuildID", skip_serializing_if = "Option::is_none")]
    pub build_id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playlist_id: Option<Value>,
    #[serde(rename = "bAllowJoin", skip_serializing_if = "Option::is_none")]
    pub permite_entrar: Option<Value>,
    #[serde(rename = "bMatchInProgress", skip_serializing_if = "Option::is_none")]
    pub partida_en_curso: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub players: Option<Value>,
    /// Último mensaje recibido (milisegundos desde 1970).
    #[serde(rename = "visto")]
    pub visto: i64,
}

impl ServidorMM {
    /// IP que informó el servidor, si es una IPv4 utilizable.
    pub fn ip_informada(&self) -> Option<String> {
        let ip = texto(self.ip.as_ref())?;
        (comun::red::es_ipv4(&ip) && ip != "0.0.0.0").then_some(ip)
    }

    /// `ServerID` de la reserva: el id de Steam del servidor (el cliente se conecta por sockets P2P de Steam con él).
    fn id_para_reserva(&self) -> String {
        match texto(self.id_steam.as_ref()) {
            Some(s) if s.len() >= 6 && s.chars().all(|c| c.is_ascii_digit()) => s,
            _ => self.id.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Ticket {
    #[serde(rename = "TicketID")]
    pub id: u64,
    pub lider: String,
    pub jugadores: Vec<String>,
    #[serde(rename = "PlaylistId")]
    pub playlist_id: Value,
    #[serde(rename = "TournamentId")]
    pub tournament_id: Value,
    /// Jugadores (semId) a los que hay que mandarles la reserva.
    pub destinatarios: Vec<SemId>,
    #[serde(rename = "serverId")]
    pub servidor: Option<String>,
    pub reservado: bool,
    #[serde(skip)]
    creado: i64,
}

/// Lo que el matchmaker necesita del resto del servidor.
pub trait Salida {
    /// Manda un mensaje de matchmaking a un jugador.
    fn a_jugador(&mut self, sem_id: Option<SemId>, mensaje: Value);
    /// Manda un mensaje de matchmaking a un servidor dedicado.
    fn a_servidor(&mut self, servidor: &str, mensaje: Value);
    /// IP del servidor de partidas que le corresponde a ese jugador (según desde dónde se conecta).
    fn ip_para(&self, servidor: &ServidorMM, sem_id: Option<SemId>) -> String;
    /// semId de un id de jugador del juego (su id de Steam).
    fn sem_id_de(&self, id_juego: &str) -> Option<SemId>;
    /// Deja constancia en el registro.
    fn registrar(&self, resumen: String, datos: Value);
    /// Pide revisar el ticket más tarde: si el servidor no validó, se reserva igual.
    fn programar_reserva(&mut self, ticket: u64);
}

/// Pedido de matchmaking ya interpretado.
pub struct Pedido {
    pub data: Value,
    /// Viene de un servidor dedicado (cookie `ds_serverId` o parámetro `serverId`).
    pub servidor: Option<String>,
    /// Viene de un jugador con sesión.
    pub jugador: Option<SemId>,
}

#[derive(Default)]
pub struct Matchmaker {
    pub servidores: IndexMap<String, ServidorMM>,
    pub tickets: BTreeMap<u64, Ticket>,
    proximo_ticket: u64,
}

impl Matchmaker {
    fn generica(tipo: &str, extra: Value) -> Value {
        let mut v = json!({ "Type": "GenericResponse", "RequestType": tipo, "bSuccess": true, "Error": "" });
        if let (Some(m), Value::Object(e)) = (v.as_object_mut(), extra) {
            m.extend(e);
        }
        v
    }

    fn elegir_servidor(&self, playlist: Option<&Value>) -> Option<String> {
        let ahora = ahora_ms();
        let vivos: Vec<&ServidorMM> = self.servidores.values().filter(|s| ahora - s.visto < SERVIDOR_VIVO_MS).collect();
        vivos
            .iter()
            .find(|s| {
                s.permite_entrar != Some(Value::Bool(false))
                    && (es_falso(s.playlist_id.as_ref()) || s.playlist_id.as_ref() == playlist)
            })
            .or(vivos.first())
            .map(|s| s.id.clone())
    }

    /// Manda la reserva del ticket a sus jugadores (una vez).
    fn reservar(&mut self, ticket: u64, salida: &mut dyn Salida) {
        let Some(t) = self.tickets.get_mut(&ticket) else { return };
        if t.reservado {
            return;
        }
        t.reservado = true;
        let t = t.clone();
        let Some(s) = t.servidor.as_ref().and_then(|id| self.servidores.get(id)) else { return };
        let mut reserva = Map::new();
        reserva.insert("Type".into(), json!("PlayerMatchmakingReservation"));
        reserva.insert("ServerID".into(), json!(s.id_para_reserva()));
        reserva.insert("ServerName".into(), s.server_name.clone().filter(|v| !es_falso(Some(v))).unwrap_or(json!("Servidor")));
        reserva.insert("ServerIP".into(), json!(salida.ip_para(s, None)));
        if let Some(p) = &s.game_port {
            reserva.insert("GamePort".into(), p.clone());
        }
        if let Some(p) = &s.beacon_port {
            reserva.insert("BeaconPort".into(), p.clone());
        }
        reserva.insert("PlaylistId".into(), t.playlist_id.clone());
        reserva.insert(
            "TournamentId".into(),
            if es_falso(Some(&t.tournament_id)) { json!("") } else { t.tournament_id.clone() },
        );
        reserva.insert("LeaderId".into(), json!({ "Id": t.lider }));
        reserva.insert("MaxLockoutTimeSeconds".into(), json!(0));
        let s = s.clone();
        for &d in &t.destinatarios {
            let mut propia = reserva.clone();
            propia.insert("ServerIP".into(), json!(salida.ip_para(&s, Some(d))));
            salida.a_jugador(Some(d), Value::Object(propia));
        }
        let puerto = |v: &Option<Value>| v.as_ref().map(Value::to_string).unwrap_or_default();
        salida.registrar(
            format!(
                "reserva del ticket {} en {} ({}:{}, beacon {})",
                t.id,
                s.id,
                reserva["ServerIP"].as_str().unwrap_or(""),
                puerto(&s.game_port),
                puerto(&s.beacon_port)
            ),
            json!({ "reserva": reserva }),
        );
    }

    /// El plazo de validación del ticket venció: si el servidor no contestó, se reserva igual.
    pub fn vencio_validacion(&mut self, ticket: u64, salida: &mut dyn Salida) {
        self.reservar(ticket, salida);
    }

    pub fn manejar(&mut self, pedido: Pedido, salida: &mut dyn Salida) {
        let data = &pedido.data;
        if !data.is_object() {
            return;
        }
        let tipo_original = data.get("Type").and_then(Value::as_str).unwrap_or("");
        // El servidor dedicado manda los tipos con prefijo "Game" (GameServerRegister, GameServerUpdate...).
        let tipo = tipo_original.strip_prefix("Game").filter(|r| r.starts_with("Server")).unwrap_or(tipo_original);
        let ahora = ahora_ms();
        self.tickets.retain(|_, t| ahora - t.creado < TICKET_VIGENTE_MS);

        if let Some(sid) = &pedido.servidor {
            self.de_servidor(sid, tipo, tipo_original, data, salida);
            return;
        }

        let id_juego = texto(data.get("PlayerID").and_then(|p| p.get("Id")))
            .or_else(|| pedido.jugador.map(|j| j.to_string()))
            .unwrap_or_default();
        let destino = pedido.jugador.or_else(|| salida.sem_id_de(&id_juego));
        match tipo {
            "PlayerStateRequest" => salida.a_jugador(
                destino,
                json!({ "Type": "PlayerStateResponse", "PlayerID": { "Id": id_juego }, "LockoutTime": 0, "bHasRejoin": false,
                        "RejoinTime": 0, "UnrankedPenaltyLevel": 0, "RankedPenaltyLevel": 0 }),
            ),
            "PlayerMatchmakingStart" => self.empezar_busqueda(data, id_juego, destino, salida),
            "PlayerMatchmakingCancel" => self.tickets.retain(|_, t| t.lider != id_juego),
            _ => {}
        }
    }

    fn de_servidor(&mut self, sid: &str, tipo: &str, tipo_original: &str, data: &Value, salida: &mut dyn Salida) {
        if tipo != "ServerPing" {
            salida.registrar(format!("del servidor {sid}: {tipo_original}"), json!({ "data": data }));
        }
        let campo = |k: &str| data.get(k).cloned();
        let s = self.servidores.entry(sid.to_string()).or_insert_with(|| ServidorMM { id: sid.to_string(), ..Default::default() });
        s.visto = ahora_ms();
        match tipo {
            "ServerRegister" => {
                s.id_steam = campo("Id");
                s.server_name = campo("ServerName");
                s.ip = campo("IP");
                s.game_port = campo("GamePort");
                s.beacon_port = campo("BeaconPort");
                s.build_id = campo("BuildID");
                s.region = campo("Region");
                let txt = |v: &Option<Value>| v.as_ref().map(|v| texto(Some(v)).unwrap_or_else(|| v.to_string())).unwrap_or_default();
                salida.registrar(
                    format!("servidor {sid} registrado: {}:{} beacon {}", txt(&s.ip), txt(&s.game_port), txt(&s.beacon_port)),
                    Value::Null,
                );
                salida.a_servidor(sid, Self::generica(tipo, json!({ "GameServerID": sid })));
            }
            "ServerUpdate" => {
                s.playlist_id = campo("PlaylistId");
                s.permite_entrar = campo("bAllowJoin");
                s.partida_en_curso = campo("bMatchInProgress");
                s.players = campo("Players");
                // Si el emulador se reinició después de que el servidor se registró, no conocemos sus datos: el
                // Update trae el id de Steam y se asumen los puertos por defecto del dedicado.
                if es_falso(s.id_steam.as_ref()) && !es_falso(data.get("Id")) {
                    s.id_steam = campo("Id");
                }
                if es_falso(s.game_port.as_ref()) {
                    s.game_port = Some(json!(comun::PUERTO_JUEGO));
                }
                if es_falso(s.beacon_port.as_ref()) {
                    s.beacon_port = Some(json!(comun::PUERTO_BEACON));
                }
            }
            "TicketValidationResponse" => {
                // El servidor contesta con los dueños de los tickets aceptados: "AcceptedTickets":[{"Id":"1001"}].
                let aceptados = data.get("AcceptedTickets").and_then(Value::as_array).cloned().unwrap_or_default();
                for tk in aceptados {
                    let dueno = texto(tk.get("Id")).or_else(|| texto(Some(&tk))).unwrap_or_default();
                    let ids: Vec<u64> = self
                        .tickets
                        .values()
                        .filter(|t| t.servidor.as_deref() == Some(sid) && t.lider == dueno && !t.reservado)
                        .map(|t| t.id)
                        .collect();
                    for id in ids {
                        self.reservar(id, salida);
                    }
                }
            }
            "ServerUnregister" => {
                self.servidores.shift_remove(sid);
            }
            _ => {}
        }
    }

    fn empezar_busqueda(&mut self, data: &Value, id_juego: String, destino: Option<SemId>, salida: &mut dyn Salida) {
        let miembros: Vec<String> = data
            .get("PartyMembers")
            .and_then(Value::as_array)
            .map(|lista| {
                lista
                    .iter()
                    .filter_map(|m| {
                        let id = m.get("Id");
                        texto(id.and_then(|i| i.get("Id"))).or_else(|| texto(id)).or_else(|| texto(Some(m)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut jugadores = vec![id_juego.clone()];
        for m in &miembros {
            if !jugadores.contains(m) {
                jugadores.push(m.clone());
            }
        }
        let mut destinatarios: Vec<SemId> = destino.into_iter().collect();
        for d in miembros.iter().filter_map(|m| salida.sem_id_de(m)) {
            if !destinatarios.contains(&d) {
                destinatarios.push(d);
            }
        }
        let playlist = data.get("PlaylistId").cloned().unwrap_or(Value::Null);
        let torneo = data.get("TournamentId").cloned().unwrap_or(Value::Null);
        let servidor = self.elegir_servidor(data.get("PlaylistId"));
        self.proximo_ticket += 1;
        let id = self.proximo_ticket;
        self.tickets.insert(
            id,
            Ticket {
                id,
                lider: id_juego.clone(),
                jugadores: jugadores.clone(),
                playlist_id: playlist.clone(),
                tournament_id: torneo.clone(),
                destinatarios,
                servidor: servidor.clone(),
                reservado: false,
                creado: ahora_ms(),
            },
        );
        salida.a_jugador(
            destino,
            json!({ "Type": "TicketStatus", "PlayerID": { "Id": id_juego }, "TicketID": id,
                    "Status": if servidor.is_some() { "Searching" } else { "NoServers" }, "AverageWaitTime": 5 }),
        );
        let Some(servidor) = servidor else {
            salida.registrar(format!("ticket {id}: no hay servidores dedicados registrados"), Value::Null);
            return;
        };
        let jugadores_json: Vec<Value> = jugadores
            .iter()
            .map(|j| json!({ "Id": { "Id": j }, "MMR": 1000, "MMRStdDev": 100, "UnrankedPenaltyLevel": 0, "RankedPenaltyLevel": 0 }))
            .collect();
        salida.a_servidor(
            &servidor,
            json!({
                "Type": "TicketValidationRequest", "PlaylistId": playlist,
                "TournamentId": if es_falso(Some(&torneo)) { json!("") } else { torneo },
                "Tickets": [{
                    "TicketID": id, "OwnerId": { "Id": id_juego }, "LeaderId": { "Id": id_juego }, "SplitID": 0, "Type": "",
                    "bAccepted": false, "RejectReason": "", "Team": 0, "Players": jugadores_json,
                }],
                "testId": [],
            }),
        );
        salida.programar_reserva(id);
    }
}

/// Envuelve un mensaje de matchmaking como lo espera el juego por el WebSocket.
pub fn envolver(mensaje: &Value) -> Value {
    json!({ "id": "Matchmaking", "responseJson": mensaje.to_string() })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[derive(Default)]
    struct Prueba {
        a_jugadores: Vec<(Option<SemId>, Value)>,
        a_servidores: Vec<(String, Value)>,
        programados: Vec<u64>,
    }

    impl Salida for Prueba {
        fn a_jugador(&mut self, sem_id: Option<SemId>, mensaje: Value) {
            self.a_jugadores.push((sem_id, mensaje));
        }
        fn a_servidor(&mut self, servidor: &str, mensaje: Value) {
            self.a_servidores.push((servidor.to_string(), mensaje));
        }
        fn ip_para(&self, servidor: &ServidorMM, sem_id: Option<SemId>) -> String {
            if sem_id == Some(1002) { "192.168.1.100".into() } else { servidor.ip_informada().unwrap_or("127.0.0.1".into()) }
        }
        fn sem_id_de(&self, id_juego: &str) -> Option<SemId> {
            (id_juego == "76561190000001002").then_some(1002)
        }
        fn registrar(&self, _resumen: String, _datos: Value) {}
        fn programar_reserva(&mut self, ticket: u64) {
            self.programados.push(ticket);
        }
    }

    fn registrar_servidor(mm: &mut Matchmaker, salida: &mut Prueba) {
        mm.manejar(
            Pedido {
                data: json!({ "Type": "GameServerRegister", "Id": "90071992547409920", "ServerName": "Casa",
                              "IP": "190.1.2.3", "GamePort": 7777, "BeaconPort": 10455 }),
                servidor: Some("srv1".into()),
                jugador: None,
            },
            salida,
        );
    }

    #[test]
    fn registro_del_servidor() {
        let mut mm = Matchmaker::default();
        let mut s = Prueba::default();
        registrar_servidor(&mut mm, &mut s);
        assert_eq!(s.a_servidores.len(), 1);
        assert_eq!(s.a_servidores[0].1["Type"], "GenericResponse");
        assert_eq!(s.a_servidores[0].1["RequestType"], "ServerRegister");
        assert_eq!(s.a_servidores[0].1["GameServerID"], "srv1");
        assert_eq!(mm.servidores["srv1"].ip_informada().as_deref(), Some("190.1.2.3"));
    }

    #[test]
    fn sin_servidores_contesta_noservers() {
        let mut mm = Matchmaker::default();
        let mut s = Prueba::default();
        mm.manejar(
            Pedido { data: json!({ "Type": "PlayerMatchmakingStart", "PlaylistId": 3 }), servidor: None, jugador: Some(1001) },
            &mut s,
        );
        assert_eq!(s.a_jugadores.len(), 1);
        assert_eq!(s.a_jugadores[0].1["Status"], "NoServers");
        assert!(s.programados.is_empty());
    }

    #[test]
    fn busqueda_validacion_y_reserva() {
        let mut mm = Matchmaker::default();
        let mut s = Prueba::default();
        registrar_servidor(&mut mm, &mut s);
        mm.manejar(
            Pedido {
                data: json!({ "Type": "PlayerMatchmakingStart", "PlaylistId": 3, "PlayerID": { "Id": "1001" },
                              "PartyMembers": [{ "Id": { "Id": "76561190000001002" } }] }),
                servidor: None,
                jugador: Some(1001),
            },
            &mut s,
        );
        assert_eq!(s.a_jugadores[0].1["Status"], "Searching");
        let validacion = &s.a_servidores[1].1;
        assert_eq!(validacion["Type"], "TicketValidationRequest");
        assert_eq!(validacion["Tickets"][0]["Players"].as_array().unwrap().len(), 2);
        assert_eq!(s.programados, vec![1]);

        mm.manejar(
            Pedido {
                data: json!({ "Type": "TicketValidationResponse", "AcceptedTickets": [{ "Id": "1001" }] }),
                servidor: Some("srv1".into()),
                jugador: None,
            },
            &mut s,
        );
        let reservas: Vec<&(Option<SemId>, Value)> =
            s.a_jugadores.iter().filter(|(_, m)| m["Type"] == "PlayerMatchmakingReservation").collect();
        assert_eq!(reservas.len(), 2);
        assert_eq!(reservas[0].1["ServerID"], "90071992547409920");
        assert_eq!(reservas[0].1["ServerIP"], "190.1.2.3");
        assert_eq!(reservas[1].0, Some(1002));
        assert_eq!(reservas[1].1["ServerIP"], "192.168.1.100");
        assert_eq!(reservas[0].1["GamePort"], 7777);

        // El plazo vence después: no se reserva dos veces.
        mm.vencio_validacion(1, &mut s);
        assert_eq!(s.a_jugadores.iter().filter(|(_, m)| m["Type"] == "PlayerMatchmakingReservation").count(), 2);
    }

    #[test]
    fn sin_validacion_se_reserva_al_vencer() {
        let mut mm = Matchmaker::default();
        let mut s = Prueba::default();
        registrar_servidor(&mut mm, &mut s);
        mm.manejar(
            Pedido { data: json!({ "Type": "PlayerMatchmakingStart", "PlaylistId": 3 }), servidor: None, jugador: Some(1001) },
            &mut s,
        );
        mm.vencio_validacion(1, &mut s);
        assert!(s.a_jugadores.iter().any(|(d, m)| *d == Some(1001) && m["Type"] == "PlayerMatchmakingReservation"));
    }

    #[test]
    fn cancelar_borra_el_ticket() {
        let mut mm = Matchmaker::default();
        let mut s = Prueba::default();
        registrar_servidor(&mut mm, &mut s);
        mm.manejar(
            Pedido { data: json!({ "Type": "PlayerMatchmakingStart" }), servidor: None, jugador: Some(1001) },
            &mut s,
        );
        mm.manejar(
            Pedido { data: json!({ "Type": "PlayerMatchmakingCancel" }), servidor: None, jugador: Some(1001) },
            &mut s,
        );
        assert!(mm.tickets.is_empty());
        mm.vencio_validacion(1, &mut s);
        assert!(!s.a_jugadores.iter().any(|(_, m)| m["Type"] == "PlayerMatchmakingReservation"));
    }

    #[test]
    fn update_sin_registro_asume_puertos() {
        let mut mm = Matchmaker::default();
        let mut s = Prueba::default();
        mm.manejar(
            Pedido { data: json!({ "Type": "GameServerUpdate", "Id": "900719925", "bAllowJoin": true }), servidor: Some("x".into()), jugador: None },
            &mut s,
        );
        let sv = &mm.servidores["x"];
        assert_eq!(sv.game_port, Some(json!(7777)));
        assert_eq!(sv.beacon_port, Some(json!(10455)));
        assert_eq!(sv.id_steam, Some(json!("900719925")));
    }
}
