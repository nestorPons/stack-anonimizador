//! Servidor HTTP local: recibe del harness, anonimiza, reenvía al LLM y
//! restaura la respuesta (incluido streaming SSE).

use std::sync::Arc;
use std::time::Duration;

use axum::body::{to_bytes, Body, Bytes};
use axum::extract::{Request, State};
use axum::http::header::{CONTENT_ENCODING, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderName, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use tokio::sync::{mpsc, Mutex};
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;

use crate::config::{Config, Proveedor};
use crate::detect::Detectores;
use crate::providers::anthropic_stream::FlujoAnthropic;
use crate::providers::openai_stream::FlujoOpenai;
use crate::providers::sse::{serializar, EventoSse, LectorSse};
use crate::providers::{anthropic, openai, ErrorProveedor, Flujo};
use crate::restore::{restaurar_cuerpo_con, Restaurador};
use crate::session::AlmacenSesiones;

/// Cabecera que elige sesión y que nunca se reenvía al upstream.
pub const CABECERA_SESION: &str = "x-anon-session";
const ID_SESION_MAX: usize = 128;
const CAPACIDAD_STREAM: usize = 32;

pub struct AppState {
    pub config: Config,
    pub client: reqwest::Client,
    pub detectores: Detectores,
    pub sessions: Mutex<AlmacenSesiones>,
}

impl AppState {
    pub fn new(config: Config) -> Result<Self, String> {
        let detectores = Detectores::cargar(&config)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.servidor.timeout_s))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| format!("no se pudo crear el cliente HTTP: {e}"))?;
        let ttl = Duration::from_secs(config.sesion.ttl_horas.saturating_mul(3600));
        let modo = config.seudonimos.modo;
        Ok(Self {
            config,
            client,
            detectores,
            sessions: Mutex::new(AlmacenSesiones::con_modo(ttl, modo)),
        })
    }
}

pub fn build_router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .fallback(handler)
        .with_state(state)
}

/// Arranca el barrido periódico de sesiones expiradas. Sin él, una sesión
/// inactiva conservaría los valores reales en memoria hasta que llegase otra
/// petición.
pub fn iniciar_barrido(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    let intervalo = intervalo_barrido(state.config.sesion.ttl_horas);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(intervalo);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        tick.tick().await;
        loop {
            tick.tick().await;
            state.sessions.lock().await.limpiar_expiradas();
        }
    });
}

/// Un cuarto del TTL, acotado entre un segundo y cinco minutos.
fn intervalo_barrido(ttl_horas: u64) -> Duration {
    let ttl = Duration::from_secs(ttl_horas.saturating_mul(3600));
    (ttl / 4).clamp(Duration::from_secs(1), Duration::from_secs(300))
}

async fn health() -> &'static str {
    "ok"
}

struct ErrorProxy {
    status: StatusCode,
    mensaje: String,
    tipo: Option<String>,
}

impl ErrorProxy {
    fn new(status: StatusCode, mensaje: impl Into<String>) -> Self {
        Self {
            status,
            mensaje: mensaje.into(),
            tipo: None,
        }
    }
}

impl From<ErrorProveedor> for ErrorProxy {
    fn from(value: ErrorProveedor) -> Self {
        let tipo = value.codigo_tipo().map(str::to_string);
        Self {
            status: StatusCode::BAD_REQUEST,
            mensaje: value.to_string(),
            tipo,
        }
    }
}

async fn handler(State(state): State<Arc<AppState>>, req: Request) -> Response {
    match manejar(state, req).await {
        Ok(response) => response,
        Err(err) => respuesta_error(err),
    }
}

async fn manejar(state: Arc<AppState>, req: Request) -> Result<Response, ErrorProxy> {
    let (parts, body) = req.into_parts();

    let proveedor = match parts.uri.path() {
        "/v1/messages" => Proveedor::Anthropic,
        "/v1/chat/completions" => Proveedor::Openai,
        _ => {
            return Err(ErrorProxy::new(
                StatusCode::NOT_FOUND,
                "ruta no soportada por el anonimizador",
            ))
        }
    };

    if parts.method != Method::POST {
        return Err(ErrorProxy::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "solo se admite POST en las rutas del proveedor",
        ));
    }

    // Se copia el identificador de sesión antes de consumir las cabeceras.
    let id_sesion = parts
        .headers
        .get(CABECERA_SESION)
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() <= ID_SESION_MAX)
        .unwrap_or("default")
        .to_string();

    let cuerpo = to_bytes(body, state.config.max_body_bytes())
        .await
        .map_err(|_| {
            ErrorProxy::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "cuerpo de petición demasiado grande o ilegible",
            )
        })?;

    let mut json: Value = serde_json::from_slice(&cuerpo).map_err(|_| {
        ErrorProxy::new(
            StatusCode::BAD_REQUEST,
            "el cuerpo de la petición no es JSON válido",
        )
    })?;

    {
        let mut almacen = state.sessions.lock().await;
        let sesion = almacen.obtener_o_crear(&id_sesion);
        match proveedor {
            Proveedor::Anthropic => {
                anthropic::anonimizar_peticion(&mut json, &state.config, &state.detectores, sesion)?
            }
            Proveedor::Openai => {
                openai::anonimizar_peticion(&mut json, &state.config, &state.detectores, sesion)?
            }
        }
    }

    let es_stream = json.get("stream").and_then(Value::as_bool).unwrap_or(false);

    let cuerpo_anonimizado = serde_json::to_vec(&json).map_err(|_| {
        ErrorProxy::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "no se pudo serializar la petición anonimizada",
        )
    })?;

    let url = construir_url(&state.config.servidor.upstream, &parts);
    let mut builder = state
        .client
        .request(Method::POST, url)
        .body(cuerpo_anonimizado);

    for (nombre, valor) in parts.headers.iter() {
        if cabecera_peticion_prohibida(nombre) {
            continue;
        }
        builder = builder.header(nombre, valor);
    }

    let respuesta = builder.send().await.map_err(|e| {
        // El error de reqwest nunca contiene el cuerpo; sí puede contener la URL.
        eprintln!("error al contactar con el upstream: {e}");
        ErrorProxy::new(
            StatusCode::BAD_GATEWAY,
            "el proveedor no respondió correctamente",
        )
    })?;

    let status = respuesta.status();
    let cabeceras = respuesta.headers().clone();

    if cabeceras
        .get(CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| !v.eq_ignore_ascii_case("identity"))
    {
        return Err(ErrorProxy::new(
            StatusCode::BAD_GATEWAY,
            "el proveedor devolvió una respuesta comprimida no soportada",
        ));
    }

    let es_sse = cabeceras
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("text/event-stream"));

    let restaurador = snapshot_restaurador(&state, &id_sesion).await?;

    if es_sse && status.is_success() {
        if !es_stream {
            return Err(ErrorProxy::new(
                StatusCode::BAD_GATEWAY,
                "respuesta streaming inesperada: no se puede restaurar con seguridad",
            ));
        }

        let flujo: Box<dyn Flujo> = match proveedor {
            Proveedor::Anthropic => Box::new(FlujoAnthropic::new(restaurador)),
            Proveedor::Openai => Box::new(FlujoOpenai::new(restaurador)),
        };
        let cuerpo = cuerpo_stream(respuesta, flujo, proveedor);
        return construir_respuesta(status, cabeceras, cuerpo);
    }

    let cuerpo_respuesta = respuesta.bytes().await.map_err(|_| {
        ErrorProxy::new(
            StatusCode::BAD_GATEWAY,
            "no se pudo leer la respuesta del proveedor",
        )
    })?;
    let cuerpo_restaurado = restaurar_cuerpo_con(&cuerpo_respuesta, &restaurador);
    construir_respuesta(status, cabeceras, Body::from(cuerpo_restaurado))
}

async fn snapshot_restaurador(
    state: &AppState,
    id_sesion: &str,
) -> Result<Restaurador, ErrorProxy> {
    let almacen = state.sessions.lock().await;
    let sesion = almacen.obtener(id_sesion).ok_or_else(|| {
        ErrorProxy::new(
            StatusCode::BAD_GATEWAY,
            "la sesión de anonimización ya no está disponible",
        )
    })?;
    Ok(Restaurador::desde_sesion(sesion))
}

fn cuerpo_stream(
    respuesta: reqwest::Response,
    mut flujo: Box<dyn Flujo>,
    proveedor: Proveedor,
) -> Body {
    let (tx, rx) = mpsc::channel::<Result<Bytes, std::io::Error>>(CAPACIDAD_STREAM);

    tokio::spawn(async move {
        let mut lector = LectorSse::default();
        let mut stream = respuesta.bytes_stream();

        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(bytes) => {
                    for evento in lector.push(&bytes) {
                        if !procesar_evento(&mut flujo, evento, &tx, proveedor).await {
                            return;
                        }
                    }
                }
                Err(_) => {
                    enviar_error(&tx, proveedor, "error leyendo el stream del proveedor").await;
                    return;
                }
            }
        }

        if let Some(evento) = lector.finish() {
            if !procesar_evento(&mut flujo, evento, &tx, proveedor).await {
                return;
            }
        }

        match flujo.terminar() {
            Ok(eventos) => {
                for evento in eventos {
                    if tx.send(Ok(Bytes::from(serializar(&evento)))).await.is_err() {
                        return;
                    }
                }
            }
            Err(mensaje) => {
                enviar_error(&tx, proveedor, &mensaje).await;
            }
        }
    });

    Body::from_stream(ReceiverStream::new(rx))
}

async fn procesar_evento(
    flujo: &mut Box<dyn Flujo>,
    evento: EventoSse,
    tx: &mpsc::Sender<Result<Bytes, std::io::Error>>,
    proveedor: Proveedor,
) -> bool {
    match flujo.procesar(evento) {
        Ok(eventos) => {
            for evento in eventos {
                if tx.send(Ok(Bytes::from(serializar(&evento)))).await.is_err() {
                    return false;
                }
            }
            true
        }
        Err(mensaje) => {
            enviar_error(tx, proveedor, &mensaje).await;
            false
        }
    }
}

async fn enviar_error(
    tx: &mpsc::Sender<Result<Bytes, std::io::Error>>,
    proveedor: Proveedor,
    mensaje: &str,
) {
    let evento = match proveedor {
        Proveedor::Anthropic => EventoSse {
            evento: Some("error".into()),
            datos: json!({
                "type": "error",
                "error": {"type": "anon_error", "message": mensaje}
            })
            .to_string(),
        },
        Proveedor::Openai => EventoSse {
            evento: None,
            datos: json!({
                "error": {"type": "anon_error", "message": mensaje}
            })
            .to_string(),
        },
    };
    let _ = tx.send(Ok(Bytes::from(serializar(&evento)))).await;
}

fn construir_respuesta(
    status: StatusCode,
    cabeceras: HeaderMap,
    cuerpo: Body,
) -> Result<Response, ErrorProxy> {
    let mut builder = Response::builder().status(status);
    for (nombre, valor) in cabeceras.iter() {
        if cabecera_respuesta_prohibida(nombre) {
            continue;
        }
        builder = builder.header(nombre, valor);
    }
    builder
        .body(cuerpo)
        .map_err(|_| ErrorProxy::new(StatusCode::INTERNAL_SERVER_ERROR, "respuesta inválida"))
}

fn construir_url(upstream: &str, parts: &axum::http::request::Parts) -> String {
    let base = upstream.trim_end_matches('/');
    match parts.uri.query() {
        Some(query) => format!("{base}{}?{query}", parts.uri.path()),
        None => format!("{base}{}", parts.uri.path()),
    }
}

fn cabecera_peticion_prohibida(nombre: &HeaderName) -> bool {
    matches!(
        nombre.as_str(),
        "host"
            | "content-length"
            | "accept-encoding"
            | "connection"
            | "keep-alive"
            | "proxy-connection"
            | "transfer-encoding"
            | "te"
            | "trailer"
            | "upgrade"
            | "expect"
            | CABECERA_SESION
    )
}

fn cabecera_respuesta_prohibida(nombre: &HeaderName) -> bool {
    matches!(
        nombre.as_str(),
        "content-length"
            | "transfer-encoding"
            | "connection"
            | "keep-alive"
            | "proxy-connection"
            | "content-encoding"
            | "te"
            | "trailer"
            | "upgrade"
    )
}

fn respuesta_error(err: ErrorProxy) -> Response {
    let mut error = json!({
        "type": "error",
        "error": {
            "type": "anon_error",
            "message": err.mensaje,
        }
    });
    if let Some(tipo) = err.tipo {
        error["error"]["tipo_detectado"] = json!(tipo);
    }

    let cuerpo = serde_json::to_vec(&error).unwrap_or_default();
    (err.status, [(CONTENT_TYPE, "application/json")], cuerpo).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_barrido_nunca_es_mas_lento_que_cinco_minutos() {
        assert_eq!(intervalo_barrido(1), Duration::from_secs(300));
        assert_eq!(intervalo_barrido(8), Duration::from_secs(300));
        assert_eq!(intervalo_barrido(100), Duration::from_secs(300));
    }
}
