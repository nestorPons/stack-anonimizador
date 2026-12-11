//! Número de afiliación a la Seguridad Social (12 dígitos).

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

static RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[0-9]{12}\b").expect("regex de SS válida"));

pub fn detect(text: &str) -> Vec<Span> {
    RE.find_iter(text)
        .filter(|m| ss_valido(&text[m.start()..m.end()]))
        .map(|m| Span::new(m.start(), m.end(), Kind::Ss))
        .collect()
}

pub fn ss_valido(raw: &str) -> bool {
    if raw.len() != 12 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let provincia: u32 = raw[..2].parse().unwrap_or(0);
    if !(1..=52).contains(&provincia) {
        return false;
    }
    let base: u64 = raw[..10].parse().unwrap_or(0);
    let control: u64 = raw[10..].parse().unwrap_or(999);
    base % 97 == control
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valida_control() {
        // 28 + 12345678 = 2812345678; 2812345678 % 97 = 30
        assert!(ss_valido("281234567840"));
        assert!(!ss_valido("281234567841"));
        assert!(!ss_valido("991234567830"));
    }

    #[test]
    fn detecta_en_texto() {
        let text = "NSS 281234567840.";
        assert_eq!(detect(text).len(), 1);
    }
}
