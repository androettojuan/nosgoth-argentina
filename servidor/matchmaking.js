// Matchmaker mínimo de Nosgoth (mensajes MatchmakingData_*_K del UnrealScript).
//
// El juego manda POST /matchmaking con {"data":"<JSON>"}; el JSON trae "Type" = nombre de la clase sin
// "MatchmakingData_" ni el sufijo (_K/_X). La respuesta no va en el HTTP sino por el WebSocket de Phosphorous:
//   {"id":"Matchmaking","responseJson":"<JSON con Type>"}
//
// Flujo:
//   servidor dedicado: ServerRegister -> (GenericResponse) ; ServerUpdate / ServerPing periódicos
//   jugador:           PlayerStateRequest -> PlayerStateResponse
//                      PlayerMatchmakingStart -> TicketStatusUpdate -> TicketValidationRequest (al servidor)
//                      servidor: TicketValidationResponse -> PlayerReservation (a cada jugador del ticket)
//
// OJO: el "Type" NO es el nombre de la clase; es una propiedad por defecto de cada clase (leída en vivo, +0x3c):
//   ServerRegister->GameServerRegister, ServerUpdate->GameServerUpdate, ServerUnregister->GameServerUnregister,
//   ServerPing->GameServerPing, ServerPlayerReservationExpire->ReservationExpire, ServerPlayerLeave->PlayerLeave,
//   ServerGameResult->GameResult, ServerRatingUpdate->MMRUpdates, PlayerReservation->PlayerMatchmakingReservation,
//   TicketStatusUpdate->TicketStatus, PlayerRejoinServer->PlayerRejoin, MatchmakingLockoutError->MMLockoutError.
//   El resto coincide con la clase (PlayerStateRequest/Response, PlayerMatchmakingStart/Cancel, ClientPing,
//   TicketValidationRequest/Response, GenericResponse, MMSetting, PlayerJoinFriend, PlayerPenaltyUpdate).
// Campos sacados en vivo con herramientas/listar-propiedades.py (ver docs/mensajes-matchmaking-crudo.txt).

const servidores = new Map(); // Id -> { Id, ServerName, IP, GamePort, BeaconPort, BuildID, Region, PlaylistId, bAllowJoin, visto }
const tickets = new Map();    // TicketID -> { TicketID, lider, jugadores: [id], PlaylistId, TournamentId, destinatarios: [semId], serverId }
let proximoTicket = 1;

function crear({ log, notifyPlayer, notifyServer, ipPublica }) {
  const aJugador = (semId, obj) => notifyPlayer(semId, { id: 'Matchmaking', responseJson: JSON.stringify(obj) });
  const aServidor = (serverId, obj) => notifyServer(serverId, { id: 'Matchmaking', responseJson: JSON.stringify(obj) });
  const generica = (tipo, extra) => Object.assign({ Type: 'GenericResponse', RequestType: tipo, bSuccess: true, Error: '' }, extra);

  function elegirServidor(playlistId) {
    const vivos = [...servidores.values()].filter((s) => Date.now() - s.visto < 120000);
    return vivos.find((s) => s.bAllowJoin !== false && (s.PlaylistId === playlistId || !s.PlaylistId)) || vivos[0];
  }

  function reservar(t) {
    const s = servidores.get(t.serverId);
    if (!s) return;
    const reserva = {
      // ServerID debe ser el id de Steam del game server (el script hace OwningServerId = StringToQword(ServerID) y
      // con eso el cliente se conecta por sockets P2P de Steam). ServerIP tiene que ser una IPv4 válida (si no, el
      // juego no arma el resultado de búsqueda: "Notified to travel with no search result").
      Type: 'PlayerMatchmakingReservation', ServerID: /^\d{6,}$/.test(String(s.IdSteam || '')) ? String(s.IdSteam) : s.Id, ServerName: s.ServerName || 'Servidor', ServerIP: ipPublica(s),
      GamePort: s.GamePort, BeaconPort: s.BeaconPort, PlaylistId: t.PlaylistId, TournamentId: t.TournamentId || '',
      LeaderId: { Id: t.lider }, MaxLockoutTimeSeconds: 0,
    };
    for (const semId of t.destinatarios) aJugador(semId, { ...reserva, ServerIP: ipPublica(s, semId) });
    log('matchmak', { resumen: `reserva del ticket ${t.TicketID} en ${s.Id} (${reserva.ServerIP}:${s.GamePort}, beacon ${s.BeaconPort})`, reserva });
  }

  // semIdDe(id de juego) -> semId del WebSocket al que hay que avisarle.
  function manejar({ data, serverId, me, semIdDe }) {
    if (!data || typeof data !== 'object') return;
    // El servidor dedicado manda los tipos con prefijo "Game" (GameServerRegister, GameServerUpdate, ...).
    const tipo = String(data.Type || '').replace(/^Game(?=Server)/, '');
    if (serverId) {
      if (tipo !== 'ServerPing') log('matchmak', { resumen: `del servidor ${serverId}: ${data.Type}`, data });
      const s = servidores.get(serverId) || { Id: serverId };
      s.visto = Date.now();
      servidores.set(serverId, s);
      if (tipo === 'ServerRegister') {
        Object.assign(s, { IdSteam: data.Id, ServerName: data.ServerName, IP: data.IP, GamePort: data.GamePort, BeaconPort: data.BeaconPort, BuildID: data.BuildID, Region: data.Region });
        log('matchmak', { resumen: `servidor ${serverId} registrado: ${data.IP}:${data.GamePort} beacon ${data.BeaconPort}` });
        aServidor(serverId, generica(tipo, { GameServerID: serverId }));
      } else if (tipo === 'ServerUpdate') {
        Object.assign(s, { PlaylistId: data.PlaylistId, bAllowJoin: data.bAllowJoin, bMatchInProgress: data.bMatchInProgress, Players: data.Players });
        // Si el emulador se reinició después de que el servidor se registró, no conocemos sus datos:
        // el Update trae el id de Steam y se asumen los puertos por defecto del dedicado.
        if (!s.IdSteam && data.Id) s.IdSteam = data.Id;
        if (!s.GamePort) s.GamePort = 7777;
        if (!s.BeaconPort) s.BeaconPort = 10455;
      } else if (tipo === 'TicketValidationResponse') {
        // El servidor contesta con los dueños de los tickets aceptados: "AcceptedTickets":[{"Id":"1001"}].
        for (const tk of data.AcceptedTickets || []) {
          const dueno = String((tk && tk.Id) != null ? tk.Id : tk);
          for (const t of tickets.values()) {
            if (t.serverId === serverId && t.lider === dueno && !t.reservado) { t.reservado = true; reservar(t); }
          }
        }
      } else if (tipo === 'ServerUnregister') {
        servidores.delete(serverId);
      }
      return;
    }
    const idJuego = (data.PlayerID && data.PlayerID.Id) || (me && String(me.semId));
    const destino = me ? me.semId : semIdDe(idJuego);
    if (tipo === 'PlayerStateRequest') {
      aJugador(destino, { Type: 'PlayerStateResponse', PlayerID: { Id: idJuego }, LockoutTime: 0, bHasRejoin: false, RejoinTime: 0, UnrankedPenaltyLevel: 0, RankedPenaltyLevel: 0 });
    } else if (tipo === 'PlayerMatchmakingStart') {
      const miembros = (data.PartyMembers || []).map((m) => (m && m.Id && m.Id.Id) || (m && m.Id) || m).filter(Boolean).map(String);
      const jugadores = [...new Set([idJuego, ...miembros])];
      const s = elegirServidor(data.PlaylistId);
      const t = {
        TicketID: proximoTicket++, lider: idJuego, jugadores, PlaylistId: data.PlaylistId, TournamentId: data.TournamentId,
        destinatarios: [...new Set([destino, ...miembros.map(semIdDe)])].filter((x) => x != null), serverId: s && s.Id,
      };
      tickets.set(t.TicketID, t);
      aJugador(destino, { Type: 'TicketStatus', PlayerID: { Id: idJuego }, TicketID: t.TicketID, Status: s ? 'Searching' : 'NoServers', AverageWaitTime: 5 });
      if (!s) { log('matchmak', { resumen: `ticket ${t.TicketID}: no hay servidores dedicados registrados` }); return; }
      aServidor(s.Id, {
        Type: 'TicketValidationRequest', PlaylistId: data.PlaylistId, TournamentId: data.TournamentId || '',
        Tickets: [{
          TicketID: t.TicketID, OwnerId: { Id: idJuego }, LeaderId: { Id: idJuego }, SplitID: 0, Type: '', bAccepted: false, RejectReason: '', Team: 0,
          Players: jugadores.map((id) => ({ Id: { Id: id }, MMR: 1000, MMRStdDev: 100, UnrankedPenaltyLevel: 0, RankedPenaltyLevel: 0 })),
        }],
        testId: [],
      });
      // Si el servidor no contesta la validación, igual mandamos la reserva.
      setTimeout(() => { if (!t.reservado) { t.reservado = true; reservar(t); } }, Number(process.env.ESPERA_VALIDACION_MS || 3000));
    } else if (tipo === 'PlayerMatchmakingCancel') {
      for (const [id, t] of tickets) if (t.lider === idJuego) { t.reservado = true; tickets.delete(id); }
    }
  }

  return { manejar, servidores, tickets };
}

module.exports = { crear };
