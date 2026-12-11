//! Reconocedor de IBAN con validación mod 97.

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

static RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b[A-Z]{2}[0-9]{2}(?:[ ]?[A-Z0-9]{4}){2,7}(?:[ ]?[A-Z0-9]{1,4})?\b")
        .expect("regex IBAN válida")
});

pub fn detect(text: &str) -> Vec<Span> {
    RE.find_iter(text)
        .filter(|m| iban_valido(&text[m.start()..m.end()]))
        .map(|m| Span::new(m.start(), m.end(), Kind::Iban))
        .collect()
}

pub fn iban_valido(raw: &str) -> bool {
    let compact: String = raw
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();

    if !(15..=34).contains(&compact.len()) {
        return false;
    }
    if !compact.starts_with(|c: char| c.is_ascii_uppercase()) {
        return false;
    }
    if !compact.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }

    let reordenado = format!("{}{}", &compact[4..], &compact[..4]);
    let mut resto: u32 = 0;
    for ch in reordenado.chars() {
        if let Some(d) = ch.to_digit(10) {
            resto = (resto * 10 + d) % 97;
        } else if ch.is_ascii_uppercase() {
            let valor = ch as u32 - 'A' as u32 + 10;
            resto = (resto * 100 + valor) % 97;
        } else {
            return false;
        }
    }
    resto == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ibanes_validos() {
        assert!(iban_valido("ES9121000418450200051332"));
        assert!(iban_valido("ES91 2100 0418 4502 0005 1332"));
        assert!(iban_valido("DE89370400440532013000"));
        assert!(iban_valido("GB82WEST12345698765432"));
    }

    #[test]
    fn ibanes_invalidos() {
        assert!(!iban_valido("ES9121000418450200051333"));
        assert!(!iban_valido("ES91210004184502000513"));
        assert!(!iban_valido("1234567890123456"));
    }

    #[test]
    fn detecta_con_y_sin_espacios() {
        let a = "Cuenta: ES91 2100 0418 4502 0005 1332.";
        let b = "Cuenta: ES9121000418450200051332.";
        assert_eq!(detect(a).len(), 1);
        assert_eq!(detect(b).len(), 1);
    }

    #[test]
    fn no_detecta_en_palabras() {
        assert!(detect("xES9121000418450200051332").is_empty());
    }
}
