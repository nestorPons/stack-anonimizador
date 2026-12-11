use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, Request, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tower::ServiceExt;

use stack_anonimizador::config::Config;
use stack_anonimizador::proxy::{build_router, AppState};

#[derive(Clone, Default)]
struct Captura {
    cuerpos: Arc<Mutex<Vec<Value>>>,
    cabeceras: Arc<Mutex<Vec<HeaderMap>>>,
}

impl Captura {
    async fn peticiones(&self) -> usize {
        self.cuerpos.lock().await.len()
    }
}

async fn llm_falso(
    State(captura): State<Captura>,
    uri: Uri,
    cabeceras: HeaderMap,
    body: String,
) -> Response {
    let value: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    captura.cabeceras.lock().await.push(cabeceras);
    captura.cuerpos.lock().await.push(value.clone());

    let serializado = value.to_string();
    let seudonimo = extraer_seudonimo(&serializado);

    if value.get("stream").and_then(Value::as_bool) == Some(true) {
        let sse = if uri.path() == "/v1/chat/completions" {
            sse_openai(&seudonimo)
        } else if serializado.contains("TOOL") {
            sse_anthropic_herramienta(&seudonimo)
        } else {
            sse_anthropic_texto(&seudonimo)
        };
        return ([(CONTENT_TYPE, "text/event-stream")], sse).into_response();
    }

    axum::Json(json!({
        "id": "msg_falso",
        "type": "message",
        "role": "assistant",
        "content": [
            {"type": "text", "text": format!("He recibido {seudonimo}")},
            {"type": "tool_use", "id": "tool_1", "name": "guardar", "input": {"contacto": seudonimo}}
        ]
    }))
    .into_response()
}

fn extraer_seudonimo(serializado: &str) -> String {
    if let Some(inicio) = serializado.find("<<") {
        if let Some(fin) = serializado[inicio..].find(">>") {
            return serializado[inicio..inicio + fin + 2].to_string();
        }
    }
    if let Some(arroba) = serializado.find("@ejemplo.invalid") {
        let inicio = serializado[..arroba]
            .rfind(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '@')))
            .map(|i| i + 1)
            .unwrap_or(0);
        let fin = serializado[arroba..]
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '-' | '@')))
            .map(|i| arroba + i)
            .unwrap_or(serializado.len());
        return serializado[inicio..fin].to_string();
    }
    "<<SIN_DATOS>>".to_string()
}

fn sse_anthropic_texto(seudonimo: &str) -> String {
    let mitad = seudonimo.len() / 2;
    let (parte1, parte2) = seudonimo.split_at(mitad);
    let mut salida = String::new();
    salida.push_str("event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[]}}\n\n");
    salida.push_str("event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n");
    for fragmento in [format!("Hola {parte1}"), format!("{parte2}!")] {
        let evento = json!({
            "type": "content_block_delta",
            "index": 0,
            "delta": {"type": "text_delta", "text": fragmento}
        });
        salida.push_str(&format!("event: content_block_delta\ndata: {evento}\n\n"));
    }
    salida.push_str(
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
    );
    salida.push_str("event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n");
    salida
}

fn sse_anthropic_herramienta(seudonimo: &str) -> String {
    let mitad = seudonimo.len() / 2;
    let (parte1, parte2) = seudonimo.split_at(mitad);
    let mut salida = String::new();
    salida.push_str("event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"guardar\",\"input\":{}}}\n\n");
    for fragmento in [format!("{{\"email\":\"{parte1}"), format!("{parte2}\"}}")] {
        let evento = json!({
            "type": "content_block_delta",
            "index": 0,
            "delta": {"type": "input_json_delta", "partial_json": fragmento}
        });
        salida.push_str(&format!("event: content_block_delta\ndata: {evento}\n\n"));
    }
    salida.push_str(
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
    );
    salida.push_str("event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n");
    salida
}

fn sse_openai(seudonimo: &str) -> String {
    let mitad = seudonimo.len() / 2;
    let (parte1, parte2) = seudonimo.split_at(mitad);
    let mut salida = String::new();
    let plantilla = |delta: Value, finish: Value| {
        json!({
            "id": "chatcmpl-falso",
            "object": "chat.completion.chunk",
            "created": 1,
            "model": "gpt-falso",
            "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]
        })
    };
    salida.push_str(&format!(
        "data: {}\n\n",
        plantilla(json!({"role": "assistant"}), Value::Null)
    ));
    for fragmento in [format!("Hola {parte1}"), format!("{parte2}!")] {
        salida.push_str(&format!(
            "data: {}\n\n",
            plantilla(json!({"content": fragmento}), Value::Null)
        ));
    }
    salida.push_str(&format!(
        "data: {}\n\n",
        plantilla(json!({}), json!("stop"))
    ));
    salida.push_str("data: [DONE]\n\n");
    salida
}

async fn arrancar_llm_falso() -> (String, Captura) {
    let captura = Captura::default();
    let app = Router::new()
        .route("/v1/messages", post(llm_falso))
        .route("/v1/chat/completions", post(llm_falso))
        .with_state(captura.clone());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), captura)
}

fn config_con_upstream(upstream: &str) -> Config {
    let config: Config =
        toml::from_str(&format!("[servidor]\nupstream = \"{upstream}\"\n")).unwrap();
    config.validate().unwrap();
    config
}

async fn enviar_crudo(router: &Router, uri: &str, body: Value) -> (StatusCode, HeaderMap, String) {
    let request = Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/json")
        .header("x-anon-session", "sesion-stream")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&bytes).to_string())
}

fn partes_json(sse: &str) -> Vec<Value> {
    sse.lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .filter(|d| *d != "[DONE]")
        .filter_map(|d| serde_json::from_str(d).ok())
        .collect()
}

async fn enviar(router: &Router, body: Value) -> (StatusCode, HeaderMap, Value) {
    let request = Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header("content-type", "application/json")
        .header("authorization", "Bearer token-de-prueba")
        .header("x-anon-session", "sesion-test")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, value)
}

#[tokio::test]
async fn ida_y_vuelta_con_email_e_iban() {
    let (upstream, captura) = arrancar_llm_falso().await;
    let state = Arc::new(AppState::new(config_con_upstream(&upstream)).unwrap());
    let router = build_router(state);

    let (status, _, respuesta) = enviar(
        &router,
        json!({
            "model": "claude",
            "stream": false,
            "messages": [{
                "role": "user",
                "content": "Soy maria@example.com y mi IBAN es ES91 2100 0418 4502 0005 1332"
            }]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);

    let cuerpos = captura.cuerpos.lock().await;
    assert_eq!(cuerpos.len(), 1);
    let recibido = cuerpos[0].to_string();
    assert!(!recibido.contains("maria@example.com"));
    assert!(!recibido.contains("ES91 2100"));
    assert!(recibido.contains("<<EMAIL_1>>"));
    assert!(recibido.contains("<<IBAN_1>>"));

    let cabeceras = captura.cabeceras.lock().await;
    assert_eq!(
        cabeceras[0].get("authorization").unwrap(),
        "Bearer token-de-prueba"
    );
    assert!(cabeceras[0].get("x-anon-session").is_none());

    let texto = respuesta.to_string();
    assert_eq!(
        respuesta["content"][0]["text"],
        "He recibido maria@example.com"
    );
    assert_eq!(
        respuesta["content"][1]["input"]["contacto"],
        "maria@example.com"
    );
    assert!(!texto.contains("<<EMAIL_1>>"));
    assert!(!texto.contains("<<IBAN_1>>"));
}

#[tokio::test]
async fn secreto_devuelve_error_y_no_se_reenvia() {
    let (upstream, captura) = arrancar_llm_falso().await;
    let state = Arc::new(AppState::new(config_con_upstream(&upstream)).unwrap());
    let router = build_router(state);

    let (status, _, respuesta) = enviar(
        &router,
        json!({
            "model": "claude",
            "messages": [{"role": "user", "content": "password = \"hunter2hunter2\""}]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(respuesta["error"]["tipo_detectado"], "SECRETO");
    assert!(!respuesta.to_string().contains("hunter2"));
    assert_eq!(captura.peticiones().await, 0);
}

#[tokio::test]
async fn json_invalido_no_se_reenvia() {
    let (upstream, captura) = arrancar_llm_falso().await;
    let state = Arc::new(AppState::new(config_con_upstream(&upstream)).unwrap());
    let router = build_router(state);

    let request = Request::builder()
        .method("POST")
        .uri("/v1/messages")
        .header("content-type", "application/json")
        .body(Body::from("{esto no es json"))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(captura.peticiones().await, 0);
}

#[tokio::test]
async fn streaming_anthropic_restaura_texto() {
    let (upstream, _captura) = arrancar_llm_falso().await;
    let state = Arc::new(AppState::new(config_con_upstream(&upstream)).unwrap());
    let router = build_router(state);

    let (status, cabeceras, cuerpo) = enviar_crudo(
        &router,
        "/v1/messages",
        json!({
            "model": "claude",
            "stream": true,
            "messages": [{"role": "user", "content": "maria@example.com"}]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(cabeceras
        .get(CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("text/event-stream"));
    assert!(
        cuerpo.contains("Hola ") && cuerpo.contains("maria@example.com!"),
        "{cuerpo}"
    );
    assert!(!cuerpo.contains("<<EMAIL_1>>"));
}

#[tokio::test]
async fn streaming_anthropic_restaura_argumentos_de_herramienta() {
    let (upstream, _captura) = arrancar_llm_falso().await;
    let state = Arc::new(AppState::new(config_con_upstream(&upstream)).unwrap());
    let router = build_router(state);

    let (status, _, cuerpo) = enviar_crudo(
        &router,
        "/v1/messages",
        json!({
            "model": "claude",
            "stream": true,
            "messages": [{"role": "user", "content": "TOOL maria@example.com"}]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let argumentos: Vec<String> = partes_json(&cuerpo)
        .into_iter()
        .filter_map(|v| {
            (v["delta"]["type"] == "input_json_delta")
                .then(|| v["delta"]["partial_json"].as_str().map(str::to_string))
                .flatten()
        })
        .collect();
    assert_eq!(
        argumentos,
        vec!["{\"email\":\"maria@example.com\"}".to_string()],
        "{cuerpo}"
    );
    assert!(!cuerpo.contains("<<EMAIL_1>>"));
}

#[tokio::test]
async fn streaming_openai_restaura_texto() {
    let (upstream, _captura) = arrancar_llm_falso().await;
    let state = Arc::new(AppState::new(config_con_upstream(&upstream)).unwrap());
    let router = build_router(state);

    let (status, _, cuerpo) = enviar_crudo(
        &router,
        "/v1/chat/completions",
        json!({
            "model": "gpt",
            "stream": true,
            "messages": [{"role": "user", "content": "maria@example.com"}]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        cuerpo.contains("Hola ") && cuerpo.contains("maria@example.com!"),
        "{cuerpo}"
    );
    assert!(!cuerpo.contains("<<EMAIL_1>>"));
    assert!(cuerpo.contains("[DONE]"));
}

#[tokio::test]
async fn imagen_bloqueada_por_defecto() {
    let (upstream, captura) = arrancar_llm_falso().await;
    let state = Arc::new(AppState::new(config_con_upstream(&upstream)).unwrap());
    let router = build_router(state);

    let (status, _, respuesta) = enviar(
        &router,
        json!({
            "model": "claude",
            "messages": [{"role": "user", "content": [
                {"type": "image", "source": {"type": "base64", "data": "AAAA"}}
            ]}]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(respuesta["error"]["tipo_detectado"], "IMAGEN");
    assert_eq!(captura.peticiones().await, 0);
}

#[tokio::test]
async fn bloque_desconocido_no_se_reenvia() {
    let (upstream, captura) = arrancar_llm_falso().await;
    let state = Arc::new(AppState::new(config_con_upstream(&upstream)).unwrap());
    let router = build_router(state);

    let (status, _, _) = enviar(
        &router,
        json!({
            "model": "claude",
            "messages": [{"role": "user", "content": [
                {"type": "tipo_nuevo", "text": "hola"}
            ]}]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(captura.peticiones().await, 0);
}

#[tokio::test]
async fn coherencia_entre_peticiones_de_la_misma_sesion() {
    let (upstream, captura) = arrancar_llm_falso().await;
    let state = Arc::new(AppState::new(config_con_upstream(&upstream)).unwrap());
    let router = build_router(state);

    for _ in 0..2 {
        let (status, _, _) = enviar(
            &router,
            json!({
                "model": "claude",
                "messages": [{"role": "user", "content": "maria@example.com"}]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let cuerpos = captura.cuerpos.lock().await;
    assert_eq!(cuerpos.len(), 2);
    assert_eq!(cuerpos[0].to_string(), cuerpos[1].to_string());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stderr_del_binario_no_contiene_valores_reales() {
    let (upstream, _captura) = arrancar_llm_falso().await;

    // Se reserva un puerto libre para el binario real.
    let sonda = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let puerto = sonda.local_addr().unwrap().port();
    drop(sonda);

    let ruta_config =
        std::env::temp_dir().join(format!("anonimizador-test-{}.toml", std::process::id()));
    {
        let mut fichero = std::fs::File::create(&ruta_config).unwrap();
        write!(
            fichero,
            "[servidor]\npuerto = {puerto}\nupstream = \"{upstream}\"\n"
        )
        .unwrap();
    }

    let mut hijo = Command::new(env!("CARGO_BIN_EXE_anonimizador"))
        .arg("--config")
        .arg(&ruta_config)
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();

    let cliente = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{puerto}");
    let mut listo = false;
    for _ in 0..100 {
        if cliente.get(format!("{url}/health")).send().await.is_ok() {
            listo = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(listo, "el binario no arrancó a tiempo");

    let response = cliente
        .post(format!("{url}/v1/messages"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "model": "claude",
                "messages": [{
                    "role": "user",
                    "content": "maria@example.com y ES91 2100 0418 4502 0005 1332"
                }]
            })
            .to_string(),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Se cierra el proceso y se revisa todo lo que escribió por stderr.
    hijo.kill().ok();
    let salida = hijo.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&salida.stderr);
    assert!(!stderr.contains("maria@example.com"));
    assert!(!stderr.contains("ES91 2100"));
    assert!(stderr.contains("escuchando en"));

    std::fs::remove_file(&ruta_config).ok();
}

#[tokio::test]
async fn modo_realista_ida_y_vuelta() {
    let (upstream, captura) = arrancar_llm_falso().await;
    let config: Config = toml::from_str(&format!(
        "[servidor]\nupstream = \"{upstream}\"\n[seudonimos]\nmodo = \"realista\"\n"
    ))
    .unwrap();
    config.validate().unwrap();
    let state = Arc::new(AppState::new(config).unwrap());
    let router = build_router(state);

    let (status, _, respuesta) = enviar(
        &router,
        json!({
            "model": "claude",
            "messages": [{"role": "user", "content": "maria.lopez@example.com"}]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let cuerpos = captura.cuerpos.lock().await;
    let recibido = cuerpos[0].to_string();
    assert!(!recibido.contains("maria.lopez@example.com"));
    assert!(recibido.contains("@ejemplo.invalid"));
    assert_eq!(
        respuesta["content"][0]["text"],
        "He recibido maria.lopez@example.com"
    );
}

#[tokio::test]
async fn los_diccionarios_detectan_nombres() {
    let (upstream, captura) = arrancar_llm_falso().await;

    let base = std::env::temp_dir().join(format!("anonimizador-dic-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    let nombres = base.join("nombres.txt");
    let apellidos = base.join("apellidos.txt");
    std::fs::write(&nombres, "Juan\nMaria\n").unwrap();
    std::fs::write(&apellidos, "Perez\nLopez\n").unwrap();

    let config: Config = toml::from_str(&format!(
        "[servidor]\nupstream = \"{upstream}\"\n[diccionarios]\nnombres = [\"{}\"]\napellidos = [\"{}\"]\n",
        nombres.display(),
        apellidos.display()
    ))
    .unwrap();
    config.validate().unwrap();
    let state = Arc::new(AppState::new(config).unwrap());
    let router = build_router(state);

    let (status, _, respuesta) = enviar(
        &router,
        json!({
            "model": "claude",
            "messages": [{"role": "user", "content": "Reformas Juan Perez"}]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let cuerpos = captura.cuerpos.lock().await;
    let recibido = cuerpos[0].to_string();
    assert!(!recibido.contains("Juan Perez"));
    assert!(recibido.contains("<<PERSONA_1>>"));
    assert_eq!(respuesta["content"][0]["text"], "He recibido Juan Perez");

    std::fs::remove_dir_all(&base).ok();
}
