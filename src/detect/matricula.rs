//! Matrículas españolas: formato actual y anteriores.

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

static RE_ACTUAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[0-9]{4}[ -]?[BCDFGHJKLMNPRSTVWXYZ]{3}\b").expect("regex matrícula actual")
});

static RE_ANTIGUA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[A-Z]{1,2}[- ][0-9]{4}[- ]?[A-Z]{1,2}\b").expect("regex matrícula antigua")
});

pub fn detect(text: &str) -> Vec<Span> {
    let mut salida = Vec::new();
    for m in RE_ACTUAL.find_iter(text) {
        salida.push(Span::new(m.start(), m.end(), Kind::Matricula));
    }
    for m in RE_ANTIGUA.find_iter(text) {
        // Evita solapes con DNI/CIF y palabras sueltas.
        if limites_validos(text, m.start(), m.end()) {
            salida.push(Span::new(m.start(), m.end(), Kind::Matricula));
        }
    }
    salida
}

fn limites_validos(text: &str, start: usize, end: usize) -> bool {
    let antes = text[..start].chars().next_back();
    let despues = text[end..].chars().next();
    !antes.is_some_and(|c| c.is_alphanumeric()) && !despues.is_some_and(|c| c.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_formato_actual() {
        let text = "Matrícula 1234 BCD y 5678 XYZ.";
        assert_eq!(detect(text).len(), 2);
    }

    #[test]
    fn no_detecta_con_vocales() {
        assert!(detect("1234 BAE").is_empty());
        assert!(detect("1234 QQQ").is_empty());
    }

    #[test]
    fn detecta_formato_antiguo() {
        assert_eq!(detect("M-1234-AB").len(), 1);
        assert_eq!(detect("AB 1234 CD").len(), 1);
    }
}
