//! Reconocedor de teléfonos españoles (móvil y fijo).

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

static RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:\+34|0034)[ .\-]?[6789][0-9]{2}[ .\-]?[0-9]{3}[ .\-]?[0-9]{3}|[6789][0-9]{2}[ .\-]?[0-9]{3}[ .\-]?[0-9]{3}",
    )
    .expect("regex de teléfono válida")
});

pub fn detect(text: &str) -> Vec<Span> {
    RE.find_iter(text)
        .filter(|m| limites_validos(text, m.start(), m.end()))
        .map(|m| Span::new(m.start(), m.end(), Kind::Telefono))
        .collect()
}

fn limites_validos(text: &str, start: usize, end: usize) -> bool {
    let antes = text[..start].chars().next_back();
    let despues = text[end..].chars().next();
    !antes.is_some_and(|c| c.is_alphanumeric()) && !despues.is_some_and(|c| c.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn telefonos(text: &str) -> Vec<&str> {
        detect(text).iter().map(|s| &text[s.start..s.end]).collect()
    }

    #[test]
    fn formatos_validos() {
        assert_eq!(telefonos("llama al 600 123 456"), vec!["600 123 456"]);
        assert_eq!(telefonos("+34 600.123.456"), vec!["+34 600.123.456"]);
        assert_eq!(telefonos("0034-912-345-678"), vec!["0034-912-345-678"]);
        assert_eq!(telefonos("Tel: 600123456."), vec!["600123456"]);
    }

    #[test]
    fn no_detecta_numeros_largos() {
        assert!(telefonos("pedido 6001234567").is_empty());
        assert!(telefonos("ref 1600123456").is_empty());
    }

    #[test]
    fn no_detecta_otros_rangos() {
        assert!(telefonos("123 456 789").is_empty());
        assert!(telefonos("500 123 456").is_empty());
    }

    #[test]
    fn no_atraviesa_palabras() {
        assert!(telefonos("abc600123456def").is_empty());
    }
}
