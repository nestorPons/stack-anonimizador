//! Reconocedor de secretos: formatos conocidos + heurística de entropía.
//!
//! Un secreto detectado con acción `bloquear` impide reenviar la petición.

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

struct Patron {
    regex: Regex,
}

static PATRONES: LazyLock<Vec<Patron>> = LazyLock::new(|| {
    let patrones = [
        // Clave privada PEM completa.
        r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
        // OpenAI / Anthropic.
        r"\bsk-[A-Za-z0-9_-]{16,}\b",
        // GitHub.
        r"\bgh[pousr]_[A-Za-z0-9]{20,}\b",
        r"\bgithub_pat_[A-Za-z0-9_]{20,}\b",
        // AWS.
        r"\bAKIA[0-9A-Z]{16}\b",
        // Slack.
        r"\bxox[abpr]-[A-Za-z0-9-]{10,}\b",
        // JWT.
        r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b",
        // Cabecera Bearer.
        r"(?i)\bbearer[ \t]+[A-Za-z0-9._~+/=-]{16,}",
        // Asignación explícita: key = "...", password: ...
        r#"(?i)\b(?:api[ _-]?key|apikey|secret|token|password|passwd|pwd|access[ _-]?key|client[ _-]?secret)\b[ \t]*[:=][ \t]*["']?[A-Za-z0-9._~+/=-]{8,}"#,
        // Cadena de conexión con credenciales.
        r"(?i)\b[a-z][a-z0-9+.-]*://[^\s:@/]+:[^\s@/]+@[^\s]+",
    ];
    patrones
        .iter()
        .map(|p| Patron {
            regex: Regex::new(p).expect("regex de secreto válida"),
        })
        .collect()
});

static RE_ENTROPIA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:key|token|secret|password|passwd|pwd)\b[ \t]*[:=][ \t]*["']([A-Za-z0-9+/=_\-]{24,})["']"#)
        .expect("regex de entropía válida")
});

pub fn detect(text: &str) -> Vec<Span> {
    let mut out = Vec::new();

    for patron in PATRONES.iter() {
        for m in patron.regex.find_iter(text) {
            out.push(Span::new(m.start(), m.end(), Kind::Secreto));
        }
    }

    for caps in RE_ENTROPIA.captures_iter(text) {
        if let Some(value) = caps.get(1) {
            if entropia(value.as_str()) >= 3.0 {
                out.push(Span::new(value.start(), value.end(), Kind::Secreto));
            }
        }
    }

    out
}

/// Entropía de Shannon en bits por carácter.
pub fn entropia(value: &str) -> f64 {
    if value.is_empty() {
        return 0.0;
    }
    let mut frecuencias = [0usize; 256];
    for b in value.bytes() {
        frecuencias[b as usize] += 1;
    }
    let total = value.len() as f64;
    let mut h = 0.0;
    for cuenta in frecuencias.iter().filter(|&&c| c > 0) {
        let p = *cuenta as f64 / total;
        h -= p * p.log2();
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secretos(text: &str) -> Vec<&str> {
        detect(text).iter().map(|s| &text[s.start..s.end]).collect()
    }

    #[test]
    fn detecta_formatos_conocidos() {
        assert_eq!(
            secretos("usa sk-abcdefghijklmnopqrstuvwx y sigue"),
            vec!["sk-abcdefghijklmnopqrstuvwx"]
        );
        assert!(secretos("token: ghp_abcdefghijklmnopqrstuvwxyz0123456789")
            .contains(&"token: ghp_abcdefghijklmnopqrstuvwxyz0123456789"));
        assert_eq!(
            secretos("AKIAABCDEFGHIJKLMNOP"),
            vec!["AKIAABCDEFGHIJKLMNOP"]
        );
    }

    #[test]
    fn detecta_asignaciones() {
        assert_eq!(secretos("password = \"hunter2hunter2\"").len(), 1);
        assert_eq!(secretos("api_key: abcdef1234567890").len(), 1);
        assert!(secretos("password = corta").is_empty());
    }

    #[test]
    fn detecta_jwt_y_bearer() {
        assert_eq!(
            secretos("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.firmaLarga12345").len(),
            1
        );
        assert_eq!(
            secretos("Authorization: Bearer abcdefghijklmnopqrstuvwxyz").len(),
            1
        );
    }

    #[test]
    fn no_detecta_texto_normal() {
        assert!(secretos("el pedido 12345678 llegó el martes").is_empty());
        assert!(secretos("revisa la documentación del proyecto").is_empty());
    }

    #[test]
    fn entropia_alta_para_aleatorio() {
        assert!(entropia("aB3xK9mQ2pL7vR4tY8wZ1cN6") > 3.0);
        assert!(entropia("aaaaaaaaaaaaaaaaaaaaaaaa") < 1.0);
    }
}
