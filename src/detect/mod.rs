//! Detección de datos sensibles sobre texto plano.
//!
//! Cada reconocedor devuelve tramos candidatos; `detect_all` resuelve los
//! solapes según `docs/DETECCION.md`.

pub mod diccionarios;
pub mod direccion;
pub mod email;
pub mod iban;
pub mod matricula;
pub mod nif;
pub mod secreto;
pub mod ss;
pub mod tarjeta;
pub mod telefono;
pub mod url_params;

use crate::config::{Config, EmailGenerico};

/// Detectores con estado (diccionarios cargados al arrancar).
pub struct Detectores {
    pub diccionarios: diccionarios::Diccionarios,
    #[cfg(feature = "ner")]
    pub ner: Option<crate::ner::Ner>,
}

impl Detectores {
    pub fn cargar(cfg: &Config) -> Result<Self, String> {
        #[cfg(feature = "ner")]
        let ner = if cfg.ner.activo {
            Some(crate::ner::Ner::cargar(cfg)?)
        } else {
            None
        };

        Ok(Self {
            diccionarios: diccionarios::Diccionarios::cargar(cfg)?,
            #[cfg(feature = "ner")]
            ner,
        })
    }

    #[cfg(test)]
    pub fn vacio() -> Self {
        Self {
            diccionarios: diccionarios::Diccionarios::cargar(&Config::default())
                .expect("sin diccionarios"),
            #[cfg(feature = "ner")]
            ner: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    PersonaNombre,
    Email,
    Telefono,
    Direccion,
    Nif,
    Nie,
    Iban,
    Tarjeta,
    Ss,
    Matricula,
    ClienteFinal,
    Autonomo,
    Secreto,
    Cp,
}

impl Kind {
    /// Etiqueta usada en los seudónimos (`<<EMAIL_1>>`).
    pub fn code(self) -> &'static str {
        match self {
            Kind::PersonaNombre => "PERSONA",
            Kind::Email => "EMAIL",
            Kind::Telefono => "TELEFONO",
            Kind::Direccion => "DIRECCION",
            Kind::Nif => "NIF",
            Kind::Nie => "NIE",
            Kind::Iban => "IBAN",
            Kind::Tarjeta => "TARJETA",
            Kind::Ss => "SS",
            Kind::Matricula => "MATRICULA",
            Kind::ClienteFinal => "CLIENTE",
            Kind::Autonomo => "AUTONOMO",
            Kind::Secreto => "SECRETO",
            Kind::Cp => "CP",
        }
    }

    /// Mayor número, mayor prioridad en caso de solape de igual longitud.
    pub fn priority(self) -> u8 {
        match self {
            Kind::Secreto => 100,
            Kind::Iban => 90,
            Kind::Tarjeta => 80,
            Kind::Nif | Kind::Nie => 70,
            Kind::Email => 60,
            Kind::Telefono => 50,
            Kind::Direccion | Kind::Cp => 40,
            Kind::Ss | Kind::Matricula => 30,
            Kind::PersonaNombre | Kind::ClienteFinal | Kind::Autonomo => 20,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

impl Span {
    pub fn new(start: usize, end: usize, kind: Kind) -> Self {
        Self { start, end, kind }
    }

    fn len(self) -> usize {
        self.end.saturating_sub(self.start)
    }

    fn overlaps(self, other: Self) -> bool {
        self.start < other.end && other.start < self.end
    }
}

/// Error de una capa de detección (por ejemplo, el NER no pudo inferir).
///
/// El mensaje nunca contiene valores del texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorDeteccion(pub String);

impl std::fmt::Display for ErrorDeteccion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ErrorDeteccion {}

/// Devuelve los tramos a tratar, sin solapes y ordenados por posición.
pub fn detect_all(
    text: &str,
    cfg: &Config,
    detectores: &Detectores,
) -> Result<Vec<Span>, ErrorDeteccion> {
    let mut spans = Vec::new();
    spans.extend(email::detect(text));
    spans.extend(telefono::detect(text));
    spans.extend(iban::detect(text));
    spans.extend(tarjeta::detect(text));
    spans.extend(nif::detect(text));
    spans.extend(ss::detect(text));
    spans.extend(matricula::detect(text));
    spans.extend(direccion::detect(text));
    spans.extend(secreto::detect(text));
    spans.extend(url_params::detect(text));
    spans.extend(detectores.diccionarios.detectar(text));

    #[cfg(feature = "ner")]
    if let Some(ner) = &detectores.ner {
        spans.extend(ner.detectar(text).map_err(ErrorDeteccion)?);
    }

    // Emails genéricos: se pueden dejar pasar por política.
    if cfg.politica.email_generico == EmailGenerico::Pasar {
        spans.retain(|s| {
            if s.kind != Kind::Email {
                return true;
            }
            let local = text[s.start..s.end]
                .split('@')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            !email::es_generico(&local)
        });
    }

    Ok(resolve(spans))
}

/// Resuelve solapes: gana el más largo; a igual longitud, la prioridad.
fn resolve(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_by(|a, b| {
        b.len()
            .cmp(&a.len())
            .then_with(|| b.kind.priority().cmp(&a.kind.priority()))
            .then_with(|| a.start.cmp(&b.start))
    });

    let mut selected: Vec<Span> = Vec::new();
    for span in spans {
        if !selected.iter().any(|s| s.overlaps(span)) {
            selected.push(span);
        }
    }

    selected.sort_by_key(|s| (s.start, s.end));
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gana_el_mas_largo() {
        let spans = vec![
            Span::new(0, 5, Kind::Telefono),
            Span::new(0, 10, Kind::Iban),
        ];
        assert_eq!(resolve(spans), vec![Span::new(0, 10, Kind::Iban)]);
    }

    #[test]
    fn empate_gana_prioridad() {
        let spans = vec![Span::new(0, 10, Kind::Email), Span::new(0, 10, Kind::Iban)];
        assert_eq!(resolve(spans), vec![Span::new(0, 10, Kind::Iban)]);
    }

    #[test]
    fn no_solapa_si_son_adyacentes() {
        let spans = vec![
            Span::new(0, 5, Kind::Email),
            Span::new(5, 10, Kind::Telefono),
        ];
        assert_eq!(resolve(spans).len(), 2);
    }
}

#[cfg(test)]
mod integracion {
    use super::*;

    #[test]
    fn reconoce_los_tipos_de_la_fase_2() {
        let cfg = Config::default();
        let detectores = Detectores::vacio();
        let text = "NSS 281234567840, matrícula 1234 BCD, Calle Mayor 5, 28001 Madrid";
        let kinds: Vec<Kind> = detect_all(text, &cfg, &detectores)
            .unwrap()
            .into_iter()
            .map(|s| s.kind)
            .collect();
        assert!(kinds.contains(&Kind::Ss));
        assert!(kinds.contains(&Kind::Matricula));
        assert!(kinds.contains(&Kind::Direccion));
    }

    #[test]
    fn parametro_de_url_sensible_se_detecta() {
        let cfg = Config::default();
        let detectores = Detectores::vacio();
        let text = "https://ejemplo.com/a?token=abc123";
        let spans = detect_all(text, &cfg, &detectores).unwrap();
        assert!(spans.iter().any(|s| s.kind == Kind::Secreto));
    }
}
