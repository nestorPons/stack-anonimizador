//! Parseo específico de cada API de proveedor.

pub mod anthropic;
pub mod anthropic_stream;
pub mod openai;
pub mod openai_stream;
pub mod sse;

use crate::detect::Kind;
use sse::EventoSse;

/// Transformador de un stream SSE con restauración de seudónimos.
pub trait Flujo: Send {
    fn procesar(&mut self, evento: EventoSse) -> Result<Vec<EventoSse>, String>;
    fn terminar(&mut self) -> Result<Vec<EventoSse>, String>;
}

impl Flujo for anthropic_stream::FlujoAnthropic {
    fn procesar(&mut self, evento: EventoSse) -> Result<Vec<EventoSse>, String> {
        anthropic_stream::FlujoAnthropic::procesar(self, evento)
    }

    fn terminar(&mut self) -> Result<Vec<EventoSse>, String> {
        anthropic_stream::FlujoAnthropic::terminar(self)
    }
}

impl Flujo for openai_stream::FlujoOpenai {
    fn procesar(&mut self, evento: EventoSse) -> Result<Vec<EventoSse>, String> {
        openai_stream::FlujoOpenai::procesar(self, evento)
    }

    fn terminar(&mut self) -> Result<Vec<EventoSse>, String> {
        openai_stream::FlujoOpenai::terminar(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorProveedor {
    /// La política dice `bloquear` para este tipo.
    Bloqueado(Kind),
    /// Imagen (o documento binario) bloqueado por política.
    ImagenBloqueada,
    /// El cuerpo no tiene la forma esperada: no se reenvía nada.
    Cerrado(String),
}

impl ErrorProveedor {
    pub fn codigo_tipo(&self) -> Option<&'static str> {
        match self {
            ErrorProveedor::Bloqueado(kind) => Some(kind.code()),
            ErrorProveedor::ImagenBloqueada => Some("IMAGEN"),
            ErrorProveedor::Cerrado(_) => None,
        }
    }
}

impl std::fmt::Display for ErrorProveedor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorProveedor::Bloqueado(kind) => {
                write!(
                    f,
                    "contenido bloqueado por política (tipo: {})",
                    kind.code()
                )
            }
            ErrorProveedor::ImagenBloqueada => {
                write!(
                    f,
                    "imagen o documento binario bloqueado por política (politica.imagenes)"
                )
            }
            ErrorProveedor::Cerrado(msg) => write!(f, "petición no procesable: {msg}"),
        }
    }
}

pub(crate) fn cerrado(msg: impl Into<String>) -> ErrorProveedor {
    ErrorProveedor::Cerrado(msg.into())
}
