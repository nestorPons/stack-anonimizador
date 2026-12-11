//! Diccionarios locales (Aho-Corasick) para clientes finales y nombres.

use std::fs;

use aho_corasick::{AhoCorasick, MatchKind};

use super::{Kind, Span};
use crate::config::Config;

pub struct Diccionarios {
    clientes: Option<AhoCorasick>,
    nombres: Option<AhoCorasick>,
    apellidos: Option<AhoCorasick>,
}

impl Diccionarios {
    pub fn cargar(cfg: &Config) -> Result<Self, String> {
        Ok(Self {
            clientes: construir(&cfg.diccionarios.clientes_finales)?,
            nombres: construir(&cfg.diccionarios.nombres)?,
            apellidos: construir(&cfg.diccionarios.apellidos)?,
        })
    }

    #[cfg(test)]
    fn desde_listas(clientes: &[&str], nombres: &[&str], apellidos: &[&str]) -> Self {
        Self {
            clientes: construir_desde_iter(clientes.iter().map(|s| s.to_string())),
            nombres: construir_desde_iter(nombres.iter().map(|s| s.to_string())),
            apellidos: construir_desde_iter(apellidos.iter().map(|s| s.to_string())),
        }
    }

    pub fn detectar(&self, text: &str) -> Vec<Span> {
        if self.clientes.is_none() && self.nombres.is_none() && self.apellidos.is_none() {
            return Vec::new();
        }

        let (normalizado, mapa) = normalizar_con_mapa(text);
        let mut salida = Vec::new();

        if let Some(ac) = &self.clientes {
            for m in ac.find_iter(&normalizado) {
                let (inicio, fin) = (mapa[m.start()], mapa[m.end()]);
                if limites(text, inicio, fin) {
                    salida.push(Span::new(inicio, fin, Kind::ClienteFinal));
                }
            }
        }

        let mut coincidencias = Vec::new();
        for ac in [&self.nombres, &self.apellidos].into_iter().flatten() {
            for m in ac.find_iter(&normalizado) {
                let (inicio, fin) = (mapa[m.start()], mapa[m.end()]);
                if limites(text, inicio, fin) {
                    coincidencias.push((inicio, fin));
                }
            }
        }
        coincidencias.sort_unstable();
        coincidencias.dedup();

        let mut grupos: Vec<(usize, usize)> = Vec::new();
        for (inicio, fin) in coincidencias {
            if let Some(ultimo) = grupos.last_mut() {
                if inicio >= ultimo.1 && es_separador(&text[ultimo.1..inicio]) {
                    ultimo.1 = fin;
                    continue;
                }
                if inicio < ultimo.1 && fin > ultimo.1 {
                    ultimo.1 = fin;
                    continue;
                }
            }
            grupos.push((inicio, fin));
        }

        for (inicio, fin) in grupos {
            if !forma_juridica_despues(text, fin) {
                salida.push(Span::new(inicio, fin, Kind::PersonaNombre));
            }
        }

        salida
    }
}

fn construir(paths: &[String]) -> Result<Option<AhoCorasick>, String> {
    let mut palabras = Vec::new();
    for ruta in paths {
        let contenido = fs::read_to_string(ruta)
            .map_err(|e| format!("no se puede leer el diccionario {ruta}: {e}"))?;
        for linea in contenido.lines() {
            let linea = linea.trim();
            if linea.is_empty() || linea.starts_with('#') {
                continue;
            }
            palabras.push(linea.to_string());
        }
    }
    if palabras.is_empty() {
        return Ok(None);
    }
    construir_desde_iter(palabras)
        .map(Some)
        .ok_or_else(|| "no se pudo construir el diccionario".to_string())
}

fn construir_desde_iter<I>(palabras: I) -> Option<AhoCorasick>
where
    I: IntoIterator<Item = String>,
{
    let patrones: Vec<String> = palabras
        .into_iter()
        .map(|p| normalizar(&p))
        .filter(|p| !p.is_empty())
        .collect();
    if patrones.is_empty() {
        return None;
    }
    AhoCorasick::builder()
        .match_kind(MatchKind::LeftmostLongest)
        .build(patrones)
        .ok()
}

pub(crate) fn normalizar(texto: &str) -> String {
    texto
        .chars()
        .flat_map(|c| c.to_lowercase())
        .map(sin_tilde)
        .collect()
}

fn sin_tilde(c: char) -> char {
    match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        _ => c,
    }
}

/// Normaliza y devuelve un mapa de fronteras del texto normalizado al original.
fn normalizar_con_mapa(texto: &str) -> (String, Vec<usize>) {
    let mut salida = String::with_capacity(texto.len());
    let mut mapa = vec![0usize];

    for (inicio_original, ch) in texto.char_indices() {
        let fin_original = inicio_original + ch.len_utf8();
        let normalizado: String = ch.to_lowercase().map(sin_tilde).collect();
        if normalizado.is_empty() {
            continue;
        }
        let inicio_norm = salida.len();
        salida.push_str(&normalizado);
        let fin_norm = salida.len();

        if mapa.len() < fin_norm + 1 {
            mapa.resize(fin_norm + 1, inicio_original);
        }
        for valor in mapa.iter_mut().take(fin_norm).skip(inicio_norm + 1) {
            *valor = inicio_original;
        }
        mapa[inicio_norm] = inicio_original;
        mapa[fin_norm] = fin_original;
    }

    (salida, mapa)
}

fn limites(text: &str, inicio: usize, fin: usize) -> bool {
    let antes = text[..inicio].chars().next_back();
    let despues = text[fin..].chars().next();
    !antes.is_some_and(|c| c.is_alphanumeric()) && !despues.is_some_and(|c| c.is_alphanumeric())
}

fn es_separador(gap: &str) -> bool {
    if gap.is_empty() {
        return true;
    }
    if !gap.starts_with(char::is_whitespace) || !gap.ends_with(char::is_whitespace) {
        return false;
    }
    let palabras: Vec<String> = gap.split_whitespace().map(normalizar).collect();
    palabras.len() <= 2
        && palabras.iter().all(|p| {
            matches!(
                p.as_str(),
                "de" | "del"
                    | "la"
                    | "las"
                    | "los"
                    | "van"
                    | "von"
                    | "da"
                    | "dos"
                    | "san"
                    | "santa"
            )
        })
}

fn forma_juridica_despues(texto: &str, fin: usize) -> bool {
    let resto = texto[fin..]
        .trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .to_uppercase();
    const FORMAS: &[&str] = &[
        "S.L.U.",
        "S.A.U.",
        "S.L.",
        "S.A.",
        "S.C.",
        "S.COOP.",
        "S. COOP.",
        "S.L.N.E.",
        "SOCIEDAD LIMITADA",
        "SOCIEDAD ANONIMA",
        "C.B.",
        "SLU",
        "SL",
        "SAU",
        "SA",
        "SC",
        "CB",
    ];
    FORMAS.iter().any(|forma| {
        resto
            .strip_prefix(forma)
            .is_some_and(|despues| despues.chars().next().is_none_or(|c| !c.is_alphanumeric()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_nombre_completo_y_lo_une() {
        let d = Diccionarios::desde_listas(&[], &["juan", "maría"], &["pérez", "lópez"]);
        let text = "Habla con Juan Pérez.";
        let spans = d.detectar(text);
        assert_eq!(spans.len(), 1);
        assert_eq!(&text[spans[0].start..spans[0].end], "Juan Pérez");
        assert_eq!(spans[0].kind, Kind::PersonaNombre);
    }

    #[test]
    fn une_particulas() {
        let d = Diccionarios::desde_listas(&[], &["maría"], &["lópez", "de la vega"]);
        let text = "María López de la Vega";
        let spans = d.detectar(text);
        assert_eq!(&text[spans[0].start..spans[0].end], text);
    }

    #[test]
    fn una_sociedad_pasa() {
        let d = Diccionarios::desde_listas(&[], &["juan"], &["pérez"]);
        assert!(d.detectar("Juan Pérez S.L.").is_empty());
        assert!(d.detectar("Juan Pérez, S.A.").is_empty());
    }

    #[test]
    fn un_autonomo_se_anonimiza() {
        let d = Diccionarios::desde_listas(&[], &["juan"], &["pérez"]);
        assert_eq!(d.detectar("Reformas Juan Pérez").len(), 1);
    }

    #[test]
    fn no_detecta_dentro_de_palabras() {
        let d = Diccionarios::desde_listas(&[], &["ana"], &[]);
        assert!(d.detectar("Anabel").is_empty());
        assert_eq!(d.detectar("Ana").len(), 1);
    }

    #[test]
    fn detecta_cliente_final() {
        let d = Diccionarios::desde_listas(&["acme"], &[], &[]);
        let text = "Pedido de ACME.";
        let spans = d.detectar(text);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].kind, Kind::ClienteFinal);
    }

    #[test]
    fn acentos_no_rompen() {
        let d = Diccionarios::desde_listas(&[], &["jose"], &["gomez"]);
        assert_eq!(d.detectar("José Gómez").len(), 1);
    }
}
