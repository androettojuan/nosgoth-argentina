//! Paquete para los amigos: el lanzador con la IP del servidor ya cargada (no tienen que escribir nada).

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

/// Nombre del ejecutable del lanzador.
pub const LANZADOR: &str = "NosgothArgentina.exe";

/// Busca el lanzador al lado de este programa (o en `bin/` del repositorio).
pub fn buscar_lanzador(repo: Option<&Path>) -> Option<PathBuf> {
    let mut candidatas = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        candidatas.push(dir.join(LANZADOR));
    }
    if let Some(r) = repo {
        candidatas.push(r.join("bin").join(LANZADOR));
    }
    candidatas.into_iter().find(|c| c.is_file())
}

fn leeme(ip: &str) -> String {
    format!(
        "NOSGOTH - SERVIDOR PRIVADO\r\n\r\n\
         1. Tené Nosgoth instalado en Steam y Steam abierto.\r\n\
         2. Descomprimí esta carpeta donde quieras y abrí {LANZADOR}. Tocá \"Jugar\".\r\n\
         \x20  La primera vez parchea el juego (guarda copia .original) y te deja un acceso\r\n\
         \x20  directo \"Nosgoth privado\" en el escritorio para las próximas veces.\r\n\
         3. Si dice que el servidor no responde: avisale a quien aloja que abra su\r\n\
         \x20  servidor. Si su IP cambió, te tiene que pasar este zip de nuevo.\r\n\r\n\
         Servidor: {ip}\r\n"
    )
}

/// Arma `destino` (zip) con el lanzador, `servidor.txt` (las IPs, una por línea) y un LEEME.
pub fn armar(destino: &Path, lanzador: &Path, ips: &[String]) -> Result<()> {
    let ip = ips.first().map(String::as_str).unwrap_or("");
    let tmp = destino.with_extension("zip.tmp");
    let archivo = std::fs::File::create(&tmp).with_context(|| format!("No pude crear {}", tmp.display()))?;
    let mut zip = zip::ZipWriter::new(archivo);
    let opciones = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file(LANZADOR, opciones)?;
    zip.write_all(&std::fs::read(lanzador).with_context(|| format!("No pude leer {}", lanzador.display()))?)?;
    let mut unicas: Vec<&str> = Vec::new();
    for i in ips.iter().map(String::as_str).filter(|i| !i.is_empty()) {
        if !unicas.contains(&i) {
            unicas.push(i);
        }
    }
    zip.start_file("servidor.txt", opciones)?;
    zip.write_all(unicas.join("\r\n").as_bytes())?;
    zip.start_file("LEEME.txt", opciones)?;
    zip.write_all(leeme(ip).as_bytes())?;
    zip.finish()?;
    std::fs::rename(&tmp, destino).with_context(|| format!("No pude reemplazar {} (¿está abierto?)", destino.display()))?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn arma_el_zip() {
        let dir = std::env::temp_dir().join(format!("nosgoth-zip-{}", comun::aleatorio::hex(6)));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("falso.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        let destino = dir.join("Nosgoth-para-amigos.zip");
        armar(&destino, &exe, &["190.1.2.3".into(), "192.168.1.100".into(), "190.1.2.3".into()]).unwrap();
        let mut z = zip::ZipArchive::new(std::fs::File::open(&destino).unwrap()).unwrap();
        let mut nombres: Vec<String> = (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect();
        nombres.sort();
        assert_eq!(nombres, vec!["LEEME.txt", LANZADOR, "servidor.txt"]);
        let mut t = String::new();
        std::io::Read::read_to_string(&mut z.by_name("servidor.txt").unwrap(), &mut t).unwrap();
        assert_eq!(t, "190.1.2.3\r\n192.168.1.100");
        std::fs::remove_dir_all(dir).ok();
    }
}
