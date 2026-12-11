//! Carga y validación de `config.toml`.
//!
//! El fichero se lee una sola vez al arrancar. Cualquier clave desconocida,
//! acción inválida o combinación prohibida impide arrancar (fallo cerrado).

use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::detect::Kind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accion {
    Seudonimo,
    Pasar,
    Bloquear,
}

impl Accion {
    pub fn as_str(self) -> &'static str {
        match self {
            Accion::Seudonimo => "seudonimo",
            Accion::Pasar => "pasar",
            Accion::Bloquear => "bloquear",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Proveedor {
    Anthropic,
    Openai,
}

impl Proveedor {
    pub fn as_str(self) -> &'static str {
        match self {
            Proveedor::Anthropic => "anthropic",
            Proveedor::Openai => "openai",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PoliticaImagen {
    Bloquear,
    Pasar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmailGenerico {
    Pasar,
    Seudonimo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModoSeudonimo {
    Etiqueta,
    Realista,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub servidor: Servidor,
    pub sesion: Sesion,
    pub politica: Politica,
    pub tipos: Tipos,
    pub seudonimos: Seudonimos,
    pub diccionarios: Diccionarios,
    pub ner: Ner,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Servidor {
    pub puerto: u16,
    pub upstream: String,
    pub proveedor: Proveedor,
    pub max_body_mb: u64,
    pub timeout_s: u64,
}

impl Default for Servidor {
    fn default() -> Self {
        Self {
            puerto: 8787,
            upstream: "https://api.anthropic.com".to_string(),
            proveedor: Proveedor::Anthropic,
            max_body_mb: 32,
            timeout_s: 300,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sesion {
    pub ttl_horas: u64,
}

impl Default for Sesion {
    fn default() -> Self {
        Self { ttl_horas: 8 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Politica {
    pub imagenes: PoliticaImagen,
    pub email_generico: EmailGenerico,
}

impl Default for Politica {
    fn default() -> Self {
        Self {
            imagenes: PoliticaImagen::Bloquear,
            email_generico: EmailGenerico::Pasar,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tipos {
    pub persona_nombre: Accion,
    pub email: Accion,
    pub telefono: Accion,
    pub direccion: Accion,
    pub nif: Accion,
    pub nie: Accion,
    pub iban: Accion,
    pub tarjeta: Accion,
    pub ss: Accion,
    pub matricula: Accion,
    pub cliente_final: Accion,
    pub autonomo: Accion,
    pub secreto: Accion,
    pub empresa: Accion,
    pub importe: Accion,
    pub fecha: Accion,
    pub url_publica: Accion,
}

impl Default for Tipos {
    fn default() -> Self {
        Self {
            persona_nombre: Accion::Seudonimo,
            email: Accion::Seudonimo,
            telefono: Accion::Seudonimo,
            direccion: Accion::Seudonimo,
            nif: Accion::Seudonimo,
            nie: Accion::Seudonimo,
            iban: Accion::Seudonimo,
            tarjeta: Accion::Seudonimo,
            ss: Accion::Seudonimo,
            matricula: Accion::Seudonimo,
            cliente_final: Accion::Seudonimo,
            autonomo: Accion::Seudonimo,
            secreto: Accion::Bloquear,
            empresa: Accion::Pasar,
            importe: Accion::Pasar,
            fecha: Accion::Pasar,
            url_publica: Accion::Pasar,
        }
    }
}

impl Tipos {
    pub fn accion(&self, kind: Kind) -> Accion {
        match kind {
            Kind::PersonaNombre => self.persona_nombre,
            Kind::Email => self.email,
            Kind::Telefono => self.telefono,
            Kind::Direccion => self.direccion,
            Kind::Nif => self.nif,
            Kind::Nie => self.nie,
            Kind::Iban => self.iban,
            Kind::Tarjeta => self.tarjeta,
            Kind::Ss => self.ss,
            Kind::Matricula => self.matricula,
            Kind::ClienteFinal => self.cliente_final,
            Kind::Autonomo => self.autonomo,
            Kind::Secreto => self.secreto,
            Kind::Cp => self.direccion,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Seudonimos {
    pub modo: ModoSeudonimo,
}

impl Default for Seudonimos {
    fn default() -> Self {
        Self {
            modo: ModoSeudonimo::Etiqueta,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Diccionarios {
    pub clientes_finales: Vec<String>,
    pub nombres: Vec<String>,
    pub apellidos: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ner {
    pub activo: bool,
    /// Ruta al modelo `.onnx`.
    pub modelo: String,
    /// Ruta al `tokenizer.json`.
    pub tokenizer: String,
    /// Ruta al `config.json` del modelo (contiene `id2label`).
    pub configuracion: String,
    /// Probabilidad mínima para aceptar una etiqueta.
    pub umbral: f32,
    /// Longitud fija de la ventana de inferencia (incluye tokens especiales).
    pub max_tokens: usize,
    /// Etiquetas del modelo que se anonimizan (p. ej. `["PER"]`).
    pub etiquetas: Vec<String>,
}

impl Default for Ner {
    fn default() -> Self {
        Self {
            activo: false,
            modelo: String::new(),
            tokenizer: String::new(),
            configuracion: String::new(),
            umbral: 0.5,
            max_tokens: 128,
            etiquetas: vec!["PER".to_string()],
        }
    }
}

#[derive(Debug)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let raw = fs::read_to_string(path)
            .map_err(|e| ConfigError(format!("no se puede leer {}: {e}", path.display())))?;
        let cfg: Config = toml::from_str(&raw)
            .map_err(|e| ConfigError(format!("configuración inválida: {e}")))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.servidor.puerto == 0 {
            return Err(ConfigError("servidor.puerto no puede ser 0".into()));
        }
        if self.servidor.max_body_mb == 0 {
            return Err(ConfigError(
                "servidor.max_body_mb debe ser mayor que 0".into(),
            ));
        }
        if self.servidor.timeout_s == 0 {
            return Err(ConfigError(
                "servidor.timeout_s debe ser mayor que 0".into(),
            ));
        }
        if self.sesion.ttl_horas == 0 {
            return Err(ConfigError("sesion.ttl_horas debe ser mayor que 0".into()));
        }
        let url = reqwest::Url::parse(&self.servidor.upstream)
            .map_err(|_| ConfigError("servidor.upstream no es una URL válida".into()))?;
        if url.scheme() != "http" && url.scheme() != "https" {
            return Err(ConfigError(
                "servidor.upstream debe usar http o https".into(),
            ));
        }
        if self.tipos.secreto == Accion::Pasar {
            return Err(ConfigError(
                "tipos.secreto = \"pasar\" está prohibido".into(),
            ));
        }
        if self.ner.activo {
            if !cfg!(feature = "ner") {
                return Err(ConfigError(
                    "ner.activo = true requiere compilar con --features ner".into(),
                ));
            }
            if self.ner.modelo.is_empty()
                || self.ner.tokenizer.is_empty()
                || self.ner.configuracion.is_empty()
            {
                return Err(ConfigError(
                    "ner.activo requiere modelo, tokenizer y configuracion".into(),
                ));
            }
            if !(0.0..=1.0).contains(&self.ner.umbral) || self.ner.umbral == 0.0 {
                return Err(ConfigError(
                    "ner.umbral debe estar entre 0 (exclusivo) y 1".into(),
                ));
            }
            if !(8..=512).contains(&self.ner.max_tokens) {
                return Err(ConfigError(
                    "ner.max_tokens debe estar entre 8 y 512".into(),
                ));
            }
            if self.ner.etiquetas.is_empty() {
                return Err(ConfigError(
                    "ner.etiquetas no puede estar vacío si ner.activo = true".into(),
                ));
            }
        }
        Ok(())
    }

    pub fn max_body_bytes(&self) -> usize {
        self.servidor.max_body_mb.saturating_mul(1024 * 1024) as usize
    }
}
