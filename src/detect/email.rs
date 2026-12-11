//! Reconocedor de direcciones de correo electrónico.

use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, Span};

static RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)[a-z0-9.!#$%&'*+/=?^_`{|}~-]+@[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)*\.[a-z]{2,63}"#,
    )
    .expect("regex de email válida")
});

/// Buzones de empresa que no identifican a una persona concreta.
const GENERICOS: &[&str] = &[
    "info",
    "contacto",
    "contact",
    "facturacion",
    "facturas",
    "admin",
    "administracion",
    "soporte",
    "support",
    "ventas",
    "sales",
    "hola",
    "hello",
    "mail",
    "correo",
    "rrhh",
    "no-reply",
    "noreply",
    "webmaster",
    "marketing",
    "comercial",
    "pedidos",
    "clientes",
];

pub fn es_generico(local: &str) -> bool {
    GENERICOS.contains(&local)
}

pub fn detect(text: &str) -> Vec<Span> {
    RE.find_iter(text)
        .filter(|m| limites_validos(text, m.start(), m.end()))
        .map(|m| Span::new(m.start(), m.end(), Kind::Email))
        .collect()
}

fn limites_validos(text: &str, start: usize, end: usize) -> bool {
    let antes = text[..start].chars().next_back();
    let despues = text[end..].chars().next();
    let malo_antes = antes.is_some_and(|c| c.is_alphanumeric() || matches!(c, '@' | '_' | '-'));
    let malo_despues = despues.is_some_and(|c| c.is_alphanumeric() || matches!(c, '@' | '_' | '-'));
    !malo_antes && !malo_despues
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emails(text: &str) -> Vec<&str> {
        detect(text).iter().map(|s| &text[s.start..s.end]).collect()
    }

    #[test]
    fn detecta_personales() {
        assert_eq!(
            emails("escribe a maria.lopez@empresa.com, por favor"),
            vec!["maria.lopez@empresa.com"]
        );
        assert_eq!(
            emails("ana+facturas@sub.dominio.es"),
            vec!["ana+facturas@sub.dominio.es"]
        );
    }

    #[test]
    fn no_detecta_lo_que_no_es_email() {
        assert!(emails("arroba @ suelta y texto").is_empty());
        assert!(emails("foo@bar").is_empty());
        assert!(emails("foo@bar.c").is_empty());
    }

    #[test]
    fn bordes_puntuacion() {
        assert_eq!(emails("(juan@test.es)."), vec!["juan@test.es"]);
        assert_eq!(emails("juan@test.es,"), vec!["juan@test.es"]);
    }

    #[test]
    fn genericos() {
        assert!(es_generico("info"));
        assert!(es_generico("facturacion"));
        assert!(!es_generico("maria.lopez"));
    }
}
