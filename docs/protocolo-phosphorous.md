# Protocolo Phosphorous (Nosgoth) — especificación para el emulador

Fuentes analizadas (todas en `decompilado\`, carpeta que no se publica):

| Abrev. | Archivo | Qué es |
|---|---|---|
| **C** | `PhosphorousLauncherComponent.cs` | Componente .NET que corre **dentro de Nosgoth.exe** (Binaries\Win32), servidor TCP local + cliente REST/WS |
| **CL** | `PhosphorousClientLib.cs` | Structs binarios (C++/CLI) del protocolo TCP local con `ph_sdk.dll` |
| **LD** | `PhosphorousLauncherLoader.cs` | DLL mixta con la exportación nativa `loadLauncher` |
| **NL** | `NosgothLauncher.cs` | Launcher exterior de Steam (CEF). **Incluye una segunda copia (más nueva) del componente** (NL:4332-6710) |

Además, en modo solo lectura, se inspeccionaron cadenas de los binarios nativos de la instalación encontrada en
`D:\Juegos\SteamLibrary\steamapps\downloading\200110\` (la carpeta `common\nosgoth` está vacía): `NosgothLauncher.exe.config`,
`Binaries\Win32\ph_sdk.dll`, `Binaries\Win32\Gaia.dll`, `Binaries\Win32\Nosgoth.exe`. Todo lo que sale de esas cadenas
está marcado como **(cadenas)** y es evidencia más débil que el código decompilado.

Convenciones: `C:123` = archivo C, línea 123. **(inferido)** = deducción no confirmada por el código.

---

## 0. Resumen ejecutivo

1. Hay **tres** clientes de red distintos en la versión final de Steam:
   - **Launcher (NL)**: REST con cabecera `EIMS` + WebSocket `…/v2`. Sirve una página web (CEF) y lanza el juego con `-eims="<token>"`.
   - **Componente Phosphorous (C)**: cargado *in-process* por `ph_sdk.dll` dentro de `Nosgoth.exe`; REST con **cookies de sesión** + WebSocket en la raíz (`ws://host:puerto`). Es el que hace matchmaking (`/matchmaking`), party, presencia, amigos y registro de servidores dedicados.
   - **Gaia.dll (nativo, cpprest)** (cadenas): otra SDK social (party, relaciones, conversaciones, usuarios, *y matchmaking*) con cabecera `EIMS`. No está en el código .NET. Ver §9.
2. El matchmaking del componente es **asíncrono**: `POST /matchmaking` sólo devuelve OK; el resultado llega por WebSocket como `{"id":"Matchmaking","responseJson":"<string>"}` y el componente pasa ese string **tal cual** al juego. **El esquema de `responseJson` (incluida la IP:puerto del servidor) NO está en el código .NET** — lo interpreta el UnrealScript/Nosgoth.exe. Es el bloqueo principal.
3. Para redirigir: lanzar `Nosgoth.exe` con `-phAddress=http://<ip>:<puerto>` (cadenas) y usar **HTTP/WS sin TLS**. En el launcher: editar `phosphorousApiUrl` y `launcherUrl` en `NosgothLauncher.exe.config`.
4. Cargas/inventario/perfil ("Data WebService") **no** pasan por Phosphorous: van al "Online Suite" de Eidos (`https://blackcloth.os.eidos.com`) (cadenas). Ver §7.

---

## 1. Cómo se determina la URL base de la API y la del WSS

### 1.1 Componente in-game (C) — el importante para el juego

- Estado global en `Util` (C:2822-2861):
  - `s_hostname = "localhost:3000"` por defecto (C:2822). Es **host[:puerto] sin esquema ni ruta**.
  - `s_useSecure = false` por defecto (C:2824).
  - `s_httpUrl = (useSecure ? "https://" : "http://") + s_hostname` (C:2826-2836).
  - `s_wssUrl = (useSecure ? "wss://" : "ws://") + s_hostname` (C:2838-2848) → **el WebSocket va a la raíz `/`**, sin ruta.
  - `s_baseUrlDomain` = parte de `s_hostname` antes de `:` (C:2850-2861); se usa como *domain* de las cookies `ds_info`.
  - `URL(rel, qs)` = `s_httpUrl + rel + "?" + k=v&…` **sin URL-encoding** (C:2874-2890). Cuidado con espacios/`&` en valores (p. ej. el `message` del chat de amigos).
- Quién los fija: `App.startSilent(hostname, requestPort, notifyPort, useSecure, silentLog, filename)` (C:744-765), llamado por la exportación nativa
  `loadLauncher(char* baseUrl, int requestPort, int notifyPort, int useSecure, int silent, char* logFilename)` (LD:153-161).
- `loadLauncher` la llama `ph_sdk.dll` (cadenas: `"loadLauncher"`, `"Fatal Error: Unable to find proc 'loadLaucher' in the loaded DLL"`, `"SDK::initEx"`,
  `"Incorrect baseURL: %s"`, `"Protocol: "`, `", Host: "`, `"http"`, `"Using http - unsecure"`, `"SDK Using Ports - Request: %d, Notify: %d"`).
  **(inferido)** ph_sdk recibe una URL completa, la parte en protocolo + host, pasa `host[:puerto]` como `baseUrl` y `useSecure = (protocolo != "http")`.
  Exportaciones: `ph::SDK::init(const char*, int, int, bool, const char*)`, `init(bool, const char*, int, int, const char*, const char*)`,
  `initEx(const char*, bool, bool, int, int, const char*)`.
- De dónde saca Nosgoth.exe la URL (cadenas, adyacentes en `Nosgoth.exe` @0x011f2868-0x011f29a0 y @0x01343e04/0x01344014/0x01344c70):
  - `https://api.vapour.sqexeu.com` (prod, por defecto **(inferido)**)
  - switch `phpreprod` → `https://api-pp.vapour.sqexeu.com`
  - switch `phstaging` → `http://docker-onlinedev-phosphorous-stage.netops.eidosinteractive.com/`
  - parámetro **`-phAddress=`** → URL arbitraria **(inferido: tiene prioridad)**.
  - Mensajes: `"No server address specified. Unable to initialize Phosphorous."`, `"Phosphorous has been initialized. Address: %s Request Port: %d Notify Port: %d"`, `"Phosphorous is disabled"`.
- No hay lectura de registro, variables de entorno ni archivos de config para la URL en C. (El registro `HKCU\Phosphorous` sólo guarda credenciales del modo no-silencioso, C:380-436, y `autoLogin` exige `URL == s_httpUrl`, C:431; no aplica al juego.)

**Qué cambiar:** lanzar `Nosgoth.exe ... -phAddress=http://<ip>:<puerto>` (sin barra final ni ruta: C concatena `"http://" + host + "/user/..."`, así que **cualquier ruta en la URL base se pierde o rompe las rutas**, inferido). El emulador debe servir REST **y** WebSocket en el **mismo** host:puerto, WebSocket en `/`.

### 1.2 Launcher exterior (NL)

- Config `NosgothLauncher.exe.config`, sección `environmentsSection` (NL:622-653, NL:761-822). Archivo real:
  ```xml
  <environments defaultEnvironment="steam-prod">
    <environment name="steam-prod"
      launcherUrl="https://api.vapour.sqexeu.com/nosgoth?platform=steam"
      phosphorousApiUrl="https://api.vapour.sqexeu.com"
      launcherUpdateEnabled="false" gameLibraryUpdateEnabled="false"
      useSteam="true" serverDisabled="true" overrideOverlayUrlScheme="true"/>
  </environments>
  ```
- Selección de entorno: un argumento de línea de comandos igual al nombre del entorno (con o sin `-`) lo elige (NL:635-648); si no, `defaultEnvironment` (NL:649-652). Se puede **añadir** un entorno `<environment name="revival" .../>` y lanzar `NosgothLauncher.exe -revival`.
- `PhosphorousApiUrl` → `HttpClient.BaseAddress` (NL:1800). Las rutas son relativas sin `/` (`"user"`, `"packages"`…), así que la base debe terminar en `/` si lleva ruta (inferido; `new Uri("http://ip:port")` ya añade `/`).
- `WssUrl = phosphorousApiUrl.Replace("http://","ws://").Replace("https://","wss://").TrimEnd('/') + "/v2"` (NL:512).
- `launcherUrl` = página que carga CEF (NL:7691). Hay que servir una página propia.
- Otros atributos útiles: `gameArguments` (se antepone a los args de Nosgoth.exe, NL:793-794, NL:3629), `overrideExecutablePath` (NL:808), `bypassAuth` (NL:799, NL:1271: marca la cuenta por defecto como autenticada), `serverDisabled` (NL:796; si es `false` el launcher abre su propio servidor TCP en 45301/45302, NL:276-280, NL:6262-6275).
- Registro `HKCU\Software\Square Enix\Nosgoth Launcher` (NL:847): sólo MD5/build/locale/rutas, no URLs.

### 1.3 HTTPS / validación de certificados

| Cliente | REST | WebSocket |
|---|---|---|
| C (in-game) | `ServicePointManager.ServerCertificateValidationCallback` → `true` **siempre** (C:2961). Acepta cualquier certificado. | WebSocket4Net sin `AllowUnstrustedCertificate` (C:3173-3181) → **(inferido)** valida el certificado; un cert autofirmado fallaría. |
| NL embebido | mismo `=> true` (NL:6379), pero sólo se instala al primer `MakeRequest` | igual (NL:6596) |
| NL launcher (HttpClient) | sin callback propio → validación normal de .NET (inferido) | WebSocket4Net, valida (inferido) |
| CEF (`launcherUrl`) | validación normal de Chromium (inferido) | — |
| Gaia.dll (cpprest) | validación WinHTTP (inferido) | `"URI scheme must be 'ws' or 'wss'"` (cadenas) |

**Recomendación:** usar **http:// y ws://** en todo. Con `http`, ph_sdk pone `useSecure=0` ("Using http - unsecure").

### 1.4 ¿El launcher pasa URL/tokens/puertos al juego?

- Sí pasa el token, **no** la URL ni los puertos: `Nosgoth.exe` recibe
  `"{gameArguments} -language={ISO3 en mayúsculas} -eims=\"{EimsToken}\""` + **todos los argumentos no reconocidos** del launcher (NL:3628-3629, NL:3675).
  → Truco: `NosgothLauncher.exe -phAddress=http://ip:puerto` reenvía `-phAddress=...` al juego (no es un argumento conocido, NL:677-685), o ponerlo en `gameArguments`.
- `GameBuildArgumentsResolver` (`{connectionString}` = `PhosphorousApiUrl`, NL:1344-1370) existe pero `Play()` **no lo usa** (NL:3620-3670).
- Puertos: el componente in-game usa los que le pasa ph_sdk (`requestPort`/`notifyPort`; si ≤0, los por defecto `Api.s_defaultRequestPort=45301`, `s_defaultNotifyPort=45302`, CL:1328-1330, C:547-549, C:752-759). Cadenas de ph_sdk: `"Input ports: %d, %d"`, `"RPort: %s"` (inferido: configurable desde el juego).

---

## 2. Cadena de lanzamiento

```
Steam (appid 200110)
  └─ NosgothLauncher.exe [args]                         (entorno steam-prod; useSteam=true → SteamAPI.Init, NL:6744-6781)
       ├─ CEF carga launcherUrl; expone objeto JS "ph" = NosgothBrowserObject (NL:3480)
       │    JS → ph.GetSteamAuthToken()  (ticket Steam en hex, NL:3489-3501)
       │    JS → ph.SetEIMSToken(token)  → GET {api}/user  con cabecera EIMS (NL:3557-3561, NL:1275-1293, NL:1766-1769)
       ├─ WebSocket {api-ws}/v2 con cabeceras EIMS y platform (NL:4107-4124)
       └─ Play(): Process.Start(InstallationPath\Binaries\Win32\Nosgoth.exe,
                  "-language=ENG -eims=\"<token>\" <args no reconocidos>", cwd=Binaries\Win32)   (NL:3620-3697)
             └─ Nosgoth.exe
                  ├─ UGaia: "eims=" / "No valid EIMS token was provided!" (cadenas) → Gaia.dll (REST+WS propios)
                  └─ UPhosphorous_K.Initialize → ph_sdk.dll SDK::init/initEx(url, …, reqPort, notifyPort, logfile)
                        ├─ LoadLibrary(PhosphorousLauncherLoader.dll) + GetProcAddress("loadLauncher")   (cadenas)
                        │     └─ loadLauncher(baseUrl, reqPort, notifyPort, useSecure, silent, logFilename) (LD:153)
                        │           └─ new App().startSilent(...) (C:744) → Server.connect(): TcpListener en IPv4 de "localhost"
                        │                                                     puertos reqPort y notifyPort (C:3807-3863)
                        └─ ph::Client::connect → TCP 127.0.0.1:reqPort y :notifyPort (cadenas "127.0.0.1",
                             "Unable to connect request socket!", "Unable to connect notify socket!")
```

Notas:
- `PhosphorousLauncherComponent` **no es un proceso aparte**: corre dentro de Nosgoth.exe (mismo proceso → una excepción no capturada en un hilo del componente tumba el juego, ver §5.6).
- Si la línea de comandos del launcher contiene `update`, en vez de lanzar el juego copia archivos y relanza (NL:298-356). No usar ese argumento.
- Arranque del launcher: si `launcherUpdateEnabled=true`, `CheckForUpdate()` hace `GET packages?app=NosgothLauncher&branch=<entorno>&component=main` **síncrono**; si falla, la excepción llega a `Main` y el launcher se cierra (NL:268, NL:3072-3083, NL:4261-4269). Con la config de Steam actual está en `false`.
- Log del componente: NLog en `${basedir}/<logFilename>` (o `ph_log.txt`), borrado al iniciar (C:682-707). Cadena del juego: `"%sPhosphorous\%sph.log"`. **Útil para depurar el emulador.**

---

## 3. Llamadas REST

### 3.1 Reglas comunes del componente in-game (C)

`Util.makeRequest` (C:2932-2998):
- `Content-Type: application/x-www-form-urlencoded` por defecto, **pero sin cuerpo**: todos los parámetros van en la *query string* (sin codificar).
- Si hay `body`: se serializa con JSON.NET, se codifica **ASCII** y `Content-Type: application/json` (C:2962-2974).
- `Accept: Accept=text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8` (sic, C:2952).
- Cabeceras extra sólo en matchmaking: `osenv` (C:1463-1465).
- **Autenticación = cookies.** Tras el login se guardan todas las `Set-Cookie` de la respuesta (C:226-253) y se reenvían en cada petición (`Util.get/post/...`, C:2892-2920). Nombres de cookie libres (el emulador decide, p. ej. `sid`). Si se pasa una lista de cookies explícita (p. ej. `ds_info`) **sustituye** a las de sesión (C:2894).
- Éxito = HTTP **200 o 201** (C:2780-2787). Cualquier otro código es error.
- **Errores (`PhError`)** (C:2707-2778): si el estado no es 200/201 se parsea el cuerpo como JSON y se lee `code` (int) y `message` (string). Si no se puede, `code = <status HTTP>`, `message = "Unknown server error"`.
  - ⚠️ En la rama `WebException` se hace `JObject.Parse(cuerpo)` **fuera de try** (C:2986-2988): un cuerpo de error vacío o no-JSON lanza excepción. **Responder siempre errores con JSON**:
    ```json
    { "code": 404, "message": "Party not found" }
    ```
  - `setupServerError` copia `code` → `hdr.serverError` y `message` → `hdr.errMsg`, y `hdr.errCode = -5 (kServerError)` (C:2009-2015).
  - Si la conexión falla del todo (`response == null`), `isOk()` lanza NullReferenceException; el handler lo captura y responde `kFail`.

`appToken`s hardcodeados: `7a82RgZz3Gr67f6ARU1A` (login Steam, C:333; también NL:1743) y `7a82RgZz3Gr67!5234ARST516arstb99hdharstohd1` (login LTT, C:351). El emulador puede ignorarlos.

### 3.2 Endpoints del componente in-game (C)

#### Login / sesión

| # | Método y ruta | Query | Cuerpo | Respuesta usada | Ref. |
|---|---|---|---|---|---|
| 1 | `POST /user/login/steam` | `steamId=<uint64>&appToken=7a82RgZz3Gr67f6ARU1A&stayLoggedIn=true` | — | JSON de cuenta + **Set-Cookie** | C:320-344, C:296-318 |
| 2 | `POST /user/login/test` | igual que 1 (si `testMode != 0` en SteamConnect) | — | igual | C:323-326 |
| 3 | `POST /user/login/ltt` | `longTermToken=<token>&appToken=7a82RgZz3Gr67!5234ARST516arstb99hdharstohd1` | — | igual. **El mensaje EIMSUserLogin usa este endpoint con el token EIMS como `longTermToken`** | C:346-358, C:999-1021 |
| 4 | `POST /user/login` | `email=..&password=..&stayLoggedIn=true` | — | igual | C:360-378 |
| 5 | `GET /user/session_validate` | — | — | JSON de cuenta (no usado en el flujo in-game) | C:199-224 |
| 6 | `POST /user/logout` | — | — | sólo código | C:274-294 |

Respuesta de login (campos leídos por `getClientState` C:1948-1974, `getMe` C:255-272, `longtermToken` C:128-143):

```json
{
  "semId": 1001,
  "steamId": "76561198000000000",
  "email": "jugador@revival.local",
  "longTermToken": "ltt-opcional",
  "semData": {
    "session": {
      "eims": "TOKEN-EIMS-opcional",
      "account": {
        "nickname": "Jugador",
        "country_code": "ES",
        "email_confirmed": 1,
        "avatar_url": "http://ip:puerto/avatar/1001.png"
      }
    }
  }
}
```
+ cabecera `Set-Cookie: sid=<id-de-sesión>; Path=/` (obligatoria: sin cookie, las peticiones siguientes y el WSS van sin autenticar).

Tipos: `semId` → `int` (`UserInfo.uid`); `email_confirmed` → `int` (mejor `1` que `true`); `steamId` → string ≤127; `nickname` ≤63; `country_code` ≤3; `email` ≤127; `eims` ≤511 (CL:1349-1366). `semData.session.account` **debe existir** (C:136 lo accede siempre).
⚠️ `saveSession` hace `sessionCookies.Add(cid.index, …)` (C:239): un segundo login con el mismo clientId lanza excepción → login falla. No importa si el juego sólo hace un login por conexión.

#### Amigos

| Mensaje TCP | Método y ruta | Query / cuerpo | Respuesta | Ref. |
|---|---|---|---|---|
| GetFriends (22) / GetFriendsCount (24) / IsFriend (25) | `GET /friends` | — | `{"friends":[Friend…], "requests":[Friend…]}` (se cachea por cliente) | C:1342-1353, C:470-484 |
| GetFriendRequests (32) | `GET /friends` | — | usa `requests` | C:1355-1366 |
| MakeFriendRequest (20) | `PUT /friends` | `targetUserId=<semId>` | código | C:1407-1411 |
| FriendRequestResponse (21) aceptar | `PATCH /friends` | `targetUserId=<semId>` | código | C:1296-1300 |
| FriendRequestResponse rechazar / DeleteFriend (23) | `DELETE /friends` | `targetUserId=<semId>` | código | C:1290-1294 |
| FriendChat (26) | `POST /friends/chat` | `targetUserId=<semId>&message=<texto sin codificar>` | código | C:1368-1376 |
| FriendSearch (30) | `GET /friends/search` | `search=<txt>&startIndex=<n>` | **array** `[Friend…]` (máx. 10) | C:1378-1393 |
| (no usado) | `GET /user/recentplayers` | `excludeFriends=True&excludeFriendInvites=True` | array | C:1325-1340 |

Objeto Friend (C:1302-1323): `{"semId":1002,"name":"Otro","avatarUrl":"","steamId":"7656…","isOnline":1}` (`isOnline` int).
Ejemplo `GET /friends`:
```json
{ "friends": [ {"semId":1002,"name":"Otro","avatarUrl":"","steamId":"76561198000000001","isOnline":1} ],
  "requests": [] }
```

#### Party

| Mensaje | Método y ruta | Query / cuerpo | Respuesta | Ref. |
|---|---|---|---|---|
| CreateParty (6) | `POST /party` | — | Party JSON (se leen `members` (array, obligatorio), `leader.semId`, `leader.platform`) | C:1488-1518 |
| ReadParty (14) | `GET /party` | — | Party JSON | C:1726-1753 |
| JoinParty (9), `hiPartyId==0` | `PUT /party/member` | `partyId=<loPartyId>` | Party JSON | C:1520-1555 |
| JoinParty, `hiPartyId!=0` | `PUT /party/member/steam` | `leaderSteamId=<uint64>` | Party JSON | C:1530-1534 |
| LeaveParty (10) | `DELETE /party/member` | opcional `semId=<id o steamId>&useSteam=true/false` (kick si se indica otro, inferido) | código | C:1557-1587 |
| PartyInvite (7) | `POST /party/member/invite` | `useSteam=true/false`; cuerpo `{"semIds":["1002","7656…"]}` | código | C:1683-1724 |
| RejectPartyInvite (8) | `POST /party/member/reject` | `partyId=<id>&useSteam=true/false` | código | C:1755-1787 |
| PartyChat (12) | `POST /party/message` | cuerpo `{"message":"hola"}` | código | C:1658-1681 |
| GameData (13) | `PUT /party/member/gamedata` | cuerpo `{"gameData":"<string ≤2047>"}` | código | C:1413-1436 |

Party JSON (C:1605-1624):
```json
{ "partyId": 5001,
  "leader":  {"semId":1001,"steamId":"76561198000000000","platform":"steam"},
  "members": [ {"semId":1001,"steamId":"76561198000000000","platform":"steam"},
               {"semId":1002,"steamId":"76561198000000001","platform":"steam"} ] }
```
(`partyId` no lo lee C; lo pongo por coherencia con las notificaciones. `gameData` de cada miembro **no** se copia desde REST; sólo llega por la notificación `GameData`.) Máx. 32 miembros (CL:1627).

#### Presencia

| Mensaje | Método y ruta | Query | Respuesta | Ref. |
|---|---|---|---|---|
| SetPresence (27) | `PUT /presence` | `type=..&appName=..&valueId=..&value=..` | código | C:1863-1902 |
| GetPresence (28) | `GET /presence` | `type, appName, valueId, value` + `targetSemId` si semId≠0 | **array**; se usa `[0]` con `appName, semId, value, valueId, type` | C:1816-1861 |
| DeletePresence (29) | `PUT /presence` (sic, no DELETE) | `type=..&appName=..` | código | C:1789-1814 |

```json
[ {"semId":1001,"type":"ingame","appName":"Nosgoth","valueId":"state","value":"menu"} ]
```
(Strings ≤255, CL:2336-2353. SetPresence/DeletePresence **no** llaman a `setupServerError`; un fallo sólo deja `errCode=-1`.)

#### Matchmaking

`ph.Matchmaking.Request` (17) → `C:1438-1486`:
- `POST /matchmaking` (+ `?serverId=<serverId>` si el struct trae serverId no vacío).
- Cabecera `osenv: <osEnv>` (por defecto `PROD`).
- Cookies: si `dsToken` no vacío → **sólo** cookie `ds_info=<dsToken>` (domain = host); si no → cookies de sesión del jugador.
- Cuerpo: `{"data":"<requestJson>"}` — `requestJson` es un **string** (JSON generado por el juego, ≤8191 chars). Antes se valida con `JsonConvert.DeserializeObject<GameSettings>(requestJson)` (C:1466): si no es JSON válido, excepción → `kFail`.
- Respuesta: sólo importa 200/201. **El resultado llega después por WSS** (§4, notificación `Matchmaking`).

Ejemplo de petición:
```http
POST /matchmaking HTTP/1.1
Cookie: sid=abc123
osenv: PROD
Content-Type: application/json

{"data":"{\"Type\":\"PlayerMatchmakingStart\",\"PlaylistId\":1,...}"}
```
(El contenido de `data` es del juego; los nombres `Type/PlaylistId/...` son **(inferido)** de las cadenas de Gaia.dll: `Id, OSEnv, PartyMembers, SearchRegion, Region, TournamentId, PlaylistId, Type, PlayerId, PlayerMatchmakingStart`. Hay que capturarlo en vivo.)

Respuesta mínima: `HTTP 200` con `{}`.

#### Servidor dedicado

| Mensaje | Método y ruta | Query | Cookies | Ref. |
|---|---|---|---|---|
| RegisterDedicatedServer (15) | `POST /dedicated_server` | `serverId=<id>` | sólo `ds_info=<token>` | C:1904-1946 |
| UnregisterDedicatedServer (16) | `DELETE /dedicated_server` | `serverId=<id>` | sólo `ds_info=<token>` | C:2048-2076 |

Tras un registro OK abre el WSS de servidor (§4.2) y espera a que conecte (bloqueante) antes de responder.

#### Entitlements (no usados por el juego)

`GET /entitlement?appName=..&componentName=..&branchName=..` → array `[{"branchName":"Production"}]` (C:450-459, C:2173-2211; sólo lo usa `GameSettings.load`, que nadie llama). `POST /entitlement?...&offerId=..` (C:438-448, sin uso).

### 3.3 Endpoints del launcher (NL)

Cliente `PhosphorousApiClient` (NL:1791-1894): `HttpClient` con `BaseAddress = phosphorousApiUrl`; parámetros en query con `Uri.EscapeDataString`, omitiendo valores vacíos (NL:1804-1812). Éxito = cualquier 2xx; si no, excepción (NL:1814-1823). Respuestas deserializadas con JSON.NET (insensible a mayúsculas).

| Uso | Método y ruta | Cabeceras / query | Respuesta | Ref. |
|---|---|---|---|---|
| `SetEIMSToken` desde la web | `GET user` | `EIMS: <token>` | `User` | NL:1766-1769 |
| login por SteamID (no usado si serverDisabled) | `POST user/login/steam?steamId=..&appToken=..&stayLoggedIn=true` | — | `User` | NL:1735-1752 |
| actualización juego (si `gameLibraryUpdateEnabled`) | `GET packages?eims=..&app=Nosgoth&branch=<currentBranch>&component=main` | — | `[GamePackage]` | NL:2649-2663 |
| actualización launcher (si `launcherUpdateEnabled`) | `GET packages?app=NosgothLauncher&branch=<entorno>&component=main` | — | `[GamePackage]` (devolver `[]`) | NL:3072-3083 |
| presencia (no se ve llamado) | `POST presence` form `appId=..` | `EIMS` | — | NL:1771-1777 |
| otros sin uso visible | `GET app`, `GET app?appName=`, `GET entitlement/read_build` | | | NL:1715-1733 |

`User` (NL:1693-1702):
```json
{ "id": "1001", "email": "jugador@revival.local", "name": "Jugador", "avatarUrl": "" }
```
(`id` debe ser numérico en texto: la copia embebida hace `Convert.ToInt32(SemId)`, NL:5458.) Si `GET user` falla, el launcher **igualmente** marca la cuenta como autenticada con datos vacíos (NL:1288-1292).

Copia embebida del componente en NL (sólo si `serverDisabled=false`): mismas rutas que C pero `Util.URL` usa `new Uri(base, rel)` + `Uri.EscapeDataString` (NL:6319-6323), **no envía cookies de sesión** (cookies `null`, NL:6325-6348) y la autenticación es la cabecera `EIMS` en el WSS (NL:6593) y la cookie `EIMS` sólo en `/matchmaking` (NL:4980). `GetFriends`/`IsFriend`/`GetFriendsCount` devuelven vacío sin llamar a la API (NL:4824-4911). El login de EIMSUserLogin usa `GET user` (NL:4551-4571).

---

## 4. WebSocket (notificaciones)

### 4.1 Componente in-game (C), conexión de jugador

- URL: `ws://<host:puerto>` (o `wss://`), **ruta `/`** (C:2838-2848, C:3173).
- Librería WebSocket4Net; subprotocolo `""`; ping automático cada 30 s (C:3178-3179).
- Se abre tras un login OK (`postLogin` → `wssConnect`, C:1983-2007) y la respuesta TCP del login espera a `Opened` (bloqueante: si el WS nunca abre, el juego se queda colgado esperando, inferido). Si cae: reintenta hasta 10 veces (C:3268-3297).
- **Handshake/autenticación**: cabecera `Cookie:` con las cookies de sesión del login (valores con `%40`→`@` y `%3A`→`:`, C:176-192) **más** `clientId=<client.clientId.ToString()>` (C:3169). Ojo: `ClientId` no sobrescribe `ToString()`, así que el valor literal es `PhosphorousLauncherComponent.SEM.ClientId` (C:2277-2297) — no sirve para nada; el emulador debe identificar al usuario por la cookie de sesión.
- El cliente nunca envía mensajes de aplicación; sólo recibe.

### 4.2 Conexión de servidor dedicado

`dsConnect(token, serverId)` (C:3190-3200): misma URL; cookies `ds_info=<token>` y `ds_serverId=<serverId>` (sin `clientId`). Reintentos infinitos (C:3121, C:3272).

### 4.3 Formato de mensaje servidor → cliente (C:3231-3266)

Texto JSON con campo **`id`** = nombre del tipo de notificación (nombre de clase `ph.XxxNotify` sin `Notify`, C:3362-3378) y los campos **al mismo nivel**:

```json
{ "id": "Matchmaking", "responseJson": "{...string JSON...}" }
```

| `id` | Campos JSON leídos | struct (id TCP) | Ref. handler |
|---|---|---|---|
| `Matchmaking` | `responseJson` (string ≤8191) | MatchmakingNotify (38) | C:882-889 |
| `PartyInvite` | `partyId` (int), `leaderName`, `leaderSteamId` | PartyInviteNotify (33) | C:933-941 |
| `JoinParty` | `name`, `semId`, `steamId` | JoinPartyNotify (34) | C:891-899 |
| `LeaveParty` | `name`, `semId`, `steamId`, `forced` (bool) | LeavePartyNotify (35) | C:901-910 |
| `PartyDeleted` | `partyId`, `leaderName`, `leaderSteamId` | PartyDeletedNotify (36) | C:923-931 |
| `PartyChat` | `senderSemId`, `senderSteamId`, `senderName`, `message` | PartyChatNotify (37) | C:912-921 |
| `GameData` | `semId`, `steamId`, `name`, `gameData` (≤2047) | GameDataNotify (39) | C:864-873 |
| `Logout` | — | LogoutNotify (41) | C:875-880 |
| `FriendRequestReceived` | `name`, `semId`, `steamId` | (42) | C:854-862 |
| `FriendRequestResponse` | `name`, `semId`, `steamId`, `rejected` (int) | (43) | C:843-852 |
| `FriendOnline` | `name`, `semId`, `steamId` | (44) | C:831-841 |
| `FriendOffline` | `name`, `semId`, `steamId` | (45) | C:819-829 |
| `FriendChat` | `name`, `semId`, `steamId`, `message` | (46) | C:807-817 |
| `FriendsList` | — | (40) **sin handler** → excepción capturada, se ignora | — |

Ejemplos:
```json
{"id":"PartyInvite","partyId":5001,"leaderName":"Jugador","leaderSteamId":"76561198000000000"}
{"id":"JoinParty","semId":1002,"name":"Otro","steamId":"76561198000000001"}
{"id":"GameData","semId":1002,"name":"Otro","steamId":"76561198000000001","gameData":"..."}
{"id":"Logout"}
```
Un `id` desconocido se registra y se ignora (C:3237-3241). Las notificaciones se reenvían por el socket *notify* del cliente TCP (C:3544-3587).

**Cómo aprende el juego la IP:puerto del servidor:** sólo a través de `Matchmaking.responseJson`, que el componente copia sin tocar a `MatchmakingNotify.responseJson` (C:886-887) → callback nativo `onMatchmakingNotify` (cadena `"onMatchmakingNotify: %s"`) → UnrealScript (`OnMatchmakingNotify`, cadenas). **El esquema no está en el .NET.** Pistas (cadenas de Gaia.dll, otro cliente del mismo backend): tipos de mensaje `matchmaking:PlayerMatchmakingStart`, `matchmaking:PlayerMatchmakingReservation`, `matchmaking:PlayerMatchmakingCancel`, `matchmaking:PlayerStateResponse`, `matchmaking:TicketStatus`, `matchmaking:ClientPing`, `matchmaking:GenericResponse` **(inferido: el `responseJson` probablemente es uno de estos, y la "Reservation" contiene la dirección del servidor)**. Nosgoth.exe tiene clases `UMatchmakingServerMessage_X`, `UMatchmakingMessageManager_X` (cadenas) que parsean esto en script.

### 4.4 WebSocket del launcher (NL)

- URL `{phosphorousApiUrl con ws}/v2` (NL:512); cabeceras `EIMS: <token>` y `platform: steam` (NL:4110-4114). Sin cookies.
- Mensajes con sobre `{"event":"...","channel":"...","data":{...}}` (NL:3808-3846):
  - `launcher:steam:new_build` `data.buildId` → si difiere de la versión, el launcher **se cierra** (NL:3949-3972). No enviarlo.
  - `launcher:overlay:open_request` `data.url` → abre overlay con `?EIMS=..&platform=..` (NL:3974-4036).
  - `launcher:overlay:close_notification` (sólo log).
- Opcional para el emulador (si no se acepta la conexión, reintenta 10 veces y deja de molestar).

---

## 5. Protocolo TCP local ph_sdk.dll ↔ componente

> Si conservamos el componente .NET original **no hace falta reimplementarlo**; se documenta para depuración/escucha.

### 5.1 Transporte
- Dos `TcpListener` en la primera IPv4 de `Dns.GetHostEntry("localhost")` (normalmente 127.0.0.1) (C:3807-3843): **request** (def. 45301) y **notify** (def. 45302) (CL:1328-1330).
- ph_sdk se conecta a `127.0.0.1` (cadenas).

### 5.2 Encuadre
- Sin prefijo extra. Cada mensaje es el **struct completo** en little-endian, Pack=4, cadenas ANSI de longitud fija terminadas en NUL (`ByValTStr`), `bool` = 4 bytes.
- El primer campo del `Header` es `packetSize` = tamaño **total** del mensaje (cabecera incluida).
- Lectura (C:3690-3728): lee `sizeof(Header)` = **1052** bytes, luego hasta `packetSize`; tipo por `Header.id` comparado con el `s_id` estático de cada `ph.*.Request` (C:3422-3437).
- En el socket **notify** sólo se lee **un** mensaje (el `Connect`), luego deja de leer (`while (!isNotify)`, C:3727).
- Respuestas: por el socket request (`sendRawResponse`, C:3514-3528). Notificaciones: por el socket notify, sólo si el cliente tiene ambos sockets y `index != 0` (C:3544-3561).

### 5.3 Header (CL:1306-1324) — 1052 bytes

| Off | Tipo | Campo |
|---|---|---|
| 0 | int32 | packetSize |
| 4 | int32 | apiVersion (`Api.s_version = 2`, CL:1332) |
| 8 | int32 | appId (0) |
| 12 | int32 | clientId (−1 hasta el Connect) |
| 16 | int32 | id (tipo de mensaje) |
| 20 | int32 | errCode (`ClientError`) |
| 24 | int32 | serverError (`PhError.code`) |
| 28 | char[1024] | errMsg |

`ClientError` (CL:1289-1304): `kOk=0, kFail=-1, kSteamLoginFailure=-2, kWSSConnectError=-3, kWSSNoConnection=-4, kServerError=-5, kInvalidInput=-6`.

### 5.4 Handshake (clientId / isNotify)
1. ph_sdk abre socket request y envía `Connect.Request` (id 3) con `hdr.clientId=-1`, `isNotifySocket=0`, `processId=<pid>`.
2. El componente crea `ClientInfo` (requestSocket), le asigna `clientId` = contador (empieza en 1), crea su `WssClient` y responde `Connect.Response{clientId}` por el socket request (C:3643-3680, C:973-992).
3. ph_sdk abre el socket notify y envía `Connect.Request` con `hdr.clientId=<N>`, `isNotifySocket=1`. `callHandlerAsync` encuentra el cliente N y le asigna el socket como `notifySocket` (C:3599-3614); la respuesta `Connect.Response` va por el socket notify.
   ⚠️ Cualquier mensaje que llegue por el socket request con `clientId=N` **antes** del Connect de notify se asignaría como notifySocket (C:3606-3609) — ph_sdk debe respetar este orden.
4. Luego: `ClientState` (1), `SteamConnect` (2) o `EIMSUserLogin` (19) para login → abre WSS.

### 5.5 Tabla de mensajes (ids y tamaños calculados con Pack=4)

Tamaños derivados: `UserInfo`=844, `Friend`=712, `PartyPlayer`=2244, `Presence`=1028.

| id | Namespace | Request: campos tras `hdr` (tamaño) | Response: campos tras `hdr` (tamaño) | Handler C |
|---|---|---|---|---|
| 1 | ClientState | — (1052) | `int clientState; int loggedInState; UserInfo user` (1904) | 952 |
| 2 | SteamConnect | `int loSteamId, hiSteamId, testMode` (1064) | — (1052) | 2017 |
| 3 | Connect | `int isNotifySocket, processId` (1060) | `int clientId` (1056) | 973 / 3643 |
| 4 | Disconnect | — | — (no responde) | 994 / 3682 |
| 5 | GetServerInfo | — | `ServerInfo{int version}` | **sin handler** |
| 6 | CreateParty | — | `Party party` | 1488 |
| 7 | PartyInvite | `int numSemIds, useSteam; int lo[32]; int hi[32]` (1316) | — | 1683 |
| 8 | RejectPartyInvite | `int loPartyId, hiPartyId` (1060) | — | 1755 |
| 9 | JoinParty | `int loPartyId, hiPartyId` (1060) | `Party party` (75108 en el cable) | 1520 |
| 10 | LeaveParty | `int loSteamId, hiSteamId, useSteam` (1064) | — | 1557 |
| 11 | VoiceData | `int partyId, targetSemId, bufferLength; char buffer[4096]` (5160) | — | **sin handler** |
| 12 | PartyChat | `int partyId, targetSemId; char message[1024]` (2084) | — | 1658 |
| 13 | GameData | `char gameData[2048]` (3100) | — | 1413 |
| 14 | ReadParty | — | `Party party` (75108) | 1726 |
| 15 | RegisterDedicatedServer | `char token[1024]; char serverId[128]` (2204) | — | 1904 |
| 16 | UnregisterDedicatedServer | `char token[1024]; char serverId[128]` (2204) | — | 2048 |
| 17 | Matchmaking | `char requestJson[8192]; int requestJsonLength; char dsToken[1024]; char serverId[128]; char osEnv[64]` (10464) | — | 1438 |
| 18 | UserLogin | `char email[256]; char password[128]` (1436) | `int semId` (1056; nunca se rellena) | 2078 |
| 19 | EIMSUserLogin | `char eimsToken[512]` (1564) | — | 999 |
| 20 | MakeFriendRequest | `int targetSemId` (1056) | — | 1264 |
| 21 | FriendRequestResponse | `int requesterSemId; bool reject` (1060) | — | 1184 |
| 22 | GetFriends | `bool onlineOnly; int startIndex, count` (1064) | `int numFriends; Friend friends[256]` (183328) | 1125 |
| 23 | DeleteFriend | `int targetSemId` (1056) | — | 1023 |
| 24 | GetFriendsCount | — | `int numFriends` (1056) | 1105 |
| 25 | IsFriend | `int semId` (1056) | `bool result` (1056) | 1240 |
| 26 | FriendChat | `int targetSemId; char message[1024]` (2080) | — | 1049 |
| 27 | SetPresence | `Presence info` (2080) | — | 1863 |
| 28 | GetPresence | `int semId; Presence info` (2084) | `Presence info` (2080) | 1816 |
| 29 | DeletePresence | `char type[256]; char appName[256]` (1564) | `Presence info` (2080) | 1789 |
| 30 | FriendSearch | `char search[64]; int startIndex` (1120) | `int numResults; Friend friends[10]` (8176) | 1210 |
| 31 | BuyRuneStones | `char packId[64]; int id` (1120) | `int status` (ok 0 / error 1 / cancelled −1) | **sin handler** |
| 32 | GetFriendRequests | — | `int numRequests; Friend friends[256]` (183328) | 1075 |

Structs embebidos:
- `UserInfo` (CL:1339-1367): `int uid; int emailConfirmed; char steamId[128]; char nick[64]; char countryCode[4]; char email[128]; char eimsToken[512]`.
- `Friend` (CL:2318-2334): `int semId; int isOnline; char steamId[128]; char avatarUrl[512]; char name[64]`.
- `PartyPlayer` (CL:1609-1623): `int semId; char steamId[128]; char platform[64]; char gameData[2048]`.
- `Party` (CL:1625-1635): `PartyPlayer leader; int numMembers; PartyPlayer members[32]`. Join/ReadParty se serializan "a mano" con los 32 miembros en línea (`marshalParty`, C:1638-1656). **CreateParty** usa `sendResponse` normal (C:1517) → el array de clases con `ArraySubType=LPArray` se serializa como punteros (inferido: tamaño 3428, contenido de members basura) — no fiarse de members en CreateParty.
- `Presence` (CL:2336-2353): `int semId; char type[256], appName[256], valueId[256], value[256]`.
- `GetFriends`/`FriendSearch`/`GetFriendRequests` se serializan con `marshalFriends` (Friend en línea, C:1164-1182).

Notificaciones (por socket notify):

| id | Struct | Campos tras `hdr` | Tamaño |
|---|---|---|---|
| 33 | PartyInviteNotify | `int partyId; char leaderSteamId[128]; char leaderName[64]` | 1248 |
| 34 | JoinPartyNotify | `int semId; char steamId[128]; char name[64]` | 1248 |
| 35 | LeavePartyNotify | `int semId; char steamId[128]; int forced; char name[64]` | 1252 |
| 36 | PartyDeletedNotify | `int partyId; char leaderSteamId[128]; char leaderName[64]` | 1248 |
| 37 | PartyChatNotify | `int senderSemId; char senderSteamId[128]; char senderName[64]; char message[1024]` | 2272 |
| 38 | MatchmakingNotify | `char responseJson[8192]; int responseJsonLength` | 9248 |
| 39 | GameDataNotify | `int semId; char steamId[128]; char name[64]; char gameData[2048]` | 3296 |
| 40 | FriendsListNotify | igual que 39 | 3296 |
| 41 | LogoutNotify | — | 1052 |
| 42 | FriendRequestReceivedNotify | `Friend info` | 1764 |
| 43 | FriendRequestResponseNotify | `int rejected; Friend info` | 1768 |
| 44/45 | FriendOnline/OfflineNotify | `Friend info` | 1764 |
| 46 | FriendChatNotify | `Friend sender; char message[1024]` | 2788 |

### 5.6 Peligros
- Mensajes sin handler (5, 11, 31) o tipo desconocido: `deserialize` devuelve `null`/tipo sin sobrecarga → `RuntimeBinderException` dentro de un `Thread` sin try (C:3593-3638) → **posible cierre de Nosgoth.exe** (inferido).
- Los handlers se ejecutan en serie (cada hilo hace `Join` del anterior, C:3592-3598) y son **síncronos**: una petición HTTP lenta del emulador bloquea todas las demás.

---

## 6. Flujo del servidor dedicado

1. Nosgoth.exe en modo servidor (inferido: `Nosgoth.exe server <mapa>?... -ServerName=...`; cadenas `-ServerName=`, `"Nosgoth Server-"`, `"inc_"`) inicializa Phosphorous igual que el cliente (mismo ph_sdk + componente in-process, mismos puertos por defecto → **dos procesos en la misma máquina chocarían en 45301/45302** salvo que el juego pase otros puertos, inferido).
2. UPhosphorous_K.RegisterServer → `RegisterDedicatedServer` (15) con `token` y `serverId` (cadenas: `"Attempting to register server [%s] with token: %s"`, `"Invalid token! Unable to register dedicated server."`, `"No server id specified for Phosphorous! Please specify a valid unique server id..."`, `"Dedicated server has been registered with server id: %s"`). **De dónde salen token y serverId no se ve en el .NET** (inferido: línea de comandos/config leída en UnrealScript, o generados por el orquestador que lanza el servidor).
3. Componente → `POST /dedicated_server?serverId=<id>` con cookie `ds_info=<token>` (C:1910-1914).
4. Si 200/201 → WSS de servidor con cookies `ds_info`, `ds_serverId` (C:1917-1933, C:3190-3200). Responde `kOk` o `kWSSConnectError`.
5. El servidor recibe por WSS notificaciones `Matchmaking` (inferido: reservas de jugadores entrantes / inicio de partida) y usa `Matchmaking` (17) con `dsToken` + `serverId` para hablar con el matchmaker (`POST /matchmaking?serverId=..`, cookie `ds_info`, C:1444-1457; cadena `"Invalid server id! Unable to make matchmaking request to Phosphorous."`).
6. Al cerrar: `UnregisterDedicatedServer` (16) → `DELETE /dedicated_server?serverId=<id>` + `ds_info`, y cierra el WSS (C:2048-2076).

No hay en el .NET ninguna línea de comandos de lanzamiento del servidor dedicado.

---

## 7. Datos de juego: "Data WebService", loadouts, inventario, entitlements

- **Nada de esto está en el código .NET.** El componente sólo transporta `gameData` de party (string opaco ≤2047, `PUT /party/member/gamedata` + notificación `GameData`) y entitlements de ramas (`/entitlement`, sin uso en el juego).
- En Nosgoth.exe (cadenas):
  - `"Data WebService has been initialized in %f seconds."`, `"Data WebService has failed to initialize: HTTP Error Code: %d Error %d - %s - %s"`, entornos `PREDEV, DEV, PREPROD, TESTNET, TOOLSNET, predevnet`, `"Using environment: %s"`.
  - Cliente `ZWebServiceClient` del middleware "beacon/otnet" (Eidos Online Suite, `BLACKCLOTH-v5`) con base **`https://blackcloth.os.eidos.com`** + `/game/`, y `https://notification.os.eidos.com/game/`.
  - Funciones UnrealScript `UOnlineSuite_K::ReadCharacterLoadouts`, `WriteCharacterLoadout`, `AddInventoryItem`, `DeleteInventoryItem`, `UseInventoryItem`, `GetInventoryItems`, resultados `UServiceOperationResult_K`, `ServiceOperationResultItems_K`, `ServiceOperationResultItemOffers_K`, `UItemTemplateCache_K`, caché de imágenes `blackcloth/image_cache/items/`, campos `i64_txnId`, `i32_errorcode`, `s_errortext`, `s_currency`, `"No profile found, creating new profile"`, `"=== Title Storage ==="`, `"Login to SEM requires a valid default WebServiceClient."`.
  - `https://www.nosgoth.com/webstore/runestones` (tienda) y `BuyRuneStones` (31) sin handler en el componente.
- **Conclusión (inferido):** personajes, cargas, inventario, divisa y perfil vienen del "Online Suite" de Eidos (blackcloth), no de Phosphorous. URL **hardcodeada con https** → para emularlo hará falta redirigir DNS (`hosts`) y que el cliente nativo acepte nuestro certificado (o parchear la URL en el exe). Es un subproyecto aparte y probablemente imprescindible para pasar del menú principal.

---

## 8. Mínimo a implementar: login → menú → matchmaking → unirse a nuestro servidor dedicado

Suponiendo que se conserva el componente .NET y ph_sdk originales (no hay que emular el TCP local) y se lanza con `-phAddress=http://IP:PUERTO`.

### 8.1 Launcher (o saltárselo)
- **Opción A (sin launcher):** lanzar `Binaries\Win32\Nosgoth.exe -language=ENG -eims="tok-1001" -phAddress=http://IP:PUERTO` directamente (Steam debe estar abierto para el login por SteamID, inferido).
- **Opción B (con launcher):** en el `.config`, `phosphorousApiUrl="http://IP:PUERTO"`, `launcherUrl="http://IP:PUERTO/nosgoth?platform=steam"`, `gameArguments="-phAddress=http://IP:PUERTO"`. El emulador debe servir:
  1. `GET /nosgoth?platform=steam` → HTML que llame a `ph.SetEIMSToken("<token>")` (en CefSharp los métodos pueden quedar en camelCase: `ph.setEIMSToken`, inferido; probar ambos) y luego deje pulsar "Jugar" → `ph.Play()` / `ph.play()`.
  2. `GET /user` (cabecera `EIMS`) → `{"id":"1001","email":"…","name":"…","avatarUrl":""}`.
  3. (Opcional) WS `/v2` aceptando la conexión sin enviar nada.
  4. Si se activan actualizaciones: `GET /packages` → `[]`.

### 8.2 Juego (componente in-process) — imprescindible
1. **Login** (uno de los dos, según qué use el juego; implementar ambos):
   - `POST /user/login/steam?steamId=…` y/o `POST /user/login/ltt?longTermToken=<eims>` → JSON de cuenta (§3.2) + `Set-Cookie`.
2. **WebSocket** en `ws://IP:PUERTO/` que autentique por la cookie y **se abra** (si no abre, el login devuelve `kWSSConnectError`).
3. **Presencia**: `PUT /presence`, `GET /presence` → `[]` o `[{...}]`.
4. **Amigos** (el menú probablemente los pide): `GET /friends` → `{"friends":[],"requests":[]}`.
5. **Party**: `POST /party`, `GET /party` → Party JSON con el jugador como líder y único miembro; `PUT /party/member/gamedata` → 200; `DELETE /party/member` → 200. (Inferido: el juego crea/lee party antes de buscar partida.)
6. **Matchmaking**: `POST /matchmaking` → 200 `{}`; luego enviar por el WS del jugador `{"id":"Matchmaking","responseJson":"<JSON con la reserva y la IP:puerto del servidor>"}` — **esquema pendiente** (§4.3, §10).
7. **Servidor dedicado**: `POST /dedicated_server?serverId=…` (cookie `ds_info`) → 200; WS con cookies `ds_info`/`ds_serverId`; `POST /matchmaking?serverId=…` (cookie `ds_info`) → 200; `DELETE /dedicated_server` → 200; enviar al WS del servidor las notificaciones `Matchmaking` que espere (esquema pendiente).
8. **Errores**: siempre JSON `{"code":N,"message":"…"}` con estado ≠ 200/201.

### 8.3 Muy probablemente también necesario (fuera de Phosphorous)
- **Gaia** (§9): `GET /user`, `GET /users?ids=…`, `/relationships`, `/party…`, `/conversations/user` con cabecera `EIMS`, y su WebSocket (cabeceras `EIMS`, `APP_NAME`, `DS_INFO`).
- **Online Suite / blackcloth** (§7) para perfil, cargas e inventario.

---

## 9. Gaia.dll (no .NET; sólo cadenas)

Cliente nativo (cpprest/Casablanca, "The SDK for the Square Enix Game Platform") que Nosgoth.exe importa junto a ph_sdk (`?Eims@Gaia@@QBEPB_WXZ`, `UGaiaParty`, `UGaiaUsers`, `UGaiaRelationships`, `UGaiaConversations`). Inicializa con el token de `-eims=` (`"eims="`, `"No valid EIMS token was provided! Unable to initialize."`). Probablemente usa la misma dirección (`-phAddress`/por defecto) (inferido, cadenas adyacentes).

- Autenticación: cabecera `EIMS`; `Content-Type` `application/json` o `application/x-www-form-urlencoded`.
- Rutas: `/user`, `/users` (`ids`, `embedUser`), `/relationships`, `/relationships/block`, `/relationships/unblock`, `/relationships/remove`, `/conversations/user` (`conversationId`, `messages`, `author`, `body`, `createdAt`, `updatedAt`, `recipients`), `/party`, `/party/member`, `/party/member/invite` (cuerpo `{"semIds":[...]}`, `useSteam`), `/party/member/reject`, `/party/message`, `/party/member/gamedata` (`gameData`), `/matchmaking`, `/overlay/open_request` (`uri`).
- Campos de party: `members`, `invites`, `leader`, `platform`, `partyId`, `forced`, `senderSemId`; de usuario: `name`, `nickname`, `avatarUrl`, `semId`.
- Matchmaking: `Id`, `OSEnv`, `PartyMembers`, `SearchRegion`, `Region`, `TournamentId`, `PlaylistId`, `Type`, `PlayerId`, `PlayerMatchmakingStart`.
- WebSocket: `"Websocket Address: "`, esquemas `ws`/`wss`, cabeceras `APP_NAME`, `DS_INFO`; mensajes con `event`, `channel`, `data`, `id`, `senderId`, `status`, `keepalive`; eventos: `relationship:created|delete|blocked|unblocked`, `presence:online|offline|ingame`, `exit:multiple_session`, `exit:maintaince`, `user:purchase:completed`, `conversation:message`, `launcher:close_notification`, `launcher:overlay:close_notification`, `launcher:overlay:open_request`, `party:gamedata|invite|chat|kick|leave|deleted`, `matchmaking:PlayerMatchmakingStart|PlayerMatchmakingReservation|PlayerMatchmakingCancel|PlayerStateResponse|TicketStatus|ClientPing|GenericResponse`.
- Eventos hacia el juego: `PARTY_CREATED`, `PARTY_INVITE`, `PARTY_JOIN`, `WEBSOCKET_CONNECTED`, `SDK_MULTIPLE_INGAME_SESSIONS`, etc.

**(inferido)** La versión final de Nosgoth migró parte de lo social (y quizá el matchmaking) de Phosphorous/ph_sdk a Gaia. Hay que confirmar con capturas o RE de Nosgoth.exe/UnrealScript qué camino usa realmente cada función.

---

## 10. Bloqueos y pendientes

1. **Esquema de `responseJson` del matchmaking** (y de las notificaciones al servidor dedicado): no está en .NET. Siguiente paso: descomprimir `BCMPGame.upk`/paquetes de script (UE3, LZO) y decompilar las clases `Phosphorous_K`, `MatchmakingMessageManager_X`, `MatchmakingServerMessage_X` con UE Explorer, o RE de Nosgoth.exe. Los nombres de Gaia (`PlayerMatchmakingReservation`, etc.) son el mejor punto de partida.
2. **Gaia.dll**: ruta paralela con cabecera `EIMS` y WS propio; averiguar si el juego la usa para party/matchmaking y qué dirección usa.
3. **Online Suite (blackcloth.os.eidos.com)** para perfil/cargas/inventario: hardcodeado con HTTPS en el exe nativo; requiere redirección DNS + certificado aceptado o parche binario.
4. **TLS**: usar HTTP/WS planos; el WSS del componente probablemente no acepta certificados autofirmados.
5. **Cuerpos de error no-JSON** rompen el parseo del componente (C:2987).
6. **Mensajes TCP sin handler** (GetServerInfo, VoiceData, BuyRuneStones) pueden tumbar Nosgoth.exe.
7. **Origen de `token`/`serverId` del servidor dedicado** y su línea de comandos: no visibles en .NET.
8. Confirmar si el juego hace login con `SteamConnect` (`/user/login/steam`, cadena `"Attempting to login through Steam: %lli"`) o con `EIMSUserLogin` (`/user/login/ltt`); implementar ambos.
