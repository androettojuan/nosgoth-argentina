//! Cuentas de jugador. Se guardan en `datos/usuarios.json`: el número de cada jugador (`semId`) tiene que ser siempre
//! el mismo, porque su inventario, personajes y billetera se guardan con ese número.
//!
//! Cada cuenta tiene varias "claves" con las que se la encuentra: `steam:<id>`, `eims:<token del lanzador>`,
//! `email:<correo>`. Una cuenta puede tener alias (otro token del mismo jugador, por ejemplo).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub type SemId = u64;
pub type PartyId = u64;

/// Primer número de jugador.
pub const PRIMER_SEM_ID: SemId = 1001;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Usuario {
    #[serde(rename = "semId")]
    pub sem_id: SemId,
    #[serde(rename = "steamId", default)]
    pub steam_id: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub eims: String,
    #[serde(rename = "avatarVer", default)]
    pub avatar_ver: u32,
    #[serde(default)]
    pub claves: Vec<String>,
    /// Grupo actual (no se guarda: los grupos viven mientras el servidor está prendido).
    #[serde(skip)]
    pub party_id: Option<PartyId>,
    #[serde(skip)]
    pub game_data: String,
}

impl Usuario {
    /// Dirección del avatar. La versión va en el nombre para que el juego no use una foto vieja de su caché.
    pub fn url_avatar(&self) -> String {
        format!("http://localhost/avatar/{}-{}.png", self.sem_id, self.avatar_ver)
    }

    /// Dirección relativa del avatar (para la página de perfil y el lanzador).
    pub fn ruta_avatar(&self) -> String {
        format!("/avatar/{}-{}.png", self.sem_id, self.avatar_ver)
    }
}

/// Datos opcionales para una cuenta nueva.
#[derive(Debug, Default, Clone)]
pub struct DatosNuevos {
    pub steam_id: Option<String>,
    pub nickname: Option<String>,
    pub email: Option<String>,
    pub eims: Option<String>,
}

pub struct Usuarios {
    lista: BTreeMap<SemId, Usuario>,
    por_clave: HashMap<String, SemId>,
    proximo: SemId,
    archivo: Option<PathBuf>,
}

impl Usuarios {
    /// Sin archivo (pruebas).
    pub fn en_memoria() -> Usuarios {
        Usuarios { lista: BTreeMap::new(), por_clave: HashMap::new(), proximo: PRIMER_SEM_ID, archivo: None }
    }

    /// Lee `usuarios.json` (si no existe, empieza vacío). Un archivo dañado es un error: no se lo pisa.
    pub fn cargar(archivo: PathBuf) -> Result<Usuarios> {
        let mut u = Usuarios { archivo: Some(archivo.clone()), ..Usuarios::en_memoria() };
        let texto = match std::fs::read_to_string(&archivo) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(u),
            Err(e) => return Err(e).with_context(|| format!("No pude leer {}", archivo.display())),
        };
        let lista: Vec<Usuario> = serde_json::from_str(texto.trim_start_matches('\u{feff}'))
            .with_context(|| format!("{} está dañado", archivo.display()))?;
        for usuario in lista {
            let id = usuario.sem_id;
            // Alias guardados (otros tokens o ids del mismo jugador).
            for clave in &usuario.claves {
                u.por_clave.insert(clave.clone(), id);
            }
            u.proximo = u.proximo.max(id + 1);
            u.lista.insert(id, usuario);
            u.indexar(id, None);
        }
        Ok(u)
    }

    pub fn guardar(&self) -> Result<()> {
        let Some(archivo) = &self.archivo else { return Ok(()) };
        let lista: Vec<&Usuario> = self.lista.values().collect();
        comun::json::escribir_atomico(archivo, comun::json::bonito(&lista).as_bytes())
            .with_context(|| format!("No pude guardar {}", archivo.display()))
    }

    pub fn get(&self, id: SemId) -> Option<&Usuario> {
        self.lista.get(&id)
    }

    pub fn get_mut(&mut self, id: SemId) -> Option<&mut Usuario> {
        self.lista.get_mut(&id)
    }

    pub fn todos(&self) -> impl Iterator<Item = &Usuario> {
        self.lista.values()
    }

    /// Número de jugador de una clave (`steam:...`, `eims:...`).
    pub fn por_clave(&self, clave: &str) -> Option<SemId> {
        self.por_clave.get(clave).copied()
    }

    /// Registra las claves de la cuenta (la pedida, `steam:` y `eims:`). Devuelve `true` si agregó alguna.
    fn indexar(&mut self, id: SemId, clave: Option<&str>) -> bool {
        let Some(u) = self.lista.get_mut(&id) else { return false };
        let mut cambio = false;
        let candidatas = [
            clave.map(str::to_string),
            (!u.steam_id.is_empty()).then(|| format!("steam:{}", u.steam_id)),
            (!u.eims.is_empty()).then(|| format!("eims:{}", u.eims)),
        ];
        for k in candidatas.into_iter().flatten() {
            self.por_clave.insert(k.clone(), id);
            if !u.claves.contains(&k) {
                u.claves.push(k);
                cambio = true;
            }
        }
        cambio
    }

    /// Busca la cuenta de `clave` o la crea. Devuelve el número de jugador y si la creó.
    /// Guarda el archivo si hubo cambios (cuenta nueva o clave nueva).
    pub fn obtener_o_crear(&mut self, clave: &str, datos: DatosNuevos) -> Result<(SemId, bool)> {
        let (id, nuevo) = match self.por_clave(clave) {
            Some(id) => (id, false),
            None => {
                let id = self.proximo;
                self.proximo += 1;
                let usuario = Usuario {
                    sem_id: id,
                    steam_id: datos.steam_id.unwrap_or_else(|| (76_561_190_000_000_000u64 + id).to_string()),
                    nickname: datos.nickname.unwrap_or_else(|| format!("Jugador{id}")),
                    email: datos.email.unwrap_or_else(|| format!("jugador{id}@revival.local")),
                    eims: datos.eims.unwrap_or_else(|| format!("eims-{id}")),
                    avatar_ver: 0,
                    claves: Vec::new(),
                    party_id: None,
                    game_data: String::new(),
                };
                self.lista.insert(id, usuario);
                (id, true)
            }
        };
        let cambio = self.indexar(id, Some(clave));
        if nuevo || cambio {
            self.guardar()?;
        }
        Ok((id, nuevo))
    }
}

/// Nombre válido para el juego: de 3 a 20 letras o números, sin espacios (se permiten `_ - .`).
/// El nombre viaja dentro de la URL del mapa (`?Name=...`): un espacio o un signo raro la rompe.
pub fn nombre_valido(nombre: &str) -> bool {
    let n = nombre.chars().count();
    (3..=20).contains(&n) && nombre.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn crea_y_encuentra_por_cualquier_clave() {
        let mut u = Usuarios::en_memoria();
        let (id, nuevo) = u.obtener_o_crear("eims:abc", DatosNuevos { eims: Some("abc".into()), ..Default::default() }).unwrap();
        assert!(nuevo);
        assert_eq!(id, PRIMER_SEM_ID);
        let usuario = u.get(id).unwrap();
        assert_eq!(usuario.nickname, "Jugador1001");
        assert_eq!(usuario.steam_id, "76561190000001001");
        assert_eq!(u.por_clave("steam:76561190000001001"), Some(id));
        let (otra, nuevo) = u.obtener_o_crear("eims:abc", DatosNuevos::default()).unwrap();
        assert_eq!((otra, nuevo), (id, false));
        let (segunda, _) = u.obtener_o_crear("steam:999", DatosNuevos { steam_id: Some("999".into()), ..Default::default() }).unwrap();
        assert_eq!(segunda, PRIMER_SEM_ID + 1);
    }

    #[test]
    fn lee_el_formato_de_node_con_alias() {
        let dir = std::env::temp_dir().join(format!("nosgoth-usu-{}", comun::aleatorio::hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let archivo = dir.join("usuarios.json");
        std::fs::write(
            &archivo,
            r#"[{"semId":1001,"steamId":"76561190000001001","nickname":"Juan","email":"j@x","eims":"tok1","avatarVer":1,
                 "claves":["eims:tok1","steam:76561190000001001","eims:tok2"]},
                {"semId":1003,"steamId":"76561190000001003","nickname":"Otro","email":"o@x","eims":"tok3"}]"#,
        )
        .unwrap();
        let mut u = Usuarios::cargar(archivo.clone()).unwrap();
        assert_eq!(u.por_clave("eims:tok2"), Some(1001));
        assert_eq!(u.por_clave("eims:tok3"), Some(1003));
        let (id, nuevo) = u.obtener_o_crear("eims:nuevo", DatosNuevos::default()).unwrap();
        assert_eq!((id, nuevo), (1004, true));
        let releido = Usuarios::cargar(archivo).unwrap();
        assert_eq!(releido.get(1001).unwrap().avatar_ver, 1);
        assert_eq!(releido.get(1004).unwrap().nickname, "Jugador1004");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn valida_nombres() {
        assert!(nombre_valido("Juan"));
        assert!(nombre_valido("Ñandú_99"));
        assert!(nombre_valido("a.b-c"));
        assert!(!nombre_valido("ab"));
        assert!(!nombre_valido("con espacio"));
        assert!(!nombre_valido("x?y=z"));
        assert!(!nombre_valido(&"a".repeat(21)));
    }
}
