//! Tabla de equivalencias en memoria (por sesión) con TTL.
//!
//! Los valores reales solo viven aquí y se borran con `zeroize` al expirar.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::config::ModoSeudonimo;
use crate::detect::Kind;

/// Máximo de sesiones simultáneas para acotar memoria.
const MAX_SESIONES: usize = 256;

#[derive(Debug)]
pub(crate) struct Entrada {
    pub kind: Kind,
    pub normalizado: Zeroizing<String>,
    pub seudonimo: String,
    pub real: Zeroizing<String>,
}

#[derive(Debug)]
pub struct Sesion {
    entradas: Vec<Entrada>,
    contadores: HashMap<Kind, u32>,
    ultimo_uso: Instant,
    ttl: Duration,
    modo: ModoSeudonimo,
}

impl Sesion {
    #[cfg(test)]
    pub(crate) fn new(ttl: Duration) -> Self {
        Self::con_modo(ttl, ModoSeudonimo::Etiqueta)
    }

    pub(crate) fn con_modo(ttl: Duration, modo: ModoSeudonimo) -> Self {
        Self {
            entradas: Vec::new(),
            contadores: HashMap::new(),
            ultimo_uso: Instant::now(),
            ttl,
            modo,
        }
    }

    pub fn touch(&mut self) {
        self.ultimo_uso = Instant::now();
    }

    fn expirada(&self, ahora: Instant) -> bool {
        ahora.duration_since(self.ultimo_uso) > self.ttl
    }

    /// Devuelve el seudónimo del valor, creándolo la primera vez.
    pub fn seudonimo_para(&mut self, kind: Kind, raw: &str) -> String {
        let normalizado = normalizar(kind, raw);
        if let Some(entrada) = self
            .entradas
            .iter()
            .find(|e| e.kind == kind && e.normalizado.as_str() == normalizado.as_str())
        {
            return entrada.seudonimo.clone();
        }

        let seudonimo = loop {
            let n = {
                let contador = self.contadores.entry(kind).or_insert(0);
                *contador += 1;
                *contador
            };
            let candidato = crate::pseudonym::generar(kind, self.modo, n, raw);
            if !self.colisiona(kind, &candidato) && normalizar(kind, &candidato) != normalizado {
                break candidato;
            }
            if n >= 1_000_000 {
                break format!("<<{}_{}>>", kind.code(), n);
            }
        };
        self.entradas.push(Entrada {
            kind,
            normalizado: Zeroizing::new(normalizado),
            seudonimo: seudonimo.clone(),
            real: Zeroizing::new(raw.to_string()),
        });
        seudonimo
    }

    /// Pares (seudónimo, valor real) para restaurar una respuesta.
    pub fn pares(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entradas
            .iter()
            .map(|e| (e.seudonimo.as_str(), e.real.as_str()))
    }

    fn colisiona(&self, kind: Kind, candidato: &str) -> bool {
        let normalizado = normalizar(kind, candidato);
        self.entradas.iter().any(|e| {
            e.seudonimo == candidato
                || e.normalizado.as_str() == normalizado.as_str()
                || e.seudonimo.starts_with(candidato)
                || candidato.starts_with(&e.seudonimo)
        })
    }
}

fn normalizar(kind: Kind, raw: &str) -> String {
    match kind {
        Kind::Email => raw.trim().to_ascii_lowercase(),
        Kind::Telefono => normalizar_telefono(raw),
        Kind::Iban => raw
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_ascii_uppercase())
            .collect(),
        Kind::Nif | Kind::Nie => raw.trim().to_ascii_uppercase(),
        Kind::Tarjeta | Kind::Ss => raw.chars().filter(|c| c.is_ascii_digit()).collect(),
        Kind::Matricula => raw
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect(),
        Kind::PersonaNombre | Kind::ClienteFinal | Kind::Autonomo => raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
        Kind::Secreto => raw.to_string(),
        _ => raw.trim().to_string(),
    }
}

fn normalizar_telefono(raw: &str) -> String {
    let digitos: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    let nacional = if let Some(resto) = digitos.strip_prefix("0034") {
        resto.to_string()
    } else if digitos.len() == 11 {
        digitos
            .strip_prefix("34")
            .map(str::to_string)
            .unwrap_or(digitos)
    } else {
        digitos
    };
    format!("+34{nacional}")
}

#[derive(Debug)]
pub struct AlmacenSesiones {
    sesiones: HashMap<String, Sesion>,
    ttl: Duration,
    modo: ModoSeudonimo,
}

impl AlmacenSesiones {
    pub fn new(ttl: Duration) -> Self {
        Self::con_modo(ttl, ModoSeudonimo::Etiqueta)
    }

    pub fn con_modo(ttl: Duration, modo: ModoSeudonimo) -> Self {
        Self {
            sesiones: HashMap::new(),
            ttl,
            modo,
        }
    }

    pub fn obtener_o_crear(&mut self, id: &str) -> &mut Sesion {
        let ahora = Instant::now();
        self.limpiar(ahora);

        if !self.sesiones.contains_key(id) && self.sesiones.len() >= MAX_SESIONES {
            self.expulsar_la_mas_antigua();
        }

        let ttl = self.ttl;
        let modo = self.modo;
        let sesion = self
            .sesiones
            .entry(id.to_string())
            .or_insert_with(|| Sesion::con_modo(ttl, modo));
        sesion.touch();
        sesion
    }

    pub fn obtener(&self, id: &str) -> Option<&Sesion> {
        self.sesiones.get(id)
    }

    /// Purga las sesiones expiradas. La invoca el barrido periódico para que
    /// los valores reales no permanezcan en memoria si dejan de llegar
    /// peticiones.
    pub fn limpiar_expiradas(&mut self) {
        self.limpiar(Instant::now());
    }

    fn limpiar(&mut self, ahora: Instant) {
        self.sesiones.retain(|_, s| !s.expirada(ahora));
    }

    fn expulsar_la_mas_antigua(&mut self) {
        if let Some(id) = self
            .sesiones
            .iter()
            .min_by_key(|(_, s)| s.ultimo_uso)
            .map(|(id, _)| id.clone())
        {
            self.sesiones.remove(&id);
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.sesiones.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coherencia_en_la_sesion() {
        let mut s = Sesion::new(Duration::from_secs(60));
        let a = s.seudonimo_para(Kind::Email, "Maria@Example.com");
        let b = s.seudonimo_para(Kind::Email, "maria@example.com");
        assert_eq!(a, b);
        assert_eq!(a, "<<EMAIL_1>>");
    }

    #[test]
    fn tipos_distintos_no_colisionan() {
        let mut s = Sesion::new(Duration::from_secs(60));
        assert_eq!(s.seudonimo_para(Kind::Email, "a@b.es"), "<<EMAIL_1>>");
        assert_eq!(
            s.seudonimo_para(Kind::Iban, "ES9121000418450200051332"),
            "<<IBAN_1>>"
        );
    }

    #[test]
    fn normaliza_iban_y_telefono() {
        let mut s = Sesion::new(Duration::from_secs(60));
        let a = s.seudonimo_para(Kind::Iban, "ES91 2100 0418 4502 0005 1332");
        let b = s.seudonimo_para(Kind::Iban, "es9121000418450200051332");
        assert_eq!(a, b);

        let c = s.seudonimo_para(Kind::Telefono, "+34 600 123 456");
        let d = s.seudonimo_para(Kind::Telefono, "600123456");
        assert_eq!(c, d);
    }

    #[test]
    fn conserva_formato_original_al_restaurar() {
        let mut s = Sesion::new(Duration::from_secs(60));
        let p = s.seudonimo_para(Kind::Iban, "ES91 2100 0418 4502 0005 1332");
        let pares: Vec<_> = s.pares().collect();
        assert_eq!(pares, vec![(p.as_str(), "ES91 2100 0418 4502 0005 1332")]);
    }

    #[test]
    fn realista_genera_valores_con_formato_valido() {
        use crate::config::ModoSeudonimo;
        let mut s = Sesion::con_modo(Duration::from_secs(60), ModoSeudonimo::Realista);

        let dni = s.seudonimo_para(Kind::Nif, "12345678Z");
        assert!(crate::detect::nif::dni_valido(&dni), "{dni}");

        let iban = s.seudonimo_para(Kind::Iban, "ES91 2100 0418 4502 0005 1332");
        assert!(crate::detect::iban::iban_valido(&iban), "{iban}");

        let tarjeta = s.seudonimo_para(Kind::Tarjeta, "4111111111111111");
        assert!(
            crate::detect::tarjeta::tarjeta_valida(&tarjeta),
            "{tarjeta}"
        );

        let ss = s.seudonimo_para(Kind::Ss, "281234567830");
        assert!(crate::detect::ss::ss_valido(&ss), "{ss}");

        let email = s.seudonimo_para(Kind::Email, "maria@example.com");
        assert!(email.ends_with("@ejemplo.invalid"), "{email}");

        let telefono = s.seudonimo_para(Kind::Telefono, "+34 600 123 456");
        assert!(telefono.starts_with("+34 555"), "{telefono}");

        let nombre = s.seudonimo_para(Kind::PersonaNombre, "María López");
        assert!(nombre.split_whitespace().count() >= 2, "{nombre}");
    }

    #[test]
    fn realista_no_colisiona_con_el_valor_real() {
        use crate::config::ModoSeudonimo;
        let candidato =
            crate::pseudonym::generar(Kind::Email, ModoSeudonimo::Realista, 1, "maria@example.com");
        let mut s = Sesion::con_modo(Duration::from_secs(60), ModoSeudonimo::Realista);
        let generado = s.seudonimo_para(Kind::Email, &candidato);
        assert_ne!(generado, candidato);
    }

    #[test]
    fn realista_restaura_el_formato_original() {
        use crate::config::ModoSeudonimo;
        let mut s = Sesion::con_modo(Duration::from_secs(60), ModoSeudonimo::Realista);
        let real = "ES91 2100 0418 4502 0005 1332";
        let p = s.seudonimo_para(Kind::Iban, real);
        assert_ne!(p, real);
        let pares: Vec<_> = s.pares().collect();
        assert_eq!(pares, vec![(p.as_str(), real)]);
    }

    #[test]
    fn expira_por_ttl() {
        let mut store = AlmacenSesiones::new(Duration::from_millis(1));
        store.obtener_o_crear("a");
        assert_eq!(store.len(), 1);
        std::thread::sleep(Duration::from_millis(5));
        store.obtener_o_crear("b");
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn el_barrido_limpia_sin_nuevas_peticiones() {
        let mut store = AlmacenSesiones::new(Duration::from_millis(1));
        store.obtener_o_crear("a");
        assert_eq!(store.len(), 1);
        std::thread::sleep(Duration::from_millis(5));
        store.limpiar_expiradas();
        assert_eq!(store.len(), 0);
    }
}
