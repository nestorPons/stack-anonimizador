//! Parámetros sensibles en URLs (`?token=`, `?email=`...).

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

static RE_SECRETO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)[?&](?:token|access_token|id_token|refresh_token|api_key|apikey|secret|password|passwd|pwd|auth|authorization)=([^&#\s]+)",
    )
    .expect("regex de parámetro secreto")
});

static RE_EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[?&](?:email|correo|mail)=([^&#\s]+)").expect("regex de parámetro email")
});

pub fn detect(text: &str) -> Vec<Span> {
    let mut salida = Vec::new();

    for caps in RE_SECRETO.captures_iter(text) {
        if let Some(valor) = caps.get(1) {
            if !valor.as_str().is_empty() {
                salida.push(Span::new(valor.start(), valor.end(), Kind::Secreto));
            }
        }
    }

    for caps in RE_EMAIL.captures_iter(text) {
        if let Some(valor) = caps.get(1) {
            if valor.as_str().contains('@') {
                salida.push(Span::new(valor.start(), valor.end(), Kind::Email));
            }
        }
    }

    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_token_y_email() {
        let text = "https://ejemplo.com/a?token=abc123&email=maria@example.com";
        let spans = detect(text);
        assert!(spans
            .iter()
            .any(|s| s.kind == Kind::Secreto && &text[s.start..s.end] == "abc123"));
        assert!(spans.iter().any(|s| s.kind == Kind::Email));
    }

    #[test]
    fn no_detecta_url_normal() {
        assert!(detect("https://ejemplo.com/a?page=2&lang=es").is_empty());
    }
}
