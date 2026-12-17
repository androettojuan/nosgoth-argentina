//! JSON con sangría de un espacio, igual que `JSON.stringify(valor, null, 1)` del servidor en Node.
//! Así los archivos de `datos/` no cambian de forma al pasar de una versión a la otra.

use serde::Serialize;

/// Serializa con sangría de un espacio.
pub fn bonito<T: Serialize + ?Sized>(valor: &T) -> String {
    let mut salida = Vec::new();
    let formato = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut salida, formato);
    // Serializar a memoria solo falla con tipos que no se pueden pasar a JSON (no es el caso de los datos del servidor).
    if valor.serialize(&mut ser).is_err() {
        return "null".to_string();
    }
    String::from_utf8(salida).unwrap_or_else(|_| "null".to_string())
}

/// Escribe un archivo de forma segura: primero a `<archivo>.tmp` y después lo reemplaza de una vez.
/// Si el programa se corta a la mitad, queda el archivo anterior entero.
pub fn escribir_atomico(ruta: &std::path::Path, contenido: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = ruta.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = ruta.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    std::fs::write(&tmp, contenido)?;
    std::fs::rename(&tmp, ruta)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn sangria_de_un_espacio() {
        let v = serde_json::json!({ "a": [1, 2] });
        assert_eq!(bonito(&v), "{\n \"a\": [\n  1,\n  2\n ]\n}");
    }

    #[test]
    fn escritura_atomica() {
        let dir = std::env::temp_dir().join(format!("nosgoth-json-{}", crate::aleatorio::hex(6)));
        let f = dir.join("sub").join("x.json");
        escribir_atomico(&f, b"uno").unwrap();
        escribir_atomico(&f, b"dos").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "dos");
        assert!(!dir.join("sub").join("x.json.tmp").exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
