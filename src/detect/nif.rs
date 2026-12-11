//! Reconocedores de NIF (DNI y CIF de sociedades) y NIE.

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

const LETRAS_DNI: &[u8] = b"TRWAGMYFPDXBNJZSQVHLCKE";
const LETRAS_CIF: &[u8] = b"JABCDEFGHI";

static RE_DNI: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[0-9]{8}[A-Za-z]\b").expect("regex DNI válida"));
static RE_CIF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[ABCDEFGHJNPQRSUVW][0-9]{7}[0-9A-Ja-j]\b").expect("regex CIF válida")
});
static RE_NIE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[XYZxyz][0-9]{7}[A-Za-z]\b").expect("regex NIE válida"));

pub fn detect(text: &str) -> Vec<Span> {
    let mut out = Vec::new();

    for m in RE_DNI.find_iter(text) {
        let raw = &text[m.start()..m.end()];
        if dni_valido(raw) {
            out.push(Span::new(m.start(), m.end(), Kind::Nif));
        }
    }

    for m in RE_CIF.find_iter(text) {
        let raw = &text[m.start()..m.end()];
        if cif_valido(raw) {
            out.push(Span::new(m.start(), m.end(), Kind::Nif));
        }
    }

    for m in RE_NIE.find_iter(text) {
        let raw = &text[m.start()..m.end()];
        if nie_valido(raw) {
            out.push(Span::new(m.start(), m.end(), Kind::Nie));
        }
    }

    out
}

pub fn dni_valido(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 9 {
        return false;
    }
    let Ok(numero) = raw[..8].parse::<u32>() else {
        return false;
    };
    let letra = raw.as_bytes()[8].to_ascii_uppercase();
    LETRAS_DNI[(numero % 23) as usize] == letra
}

pub fn nie_valido(raw: &str) -> bool {
    if raw.len() != 9 {
        return false;
    }
    let mut number = String::with_capacity(8);
    match raw.as_bytes()[0].to_ascii_uppercase() {
        b'X' => number.push('0'),
        b'Y' => number.push('1'),
        b'Z' => number.push('2'),
        _ => return false,
    }
    number.push_str(&raw[1..8]);
    let Ok(numero) = number.parse::<u32>() else {
        return false;
    };
    let letra = raw.as_bytes()[8].to_ascii_uppercase();
    LETRAS_DNI[(numero % 23) as usize] == letra
}

pub fn cif_valido(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.len() != 9 {
        return false;
    }
    let inicial = bytes[0].to_ascii_uppercase();
    if !b"ABCDEFGHJNPQRSUVW".contains(&inicial) {
        return false;
    }
    let digitos = &raw[1..8];
    let mut suma = 0u32;
    for (i, ch) in digitos.bytes().enumerate() {
        let Some(d) = (ch as char).to_digit(10) else {
            return false;
        };
        if i % 2 == 0 {
            let doble = d * 2;
            suma += doble / 10 + doble % 10;
        } else {
            suma += d;
        }
    }
    let control = ((10 - (suma % 10)) % 10) as u8;
    let control_digito = b'0' + control;
    let control_letra = LETRAS_CIF[control as usize];
    let real = bytes[8].to_ascii_uppercase();
    real == control_digito || real == control_letra
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dni_validos_e_invalidos() {
        assert!(dni_valido("12345678Z"));
        assert!(dni_valido("87654321X"));
        assert!(!dni_valido("12345678A"));
        assert!(!dni_valido("1234567Z"));
    }

    #[test]
    fn nie_validos_e_invalidos() {
        assert!(nie_valido("X1234567L"));
        assert!(nie_valido("Y1234567X"));
        assert!(nie_valido("Z1234567R"));
        assert!(!nie_valido("X1234567A"));
    }

    #[test]
    fn cif_validos_e_invalidos() {
        assert!(cif_valido("B12345674"));
        assert!(cif_valido("B23456783"));
        assert!(!cif_valido("B12345670"));
        assert!(!cif_valido("I12345674"));
    }

    #[test]
    fn detecta_en_texto() {
        let text = "DNI 12345678Z, CIF B12345674 y NIE X1234567L.";
        let spans = detect(text);
        let values: Vec<&str> = spans.iter().map(|s| &text[s.start..s.end]).collect();
        assert_eq!(values, vec!["12345678Z", "B12345674", "X1234567L"]);
    }

    #[test]
    fn no_detecta_dentro_de_palabras() {
        assert!(detect("abc12345678Zdef").is_empty());
        assert!(detect("xB12345674").is_empty());
    }
}
