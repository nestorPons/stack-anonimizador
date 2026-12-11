//! Restauración de seudónimos en respuestas (texto, JSON y streaming).

use std::sync::Arc;

use serde_json::Value;
use zeroize::Zeroizing;

use crate::session::Sesion;

type Pares = Arc<Vec<(String, Zeroizing<String>)>>;

/// Restaura todos los seudónimos conocidos de la sesión en un texto.
pub fn restaurar_texto(texto: &str, sesion: &Sesion) -> String {
    let mut pares: Vec<(&str, &str)> = sesion.pares().collect();
    // Los seudónimos más largos primero (por seguridad ante prefijos).
    pares.sort_by_key(|(seudonimo, _)| std::cmp::Reverse(seudonimo.len()));
    aplicar(&pares, texto)
}

/// Recorre el JSON y restaura los seudónimos de todos los valores de cadena.
/// Las claves no se tocan.
pub fn restaurar_json(value: &mut Value, sesion: &Sesion) {
    let pares: Vec<(&str, &str)> = sesion.pares().collect();
    restaurar_json_con(value, &pares);
}

/// Restaura un cuerpo de respuesta completo: JSON si se puede parsear,
/// texto si es UTF-8, y sin tocar si es binario.
pub fn restaurar_cuerpo(bytes: &[u8], sesion: &Sesion) -> Vec<u8> {
    if let Ok(mut value) = serde_json::from_slice::<Value>(bytes) {
        restaurar_json(&mut value, sesion);
        return serde_json::to_vec(&value).unwrap_or_else(|_| bytes.to_vec());
    }
    match std::str::from_utf8(bytes) {
        Ok(texto) => restaurar_texto(texto, sesion).into_bytes(),
        Err(_) => bytes.to_vec(),
    }
}

/// Restaura un cuerpo de respuesta completo usando una instantánea.
pub fn restaurar_cuerpo_con(bytes: &[u8], restaurador: &Restaurador) -> Vec<u8> {
    if let Ok(mut value) = serde_json::from_slice::<Value>(bytes) {
        restaurador.json(&mut value);
        return serde_json::to_vec(&value).unwrap_or_else(|_| bytes.to_vec());
    }
    match std::str::from_utf8(bytes) {
        Ok(texto) => restaurador.texto(texto).into_bytes(),
        Err(_) => bytes.to_vec(),
    }
}

fn aplicar(pares: &[(&str, &str)], texto: &str) -> String {
    let mut salida = texto.to_string();
    for (seudonimo, real) in pares {
        if salida.contains(seudonimo) {
            salida = salida.replace(seudonimo, real);
        }
    }
    salida
}

fn restaurar_json_con(value: &mut Value, pares: &[(&str, &str)]) {
    match value {
        Value::String(s) => {
            if !s.is_empty() {
                *s = aplicar(pares, s);
            }
        }
        Value::Array(items) => {
            for item in items {
                restaurar_json_con(item, pares);
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                restaurar_json_con(v, pares);
            }
        }
        _ => {}
    }
}

/// Instantánea inmutable de los pares de una sesión para usarla en una tarea
/// de streaming (la sesión no se mantiene bloqueada).
#[derive(Clone, Debug)]
pub struct Restaurador {
    pares: Pares,
}

impl Restaurador {
    pub fn desde_sesion(sesion: &Sesion) -> Self {
        let mut pares: Vec<(String, Zeroizing<String>)> = sesion
            .pares()
            .map(|(seudonimo, real)| (seudonimo.to_string(), Zeroizing::new(real.to_string())))
            .collect();
        pares.sort_by_key(|(seudonimo, _)| std::cmp::Reverse(seudonimo.len()));
        Self {
            pares: Arc::new(pares),
        }
    }

    /// Restaura un texto completo (sin streaming).
    pub fn texto(&self, texto: &str) -> String {
        let pares: Vec<(&str, &str)> = self
            .pares
            .iter()
            .map(|(p, r)| (p.as_str(), r.as_str()))
            .collect();
        aplicar(&pares, texto)
    }

    /// Restaura todos los valores de cadena de un JSON.
    pub fn json(&self, value: &mut Value) {
        let pares: Vec<(&str, &str)> = self
            .pares
            .iter()
            .map(|(p, r)| (p.as_str(), r.as_str()))
            .collect();
        restaurar_json_con(value, &pares);
    }

    /// Crea un buffer de restauración para un bloque de texto en streaming.
    pub fn buffer(&self) -> BufferTexto {
        BufferTexto {
            restaurador: self.clone(),
            pendiente: String::new(),
        }
    }

    #[cfg(test)]
    pub fn de_pares(pares: Vec<(String, String)>) -> Self {
        let mut pares: Vec<(String, Zeroizing<String>)> = pares
            .into_iter()
            .map(|(p, r)| (p, Zeroizing::new(r)))
            .collect();
        pares.sort_by_key(|(seudonimo, _)| std::cmp::Reverse(seudonimo.len()));
        Self {
            pares: Arc::new(pares),
        }
    }
}

/// Restaurador incremental: retiene el final del texto si puede ser el
/// principio de un seudónimo y lo libera cuando ya no puede serlo.
#[derive(Debug)]
pub struct BufferTexto {
    restaurador: Restaurador,
    pendiente: String,
}

impl BufferTexto {
    pub fn empujar(&mut self, chunk: &str) -> String {
        if chunk.is_empty() {
            return String::new();
        }
        if self.restaurador.pares.is_empty() {
            return chunk.to_string();
        }

        let mut texto = std::mem::take(&mut self.pendiente);
        texto.push_str(chunk);

        let mut salida = String::with_capacity(texto.len());
        let mut i = 0usize;
        while i < texto.len() {
            let resto = &texto[i..];
            let completo = self
                .restaurador
                .pares
                .iter()
                .filter(|(p, _)| resto.starts_with(p.as_str()))
                .max_by_key(|(p, _)| p.len());
            let esperando = self
                .restaurador
                .pares
                .iter()
                .any(|(p, _)| p.len() > resto.len() && p.starts_with(resto));

            if let Some((seudonimo, real)) = completo {
                if esperando {
                    break;
                }
                salida.push_str(real);
                i += seudonimo.len();
            } else if esperando {
                break;
            } else {
                let ch = resto.chars().next().expect("resto no vacío");
                salida.push(ch);
                i += ch.len_utf8();
            }
        }

        self.pendiente = texto[i..].to_string();
        salida
    }

    /// Vacía el buffer al terminar el bloque o la respuesta.
    pub fn flush(&mut self) -> String {
        let pendiente = std::mem::take(&mut self.pendiente);
        self.restaurador.texto(&pendiente)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::Kind;
    use std::time::Duration;

    #[test]
    fn restaura_texto() {
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let p = sesion.seudonimo_para(Kind::Email, "maria@example.com");
        let texto = format!("Escribe a {p}, por favor.");
        assert_eq!(
            restaurar_texto(&texto, &sesion),
            "Escribe a maria@example.com, por favor."
        );
    }

    #[test]
    fn restaura_json_anidado_sin_tocar_claves() {
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let p = sesion.seudonimo_para(Kind::Iban, "ES91 2100 0418 4502 0005 1332");
        let mut value = serde_json::json!({
            "content": [{"type": "text", "text": format!("IBAN {p}")}],
            "tool_use": {"input": {"iban": p.clone(), "nota": format!("usa {p}")}}
        });
        restaurar_json(&mut value, &sesion);
        assert_eq!(
            value["content"][0]["text"],
            "IBAN ES91 2100 0418 4502 0005 1332"
        );
        assert_eq!(
            value["tool_use"]["input"]["iban"],
            "ES91 2100 0418 4502 0005 1332"
        );
        assert_eq!(
            value["tool_use"]["input"]["nota"],
            "usa ES91 2100 0418 4502 0005 1332"
        );
    }

    #[test]
    fn restaura_cuerpo_no_json() {
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let p = sesion.seudonimo_para(Kind::Telefono, "+34 600 123 456");
        let cuerpo = format!("contacto: {p}");
        assert_eq!(
            String::from_utf8(restaurar_cuerpo(cuerpo.as_bytes(), &sesion)).unwrap(),
            "contacto: +34 600 123 456"
        );
    }

    #[test]
    fn buffer_sin_seudonimo_es_transparente() {
        let r = Restaurador::de_pares(vec![("<<EMAIL_1>>".into(), "a@b.es".into())]);
        let mut buffer = r.buffer();
        assert_eq!(buffer.empujar("hola "), "hola ");
        assert_eq!(buffer.empujar("mundo"), "mundo");
        assert_eq!(buffer.flush(), "");
    }

    #[test]
    fn buffer_retiene_prefijos() {
        let r = Restaurador::de_pares(vec![("<<EMAIL_1>>".into(), "a@b.es".into())]);
        let mut buffer = r.buffer();
        assert_eq!(buffer.empujar("hola <<EMA"), "hola ");
        assert_eq!(buffer.empujar("IL_1>> fin"), "a@b.es fin");
        assert_eq!(buffer.flush(), "");
    }

    #[test]
    fn buffer_con_seudonimos_realistas() {
        let r = Restaurador::de_pares(vec![
            ("Marta Ruiz".into(), "María López".into()),
            (
                "Marta Ruiz de la Vega".into(),
                "María López de la Vega".into(),
            ),
        ]);
        let mut buffer = r.buffer();
        assert_eq!(buffer.empujar("Hola Marta Ru"), "Hola ");
        assert_eq!(buffer.empujar("iz de la Vega."), "María López de la Vega.");
        assert_eq!(buffer.flush(), "");
    }

    #[test]
    fn propiedad_particion_en_todas_las_posiciones() {
        let r = Restaurador::de_pares(vec![
            ("<<EMAIL_1>>".into(), "maria@example.com".into()),
            ("<<IBAN_1>>".into(), "ES91 2100 0418 4502 0005 1332".into()),
            ("Marta Ruiz".into(), "María López".into()),
        ]);
        let texto = "Hola <<EMAIL_1>>, tu IBAN es <<IBAN_1>>. Att: Marta Ruiz.";
        let esperado =
            "Hola maria@example.com, tu IBAN es ES91 2100 0418 4502 0005 1332. Att: María López.";

        for corte in 0..=texto.len() {
            if !texto.is_char_boundary(corte) {
                continue;
            }
            let mut buffer = r.buffer();
            let mut salida = String::new();
            salida.push_str(&buffer.empujar(&texto[..corte]));
            salida.push_str(&buffer.empujar(&texto[corte..]));
            salida.push_str(&buffer.flush());
            assert_eq!(salida, esperado, "corte en {corte}");
        }
    }

    #[test]
    fn propiedad_particion_caracter_a_caracter() {
        let r = Restaurador::de_pares(vec![
            ("<<EMAIL_1>>".into(), "maria@example.com".into()),
            ("Marta Ruiz".into(), "María López".into()),
        ]);
        let texto = "Hola <<EMAIL_1>> y Marta Ruiz.";
        let esperado = "Hola maria@example.com y María López.";
        let mut buffer = r.buffer();
        let mut salida = String::new();
        for ch in texto.chars() {
            let mut buf = [0u8; 4];
            salida.push_str(&buffer.empujar(ch.encode_utf8(&mut buf)));
        }
        salida.push_str(&buffer.flush());
        assert_eq!(salida, esperado);
    }
}
