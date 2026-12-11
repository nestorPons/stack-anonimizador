//! Reconocedor de tarjetas bancarias con validación de Luhn.

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

static RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[0-9](?:[ \-]?[0-9]){12,18}\b").expect("regex de tarjeta válida")
});

pub fn detect(text: &str) -> Vec<Span> {
    RE.find_iter(text)
        .filter(|m| tarjeta_valida(&text[m.start()..m.end()]))
        .map(|m| Span::new(m.start(), m.end(), Kind::Tarjeta))
        .collect()
}

pub fn tarjeta_valida(raw: &str) -> bool {
    let digitos: Vec<u32> = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_digit(10).unwrap_or(u32::MAX))
        .collect();
    if !(13..=19).contains(&digitos.len()) || digitos.contains(&u32::MAX) {
        return false;
    }

    let mut suma = 0u32;
    for (i, d) in digitos.iter().rev().enumerate() {
        if i % 2 == 1 {
            let doble = d * 2;
            suma += doble / 10 + doble % 10;
        } else {
            suma += d;
        }
    }
    suma.is_multiple_of(10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tarjetas_validas() {
        assert!(tarjeta_valida("4111111111111111"));
        assert!(tarjeta_valida("4111 1111 1111 1111"));
        assert!(tarjeta_valida("5555555555554444"));
        assert!(tarjeta_valida("378282246310005"));
    }

    #[test]
    fn tarjetas_invalidas() {
        assert!(!tarjeta_valida("4111111111111112"));
        assert!(!tarjeta_valida("411111111111"));
    }

    #[test]
    fn detecta_en_texto() {
        let text = "Tarjeta: 4111 1111 1111 1111.";
        let spans = detect(text);
        assert_eq!(spans.len(), 1);
        assert_eq!(&text[spans[0].start..spans[0].end], "4111 1111 1111 1111");
    }
}
