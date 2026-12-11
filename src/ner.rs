//! NER local opcional (feature `ner`).
//!
//! Clasificación de tokens sobre un modelo ONNX externo. La capa **solo añade
//! tramos**: no sustituye ni elimina lo que detectan regex, checksums o
//! diccionarios. Si el modelo no carga o la inferencia falla, se devuelve error
//! y la petición no sale (fallo cerrado).
//!
//! El modelo, el tokenizer y el `config.json` no se versionan; se descargan con
//! `scripts/descargar-modelo-ner.sh`.

use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokenizers::Tokenizer;
use tract_onnx::prelude::tract_ndarray::{Array2, ArrayViewD, Axis};
use tract_onnx::prelude::*;

use crate::config::Config;
use crate::detect::{Kind, Span};

type Plan = TypedSimplePlan;
type ClaveCache = (u64, u64);
type EntradaCache = (usize, Vec<Span>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Campo {
    Ids,
    Mascara,
    Tipos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bio {
    O,
    B(Kind),
    I(Kind),
}

#[derive(Debug, Clone, Copy)]
struct Etiqueta {
    kind: Kind,
    continuacion: bool,
}

pub struct Ner {
    plan: Arc<Plan>,
    tokenizer: Tokenizer,
    campos: Vec<Campo>,
    /// Por índice de etiqueta del modelo: `Some` si se anonimiza.
    etiquetas: Vec<Option<Etiqueta>>,
    umbral: f32,
    max_tokens: usize,
    /// Tokens especiales del tokenizer (`[CLS]`/`[SEP]` o `<s>`/`</s>`).
    especiales: Vec<i64>,
    /// Caché por huella de texto: el prompt de sistema y el historial se
    /// repiten en cada petición y no hace falta reinferirlos.
    cache: Mutex<HashMap<ClaveCache, EntradaCache>>,
}

const CACHE_MAX: usize = 256;

fn huella(texto: &str) -> (u64, u64) {
    let mut a = std::collections::hash_map::DefaultHasher::new();
    texto.hash(&mut a);
    let mut b = std::collections::hash_map::DefaultHasher::new();
    0x9E37_79B9_7F4A_7C15u64.hash(&mut b);
    texto.hash(&mut b);
    (a.finish(), b.finish())
}

impl Ner {
    pub fn cargar(cfg: &Config) -> Result<Self, String> {
        let tokenizer = Tokenizer::from_file(&cfg.ner.tokenizer)
            .map_err(|_| "NER: no se pudo cargar el tokenizer".to_string())?;

        let modelo = tract_onnx::onnx()
            .model_for_path(&cfg.ner.modelo)
            .map_err(|e| format!("NER: no se pudo leer el modelo ({e})"))?;

        let campos: Vec<Campo> = modelo
            .inputs
            .iter()
            .map(|salida| {
                let nombre = modelo.nodes[salida.node].name.to_ascii_lowercase();
                if nombre.contains("attention") {
                    Campo::Mascara
                } else if nombre.contains("token_type") {
                    Campo::Tipos
                } else {
                    Campo::Ids
                }
            })
            .collect();

        let plan = modelo
            .into_optimized()
            .and_then(|m| m.into_runnable())
            .map_err(|e| format!("NER: no se pudo preparar el modelo ({e})"))?;

        let etiquetas = cargar_etiquetas(Path::new(&cfg.ner.configuracion), &cfg.ner.etiquetas)?;

        let especiales = tokenizer
            .encode("", true)
            .map(|e| e.get_ids().iter().map(|&i| i as i64).collect())
            .map_err(|_| "NER: no se pudieron obtener los tokens especiales".to_string())?;

        Ok(Self {
            plan,
            tokenizer,
            campos,
            etiquetas,
            umbral: cfg.ner.umbral,
            max_tokens: cfg.ner.max_tokens,
            especiales,
            cache: Mutex::new(HashMap::new()),
        })
    }

    /// Devuelve los tramos detectados. Solo añade; el llamador resuelve solapes.
    pub fn detectar(&self, texto: &str) -> Result<Vec<Span>, String> {
        if texto.trim().is_empty() {
            return Ok(Vec::new());
        }

        let clave = huella(texto);
        if let Some((longitud, spans)) = self.cache.lock().ok().and_then(|c| c.get(&clave).cloned())
        {
            if longitud == texto.len() {
                return Ok(spans);
            }
        }

        let spans = self.detectar_sin_cache(texto)?;
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= CACHE_MAX {
                cache.clear();
            }
            cache.insert(clave, (texto.len(), spans.clone()));
        }
        Ok(spans)
    }

    fn detectar_sin_cache(&self, texto: &str) -> Result<Vec<Span>, String> {
        let enc = self
            .tokenizer
            .encode(texto, false)
            .map_err(|_| "NER: fallo al tokenizar".to_string())?;

        let ids = enc.get_ids();
        let utiles: Vec<(i64, (usize, usize))> = enc
            .get_offsets()
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, (inicio, fin))| {
                fin > inicio
                    && *inicio < texto.len()
                    && *fin <= texto.len()
                    && texto.is_char_boundary(*inicio)
                    && texto.is_char_boundary(*fin)
            })
            .map(|(i, off)| (ids[i] as i64, off))
            .collect();
        if utiles.is_empty() {
            return Ok(Vec::new());
        }

        // Cada ventana lleva los tokens especiales del modelo en los extremos.
        let paso = self
            .max_tokens
            .saturating_sub(self.especiales.len().max(2))
            .max(1);
        let mut spans = Vec::new();
        for ventana in utiles.chunks(paso) {
            let ids_ventana: Vec<i64> = ventana.iter().map(|(id, _)| *id).collect();
            let offs_ventana: Vec<(usize, usize)> = ventana.iter().map(|(_, off)| *off).collect();
            spans.extend(self.inferir(&ids_ventana, &offs_ventana)?);
        }

        Ok(fusionar(texto, spans))
    }

    fn inferir(&self, ids_texto: &[i64], offsets: &[(usize, usize)]) -> Result<Vec<Span>, String> {
        let mut ids: Vec<i64> = Vec::with_capacity(ids_texto.len() + 2);
        if let Some(&inicio) = self.especiales.first() {
            ids.push(inicio);
        }
        ids.extend_from_slice(ids_texto);
        if self.especiales.len() > 1 {
            ids.push(*self.especiales.last().expect("no vacío"));
        }

        if ids.len() > self.max_tokens {
            ids.truncate(self.max_tokens);
        }
        let reales = ids.len();
        ids.resize(self.max_tokens, 0);

        let mut mascara = vec![0i64; self.max_tokens];
        mascara[..reales].fill(1);
        let tipos = vec![0i64; self.max_tokens];

        let entradas: TVec<TValue> = self
            .campos
            .iter()
            .map(|campo| {
                let datos = match campo {
                    Campo::Ids => &ids,
                    Campo::Mascara => &mascara,
                    Campo::Tipos => &tipos,
                };
                tensor(datos, self.max_tokens)
            })
            .collect();

        let salida = self
            .plan
            .run(entradas)
            .map_err(|_| "NER: fallo en la inferencia".to_string())?;
        let logits = salida[0]
            .to_plain_array_view::<f32>()
            .map_err(|_| "NER: salida inesperada del modelo".to_string())?;

        let prefijo = usize::from(!self.especiales.is_empty());
        let mut tokens: Vec<(usize, usize, Bio)> = Vec::with_capacity(offsets.len());
        for (i, (inicio, fin)) in offsets.iter().copied().enumerate() {
            let posicion = i + prefijo;
            if posicion >= logits.shape()[1] || fin <= inicio {
                continue;
            }
            let fila = logits.index_axis(Axis(1), posicion);
            let (indice, logit) = argmax(&fila);
            let bio = match self.etiquetas.get(indice).copied().flatten() {
                Some(etiqueta) if probabilidad(&fila, logit) >= self.umbral => {
                    if etiqueta.continuacion {
                        Bio::I(etiqueta.kind)
                    } else {
                        Bio::B(etiqueta.kind)
                    }
                }
                _ => Bio::O,
            };
            tokens.push((inicio, fin, bio));
        }

        Ok(agrupar(&tokens))
    }
}

fn tensor(datos: &[i64], max_tokens: usize) -> TValue {
    Array2::from_shape_vec((1, max_tokens), datos.to_vec())
        .expect("forma constante")
        .into_tensor()
        .into()
}

fn argmax(fila: &ArrayViewD<f32>) -> (usize, f32) {
    fila.iter()
        .enumerate()
        .fold((0, f32::MIN), |(mejor, valor), (i, &v)| {
            if v > valor {
                (i, v)
            } else {
                (mejor, valor)
            }
        })
}

fn probabilidad(fila: &ArrayViewD<f32>, logit: f32) -> f32 {
    let maximo = fila.iter().copied().fold(f32::MIN, f32::max);
    let suma: f32 = fila.iter().map(|v| (v - maximo).exp()).sum();
    if suma > 0.0 {
        (logit - maximo).exp() / suma
    } else {
        0.0
    }
}

/// Agrupa una secuencia BIO en tramos. Un `I-` sin `B-` previo se trata como
/// inicio (los umbrales pueden descartar el `B-`).
fn agrupar(tokens: &[(usize, usize, Bio)]) -> Vec<Span> {
    let mut salida = Vec::new();
    let mut abierta: Option<(usize, usize, Kind)> = None;

    for &(inicio, fin, bio) in tokens {
        match bio {
            Bio::O => {
                if let Some((a, b, kind)) = abierta.take() {
                    salida.push(Span::new(a, b, kind));
                }
            }
            Bio::B(kind) => {
                if let Some((a, b, anterior)) = abierta.take() {
                    salida.push(Span::new(a, b, anterior));
                }
                abierta = Some((inicio, fin, kind));
            }
            Bio::I(kind) => match abierta {
                Some((a, _, anterior)) if anterior == kind => {
                    abierta = Some((a, fin, kind));
                }
                _ => {
                    if let Some((a, b, anterior)) = abierta.take() {
                        salida.push(Span::new(a, b, anterior));
                    }
                    abierta = Some((inicio, fin, kind));
                }
            },
        }
    }
    if let Some((a, b, kind)) = abierta {
        salida.push(Span::new(a, b, kind));
    }
    salida
}

/// Recorta puntuación y espacios en los bordes y une tramos contiguos del mismo
/// tipo separados solo por espacios.
fn fusionar(texto: &str, mut spans: Vec<Span>) -> Vec<Span> {
    for span in &mut spans {
        let mut inicio = span.start;
        let mut fin = span.end;
        while inicio < fin {
            let c = texto[inicio..].chars().next().unwrap_or(' ');
            if c.is_whitespace() || c.is_ascii_punctuation() {
                inicio += c.len_utf8();
            } else {
                break;
            }
        }
        while fin > inicio {
            let c = texto[..fin].chars().next_back().unwrap_or(' ');
            if c.is_whitespace() || c.is_ascii_punctuation() {
                fin -= c.len_utf8();
            } else {
                break;
            }
        }
        span.start = inicio;
        span.end = fin;
    }

    spans.retain(|s| s.end > s.start);
    spans.sort_by_key(|s| (s.start, s.end));

    let mut unidos: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        match unidos.last_mut() {
            Some(previo)
                if previo.kind == span.kind
                    && span.start >= previo.end
                    && texto[previo.end..span.start]
                        .chars()
                        .all(char::is_whitespace) =>
            {
                previo.end = span.end;
            }
            _ => unidos.push(span),
        }
    }
    unidos
}

fn cargar_etiquetas(ruta: &Path, permitidas: &[String]) -> Result<Vec<Option<Etiqueta>>, String> {
    let bruto = fs::read_to_string(ruta)
        .map_err(|_| "NER: no se pudo leer el config.json del modelo".to_string())?;
    let json: Value = serde_json::from_str(&bruto)
        .map_err(|_| "NER: config.json del modelo no válido".to_string())?;
    let id2label = json
        .get("id2label")
        .and_then(Value::as_object)
        .ok_or_else(|| "NER: config.json sin id2label".to_string())?;

    let mut etiquetas = vec![None; id2label.len()];
    for (id, nombre) in id2label {
        let indice: usize = id
            .parse()
            .map_err(|_| "NER: id de etiqueta no numérico".to_string())?;
        let nombre = nombre.as_str().unwrap_or("");
        let base = nombre
            .strip_prefix("B-")
            .or_else(|| nombre.strip_prefix("I-"))
            .unwrap_or(nombre);
        if !permitidas.iter().any(|p| p.eq_ignore_ascii_case(base)) {
            continue;
        }
        if let Some(kind) = kind_de(base) {
            etiquetas[indice] = Some(Etiqueta {
                kind,
                continuacion: nombre.starts_with("I-"),
            });
        }
    }
    Ok(etiquetas)
}

fn kind_de(etiqueta: &str) -> Option<Kind> {
    match etiqueta {
        "PER" | "PERSON_NAME" => Some(Kind::PersonaNombre),
        "LOC" | "ADDRESS_ES" => Some(Kind::Direccion),
        "EMAIL" => Some(Kind::Email),
        "PHONE_ES" | "PHONE" => Some(Kind::Telefono),
        "DNI" | "NIF" | "CIF" => Some(Kind::Nif),
        "NIE" => Some(Kind::Nie),
        "IBAN_ES" | "IBAN" => Some(Kind::Iban),
        "NUSS" => Some(Kind::Ss),
        "VEHICLE_PLATE_ES" => Some(Kind::Matricula),
        "CREDIT_CARD" => Some(Kind::Tarjeta),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agrupa_bio_con_subtokens() {
        let tokens = vec![
            (0, 5, Bio::B(Kind::PersonaNombre)),
            (6, 8, Bio::I(Kind::PersonaNombre)),
            (8, 11, Bio::I(Kind::PersonaNombre)),
            (12, 18, Bio::O),
        ];
        assert_eq!(
            agrupar(&tokens),
            vec![Span::new(0, 11, Kind::PersonaNombre)]
        );
    }

    #[test]
    fn una_i_sin_b_inicia_tramo() {
        let tokens = vec![(0, 5, Bio::I(Kind::PersonaNombre))];
        assert_eq!(agrupar(&tokens), vec![Span::new(0, 5, Kind::PersonaNombre)]);
    }

    #[test]
    fn no_mezcla_tipos_distintos() {
        let tokens = vec![
            (0, 5, Bio::B(Kind::PersonaNombre)),
            (5, 10, Bio::B(Kind::Direccion)),
        ];
        assert_eq!(
            agrupar(&tokens),
            vec![
                Span::new(0, 5, Kind::PersonaNombre),
                Span::new(5, 10, Kind::Direccion)
            ]
        );
    }

    #[test]
    fn recorta_puntuacion_en_los_bordes() {
        let spans = vec![Span::new(3, 9, Kind::PersonaNombre)];
        let texto = "xx Maria, y";
        assert_eq!(
            fusionar(texto, spans),
            vec![Span::new(3, 8, Kind::PersonaNombre)]
        );
    }

    #[test]
    fn une_tramos_separados_solo_por_espacios() {
        let spans = vec![
            Span::new(3, 8, Kind::PersonaNombre),
            Span::new(10, 15, Kind::PersonaNombre),
        ];
        let texto = "xx Maria  Lopez y";
        assert_eq!(
            fusionar(texto, spans),
            vec![Span::new(3, 15, Kind::PersonaNombre)]
        );
    }
}
