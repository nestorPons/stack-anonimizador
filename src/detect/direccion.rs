//! Direcciones postales y códigos postales con contexto.

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

static RE_DIRECCION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:c/|calle|avda\.?|avenida|plaza|paseo|camino|ronda|traves[ií]a|ctra\.?|carretera|rambla|urbanizaci[oó]n|urb\.?)\s+[^\n,;|]{2,80}?\d{1,4}(?:\s*(?:bis|dup))?(?:\s*,\s*(?:c\.?p\.?\s*)?\d{5})?",
    )
    .expect("regex de dirección válida")
});

static RE_PREFIJO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:c/|calle|avda\.?|avenida|plaza|paseo|camino|ronda|traves[ií]a|ctra\.?|carretera|rambla|urbanizaci[oó]n|urb\.?)",
    )
    .expect("regex de prefijo de dirección")
});

static RE_CP_DIRECTO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:c\.?p\.?|c[oó]digo\s+postal)\s*:?\s*(\d{5})\b")
        .expect("regex de CP directo")
});

static RE_CP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{5}\b").expect("regex de CP"));

pub fn detect(text: &str) -> Vec<Span> {
    let mut salida = Vec::new();

    for m in RE_DIRECCION.find_iter(text) {
        if limites_validos(text, m.start(), m.end()) {
            salida.push(Span::new(m.start(), m.end(), Kind::Direccion));
        }
    }

    for caps in RE_CP_DIRECTO.captures_iter(text) {
        if let Some(cp) = caps.get(1) {
            if cp_valido(cp.as_str()) {
                salida.push(Span::new(cp.start(), cp.end(), Kind::Cp));
            }
        }
    }

    let prefijos: Vec<usize> = RE_PREFIJO.find_iter(text).map(|m| m.start()).collect();

    for m in RE_CP.find_iter(text) {
        let cp = &text[m.start()..m.end()];
        if !cp_valido(cp) {
            continue;
        }
        let ventana_inicio = m.start().saturating_sub(80);
        let contexto = &text[ventana_inicio..m.start()];
        if prefijos
            .iter()
            .any(|&p| p >= ventana_inicio && p < m.start())
            || contexto.to_ascii_lowercase().contains("código postal")
            || contexto.to_ascii_lowercase().contains("codigo postal")
        {
            salida.push(Span::new(m.start(), m.end(), Kind::Cp));
        }
    }

    salida
}

fn cp_valido(raw: &str) -> bool {
    if raw.len() != 5 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let provincia: u32 = raw[..2].parse().unwrap_or(0);
    (1..=52).contains(&provincia)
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
    fn detecta_direccion_con_cp() {
        let text = "Vivo en Calle Mayor 5, 28001 Madrid.";
        let spans = detect(text);
        let valores: Vec<&str> = spans.iter().map(|s| &text[s.start..s.end]).collect();
        assert!(valores.iter().any(|v| v.starts_with("Calle Mayor 5")));
    }

    #[test]
    fn detecta_cp_directo() {
        let text = "CP: 28080";
        let spans = detect(text);
        assert!(spans.iter().any(|s| s.kind == Kind::Cp));
    }

    #[test]
    fn no_detecta_cp_sin_contexto() {
        assert!(detect("el pedido 28080 está listo").is_empty());
    }

    #[test]
    fn cp_invalido_no_se_detecta() {
        assert!(!cp_valido("99080"));
        assert!(!cp_valido("0808"));
    }
}
