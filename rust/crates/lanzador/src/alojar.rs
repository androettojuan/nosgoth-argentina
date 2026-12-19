//! Alojar el servidor desde el lanzador: el mismo arranque que `nosgoth-servidor` (router, IP, firewall, paquete
//! para los amigos, emulador y servidor de partidas), corriendo en un hilo propio hasta que se pide apagarlo.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use servidor::anfitrion::{self, Nivel, Opciones, Rutas};

use crate::ajustes::{self, Ajustes};

/// Lo que va pasando con el servidor.
#[derive(Debug, Clone)]
pub enum Evento {
    Paso(Nivel, String),
    Prendido { ip: String, es_la_de_la_casa: bool, paquete: Option<PathBuf>, falta_firewall: bool },
    Conectados(Vec<String>),
    /// Renglones nuevos del registro de uno de los dos programas.
    Registro(Fuente, Vec<String>),
    Fallo(String),
    Apagado,
}

/// De dónde sale cada renglón del registro.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fuente {
    /// Cuentas, tienda, grupos y matchmaking.
    Emulador,
    /// El servidor de partidas del juego.
    Partidas,
}

/// Lee lo que se va agregando a un archivo de texto.
struct Seguidor {
    ruta: PathBuf,
    leido: u64,
    resto: String,
}

impl Seguidor {
    fn nuevo(ruta: &Path) -> Seguidor {
        Seguidor { ruta: ruta.to_path_buf(), leido: 0, resto: String::new() }
    }

    /// Renglones completos nuevos desde la última vez.
    fn nuevos(&mut self) -> Vec<String> {
        let Ok(mut f) = std::fs::File::open(&self.ruta) else { return Vec::new() };
        let largo = f.metadata().map(|m| m.len()).unwrap_or(0);
        if largo < self.leido {
            // El archivo se empezó de nuevo.
            self.leido = 0;
            self.resto.clear();
        }
        let mut bytes = Vec::new();
        if f.seek(SeekFrom::Start(self.leido)).is_err() || f.read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        self.leido += bytes.len() as u64;
        self.resto.push_str(&String::from_utf8_lossy(&bytes));
        let Some(fin) = self.resto.rfind('\n') else { return Vec::new() };
        let completos: String = self.resto.drain(..=fin).collect();
        completos.lines().map(|l| l.trim_end().to_string()).filter(|l| !l.is_empty()).collect()
    }
}

/// Un evento del registro del emulador (JSON) en una línea legible: "hh:mm:ss  resumen", con la hora local.
fn renglon_emulador(linea: &str) -> String {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(linea) else { return linea.to_string() };
    let hora = v
        .get("t")
        .and_then(|t| t.as_str())
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
        .unwrap_or_default();
    let resumen = v.get("resumen").and_then(|r| r.as_str()).unwrap_or(linea);
    format!("{hora}  {resumen}")
}

/// Carpeta con los datos del servidor (cuentas, inventarios, registros): la del repositorio o la de al lado del
/// programa si ya existe; si no, una propia en la carpeta del lanzador.
fn carpeta_datos() -> PathBuf {
    let r = servidor::config::raiz_por_defecto();
    if r.join("datos").is_dir() { r } else { ajustes::carpeta().join("servidor") }
}

fn opciones(a: &Ajustes) -> Opciones {
    let o = &a.alojar;
    Opciones {
        ip: Some(o.ip.trim().to_string()).filter(|i| !i.is_empty()),
        puerto: (o.puerto != 0).then_some(o.puerto),
        juego: a.carpeta_manual(),
        sin_router: !o.abrir_router,
        sin_publicar: !o.publicar_ip,
        sin_dedicado: !o.servidor_partidas,
    }
}

/// Crea las reglas del firewall: se vuelve a abrir este mismo programa como administrador (Windows pide permiso)
/// con `--firewall`. Devuelve si quedaron creadas.
pub fn crear_firewall(puerto: u16) -> bool {
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        use std::os::windows::process::CommandExt;
        let orden = format!(
            "Start-Process -FilePath '{}' -ArgumentList '--firewall','{puerto}' -Verb RunAs -Wait -WindowStyle Hidden",
            exe.display().to_string().replace('\'', "''")
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &orden])
            .creation_flags(0x0800_0000)
            .status();
    }
    servidor::anfitrion::sistema::reglas_firewall_creadas()
}

/// Lo que hace `--firewall` (ya como administrador).
pub fn firewall_como_administrador(puerto: u16) {
    let puertos = servidor::anfitrion::upnp::puertos_nosgoth(puerto);
    servidor::anfitrion::sistema::asegurar_firewall(&puertos);
}

/// Prende el servidor y lo deja andando hasta que llegue algo por `parar` (o se corte ese canal).
/// Mientras tanto avisa cada pocos segundos quiénes están conectados. Bloquea el hilo que la llama.
pub fn correr(a: &Ajustes, parar: Receiver<()>, enviar: Arc<dyn Fn(Evento) + Send + Sync>) {
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => return enviar(Evento::Fallo(format!("No pude iniciar el servidor: {e}"))),
    };
    let op = opciones(a);
    runtime.block_on(async move {
        let informe: anfitrion::Informe = {
            let enviar = enviar.clone();
            Arc::new(move |nivel, texto| enviar(Evento::Paso(nivel, texto)))
        };
        let alojamiento = match anfitrion::levantar(op, Rutas::desde(carpeta_datos()), false, informe).await {
            Ok(al) => al,
            Err(e) => return enviar(Evento::Fallo(format!("{e:#}"))),
        };
        enviar(Evento::Prendido {
            ip: alojamiento.ip.clone(),
            es_la_de_la_casa: alojamiento.es_la_de_la_casa,
            paquete: alojamiento.paquete.clone(),
            falta_firewall: alojamiento.falta_firewall,
        });
        let mut emulador = alojamiento.registro().map(|r| Seguidor::nuevo(&r));
        let mut partidas =
            alojamiento.con_servidor_de_partidas().then(servidor::anfitrion::dedicado::archivo_log).flatten().map(|r| Seguidor::nuevo(&r));
        let mut ultimos = None;
        loop {
            if let Some(s) = &mut emulador {
                let nuevos: Vec<String> = s.nuevos().iter().map(|l| renglon_emulador(l)).collect();
                if !nuevos.is_empty() {
                    enviar(Evento::Registro(Fuente::Emulador, nuevos));
                }
            }
            if let Some(s) = &mut partidas {
                let nuevos = s.nuevos();
                if !nuevos.is_empty() {
                    enviar(Evento::Registro(Fuente::Partidas, nuevos));
                }
            }
            match parar.try_recv() {
                Ok(()) | Err(TryRecvError::Disconnected) => break,
                Err(TryRecvError::Empty) => {}
            }
            let ahora = alojamiento.conectados();
            if ultimos.as_ref() != Some(&ahora) {
                enviar(Evento::Conectados(ahora.clone()));
                ultimos = Some(ahora);
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        alojamiento.apagar().await;
        enviar(Evento::Apagado);
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_seguidor_lee_solo_renglones_completos_y_nuevos() {
        let dir = std::env::temp_dir().join(format!("nosgoth-seguidor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ruta = dir.join("registro.log");
        std::fs::write(&ruta, "uno\ndos\ntr").unwrap();
        let mut s = Seguidor::nuevo(&ruta);
        assert_eq!(s.nuevos(), vec!["uno", "dos"]);
        std::fs::write(&ruta, "uno\ndos\ntres\ncuatro\n").unwrap();
        assert_eq!(s.nuevos(), vec!["tres", "cuatro"]);
        assert!(s.nuevos().is_empty());
        // Si el archivo vuelve a empezar, se lee desde el principio.
        std::fs::write(&ruta, "nuevo\n").unwrap();
        assert_eq!(s.nuevos(), vec!["nuevo"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn renglon_del_emulador_legible() {
        let r = renglon_emulador(r#"{"t":"2026-12-18T00:33:36.000Z","resumen":"POST /matchmaking -> 200"}"#);
        assert!(r.ends_with("  POST /matchmaking -> 200"), "{r}");
        assert_eq!(renglon_emulador("no es json"), "no es json");
    }
}
