//! Aplicación de la política de anonimización sobre un texto.

use crate::config::{Accion, Config, ModoSeudonimo};
use crate::detect::{detect_all, Detectores, Kind};
use crate::session::Sesion;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnonError {
    Bloqueado(Kind),
    /// Una capa de detección no pudo analizar el texto (fallo cerrado).
    Deteccion(String),
}

impl AnonError {
    pub fn tipo(&self) -> Option<&'static str> {
        match self {
            AnonError::Bloqueado(kind) => Some(kind.code()),
            AnonError::Deteccion(_) => None,
        }
    }
}

impl std::fmt::Display for AnonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AnonError::Bloqueado(kind) => {
                write!(
                    f,
                    "contenido bloqueado por política (tipo: {})",
                    kind.code()
                )
            }
            AnonError::Deteccion(msg) => write!(f, "no se pudo analizar el contenido: {msg}"),
        }
    }
}

/// Sustituye los datos sensibles del texto según la política configurada.
///
/// Nunca incluye el valor detectado en el error (solo el tipo).
pub fn anonimizar(
    text: &str,
    cfg: &Config,
    detectores: &Detectores,
    sesion: &mut Sesion,
) -> Result<String, AnonError> {
    let spans = detect_all(text, cfg, detectores).map_err(|e| AnonError::Deteccion(e.0))?;
    if spans.is_empty() {
        return Ok(text.to_string());
    }

    let mut salida = String::with_capacity(text.len());
    let mut cursor = 0;
    for span in spans {
        salida.push_str(&text[cursor..span.start]);
        let valor = &text[span.start..span.end];
        match cfg.tipos.accion(span.kind) {
            Accion::Pasar => salida.push_str(valor),
            Accion::Bloquear => return Err(AnonError::Bloqueado(span.kind)),
            Accion::Seudonimo => {
                salida.push_str(&sesion.seudonimo_para(span.kind, valor));
            }
        }
        cursor = span.end;
    }
    salida.push_str(&text[cursor..]);
    Ok(salida)
}

const NOMBRES_MASCULINOS: &[&str] = &[
    "antonio",
    "jose",
    "juan",
    "manuel",
    "francisco",
    "david",
    "pedro",
    "javier",
    "daniel",
    "carlos",
    "miguel",
    "alejandro",
    "pablo",
    "sergio",
    "andres",
    "alberto",
    "luis",
    "alvaro",
    "adrian",
    "diego",
];
const NOMBRES_FEMENINOS: &[&str] = &[
    "maria", "carmen", "ana", "isabel", "laura", "marta", "cristina", "elena", "lucia", "paula",
    "sara", "silvia", "patricia", "beatriz", "rosa", "irene", "natalia", "clara", "sofia",
    "noelia",
];
const APELLIDOS: &[&str] = &[
    "garcia",
    "fernandez",
    "gonzalez",
    "rodriguez",
    "lopez",
    "martinez",
    "sanchez",
    "perez",
    "gomez",
    "martin",
    "jimenez",
    "ruiz",
    "hernandez",
    "diaz",
    "moreno",
    "munoz",
    "alvarez",
    "romero",
    "alonso",
    "gutierrez",
    "navarro",
    "torres",
    "dominguez",
    "vazquez",
    "ramos",
    "gil",
    "ramirez",
    "serrano",
    "blanco",
    "molina",
];
const CONSONANTES: &[u8] = b"BCDFGHJKLMNPRSTVWXYZ";
const LETRAS_DNI: &[u8] = b"TRWAGMYFPDXBNJZSQVHLCKE";

/// Genera el seudónimo de un valor. En modo realista produce valores falsos
/// con el mismo formato; en modo etiqueta, `<<TIPO_N>>`.
pub fn generar(kind: Kind, modo: ModoSeudonimo, n: u32, raw: &str) -> String {
    match modo {
        ModoSeudonimo::Etiqueta => format!("<<{}_{}>>", kind.code(), n),
        ModoSeudonimo::Realista => generar_realista(kind, n, raw),
    }
}

fn generar_realista(kind: Kind, n: u32, raw: &str) -> String {
    match kind {
        Kind::PersonaNombre | Kind::Autonomo => nombre_falso(n, raw),
        Kind::Email => email_falso(n, raw),
        Kind::Telefono => format!("+34 555 {:03} {:03}", (n / 1000) % 1000, n % 1000),
        Kind::Direccion => format!("Calle Ficticia {n}, 28080 Madrid"),
        Kind::Cp => "28080".to_string(),
        Kind::Nif => nif_falso(n, raw),
        Kind::Nie => nie_falso(n),
        Kind::Iban => iban_falso(n),
        Kind::Tarjeta => tarjeta_falsa(n),
        Kind::Ss => ss_falso(n),
        Kind::Matricula => matricula_falsa(n),
        Kind::ClienteFinal => format!("Cliente Ficticio {n}"),
        Kind::Secreto => format!("<<SECRETO_{n}>>"),
    }
}

fn nombre_falso(n: u32, raw: &str) -> String {
    let masculino = inferir_genero(raw).unwrap_or(n.is_multiple_of(2));
    let lista = if masculino {
        NOMBRES_MASCULINOS
    } else {
        NOMBRES_FEMENINOS
    };
    let idx = n as usize;
    let nombre = lista[idx % lista.len()];
    let apellido1 = APELLIDOS[(idx / lista.len() + 7) % APELLIDOS.len()];
    let apellido2 = APELLIDOS[(idx * 3 / lista.len() + 13) % APELLIDOS.len()];
    format!(
        "{} {} {}",
        capitalizar(nombre),
        capitalizar(apellido1),
        capitalizar(apellido2)
    )
}

fn inferir_genero(raw: &str) -> Option<bool> {
    let primero = raw.split_whitespace().next()?;
    let normalizado = crate::detect::diccionarios::normalizar(primero);
    if NOMBRES_MASCULINOS.contains(&normalizado.as_str()) {
        Some(true)
    } else if NOMBRES_FEMENINOS.contains(&normalizado.as_str()) {
        Some(false)
    } else {
        None
    }
}

fn capitalizar(palabra: &str) -> String {
    let mut chars = palabra.chars();
    match chars.next() {
        Some(primero) => {
            let mut salida = primero.to_uppercase().to_string();
            salida.push_str(chars.as_str());
            salida
        }
        None => String::new(),
    }
}

fn email_falso(n: u32, raw: &str) -> String {
    let local = raw.split('@').next().unwrap_or("");
    if crate::detect::email::es_generico(&local.to_ascii_lowercase()) {
        format!("info{n}@ejemplo.invalid")
    } else {
        format!("persona{n}@ejemplo.invalid")
    }
}

fn nif_falso(n: u32, raw: &str) -> String {
    if raw.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return cif_falso(n);
    }
    let numero = 10_000_000 + (n % 90_000_000);
    let letra = LETRAS_DNI[(numero % 23) as usize] as char;
    format!("{numero:08}{letra}")
}

fn cif_falso(n: u32) -> String {
    let digitos = format!("{:07}", (n as u64 * 7919) % 10_000_000);
    let control = control_cif(&digitos);
    format!("B{digitos}{control}")
}

fn control_cif(digitos: &str) -> char {
    let mut suma = 0u32;
    for (i, ch) in digitos.bytes().enumerate() {
        let d = (ch as char).to_digit(10).unwrap_or(0);
        if i % 2 == 0 {
            let doble = d * 2;
            suma += doble / 10 + doble % 10;
        } else {
            suma += d;
        }
    }
    let control = (10 - (suma % 10)) % 10;
    (b'0' + control as u8) as char
}

fn nie_falso(n: u32) -> String {
    let prefijos = [('X', 0u32), ('Y', 1), ('Z', 2)];
    let (letra_inicial, valor) = prefijos[(n % 3) as usize];
    let numero7 = 1_000_000 + (n % 9_000_000);
    let completo = valor * 10_000_000 + numero7;
    let letra = LETRAS_DNI[(completo % 23) as usize] as char;
    format!("{letra_inicial}{numero7:07}{letra}")
}

fn iban_falso(n: u32) -> String {
    let banco = 1000 + (n as u64 * 37) % 9000;
    let oficina = 1000 + (n as u64 * 53) % 9000;
    let dc = (n as u64 * 17) % 100;
    let cuenta = (n as u64 * 7919) % 10_000_000_000;
    let bban = format!("{banco:04}{oficina:04}{dc:02}{cuenta:010}");
    let resto = mod97(&format!("{bban}ES00"));
    let control = 98 - resto;
    format!("ES{control:02}{bban}")
}

fn mod97(cadena: &str) -> u32 {
    let mut resto = 0u32;
    for ch in cadena.chars() {
        if let Some(d) = ch.to_digit(10) {
            resto = (resto * 10 + d) % 97;
        } else if ch.is_ascii_uppercase() {
            let valor = ch as u32 - 'A' as u32 + 10;
            resto = (resto * 100 + valor) % 97;
        }
    }
    resto
}

fn tarjeta_falsa(n: u32) -> String {
    let base = format!("4{:014}", (n as u64 * 7919) % 100_000_000_000_000);
    for d in 0..=9u8 {
        let candidata = format!("{base}{d}");
        if crate::detect::tarjeta::tarjeta_valida(&candidata) {
            return candidata;
        }
    }
    base
}

fn ss_falso(n: u32) -> String {
    let base = format!("28{:08}", n % 100_000_000);
    let control = base.parse::<u64>().unwrap_or(0) % 97;
    format!("{base}{control:02}")
}

fn matricula_falsa(n: u32) -> String {
    let idx = n as usize;
    let letras: String = [idx, idx / 23, idx / 529]
        .iter()
        .map(|i| CONSONANTES[i % CONSONANTES.len()] as char)
        .collect();
    format!("{:04} {letras}", n % 10_000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn cfg() -> Config {
        Config::default()
    }

    #[test]
    fn sustituye_email_e_iban() {
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let out = anonimizar(
            "Email maria@example.com, IBAN ES91 2100 0418 4502 0005 1332",
            &cfg(),
            &Detectores::vacio(),
            &mut sesion,
        )
        .unwrap();
        assert!(!out.contains("maria@example.com"));
        assert!(!out.contains("ES91 2100"));
        assert!(out.contains("<<EMAIL_1>>"));
        assert!(out.contains("<<IBAN_1>>"));
    }

    #[test]
    fn secreto_bloquea_sin_incluir_valor() {
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let err = anonimizar(
            "password = \"hunter2hunter2\"",
            &cfg(),
            &Detectores::vacio(),
            &mut sesion,
        )
        .unwrap_err();
        assert_eq!(err.tipo(), Some("SECRETO"));
        assert!(!err.to_string().contains("hunter2"));
    }

    #[test]
    fn pasado_no_se_toca() {
        let cfg: Config = toml::from_str("[tipos]\nemail = \"pasar\"\n").unwrap();
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let out = anonimizar("maria@example.com", &cfg, &Detectores::vacio(), &mut sesion).unwrap();
        assert_eq!(out, "maria@example.com");
    }

    #[test]
    fn email_generico_pasa_por_defecto() {
        let mut sesion = Sesion::new(Duration::from_secs(60));
        let out = anonimizar(
            "info@empresa.com",
            &cfg(),
            &Detectores::vacio(),
            &mut sesion,
        )
        .unwrap();
        assert_eq!(out, "info@empresa.com");
    }
}
