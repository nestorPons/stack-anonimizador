//! Prueba de extremo a extremo contra el **binario real**: se arranca el
//! proceso, se le apunta a un upstream falso y se comprueba ida y vuelta por
//! HTTP (texto, streaming y `tool_use`).
//!
//! A diferencia de `tests/proxy.rs`, aquí se ejercita el binario completo:
//! parseo de argumentos, carga de configuración, bind en `127.0.0.1`, cliente
//! HTTP y cierre del proceso.

use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Router;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

#[derive(Clone, Default)]
struct Upstream {
    cuerpos: Arc<Mutex<Vec<String>>>,
}

async fn atender(State(upstream): State<Upstream>, body: String) -> Response {
    upstream.cuerpos.lock().await.push(body.clone());

    let valor: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let seudonimo = extraer_seudonimo(&body);
    let es_stream = valor.get("stream").and_then(Value::as_bool) == Some(true);

    if es_stream {
        let sse = sse_texto(&seudonimo);
        // Trozos pequeños: obliga a restaurar con el seudónimo partido entre
        // chunks HTTP, no solo entre eventos SSE.
        let trozos: Vec<Result<Bytes, std::io::Error>> = sse
            .as_bytes()
            .chunks(13)
            .map(|trozo| Ok(Bytes::copy_from_slice(trozo)))
            .collect();
        return (
            [(CONTENT_TYPE, "text/event-stream")],
            Body::from_stream(tokio_stream::iter(trozos)),
        )
            .into_response();
    }

    axum::Json(json!({
        "id": "msg_e2e",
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
    "<<SIN_DATOS>>".to_string()
}

fn sse_texto(seudonimo: &str) -> String {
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

async fn arrancar_upstream() -> (String, Upstream) {
    let captura = Upstream::default();
    let app = Router::new().fallback(atender).with_state(captura.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), captura)
}

struct Proceso {
    hijo: Child,
    ruta_config: std::path::PathBuf,
    url: String,
}

impl Drop for Proceso {
    fn drop(&mut self) {
        let _ = self.hijo.kill();
        let _ = self.hijo.wait();
        let _ = std::fs::remove_file(&self.ruta_config);
    }
}

async fn arrancar_binario(upstream: &str) -> Proceso {
    let sonda = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let puerto = sonda.local_addr().unwrap().port();
    drop(sonda);

    let ruta_config = std::env::temp_dir().join(format!(
        "anonimizador-e2e-{}-{puerto}.toml",
        std::process::id()
    ));
    let mut fichero = std::fs::File::create(&ruta_config).unwrap();
    write!(
        fichero,
        "[servidor]\npuerto = {puerto}\nupstream = \"{upstream}\"\nproveedor = \"anthropic\"\n"
    )
    .unwrap();
    drop(fichero);

    let hijo = Command::new(env!("CARGO_BIN_EXE_anonimizador"))
        .arg("--config")
        .arg(&ruta_config)
        .stderr(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();

    let url = format!("http://127.0.0.1:{puerto}");
    let cliente = reqwest::Client::new();
    let mut listo = false;
    for _ in 0..100 {
        if cliente.get(format!("{url}/health")).send().await.is_ok() {
            listo = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(listo, "el binario no arrancó a tiempo");

    Proceso {
        hijo,
        ruta_config,
        url,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ida_y_vuelta_completa_contra_el_binario() {
    let (upstream_url, upstream) = arrancar_upstream().await;
    let proceso = arrancar_binario(&upstream_url).await;
    let cliente = reqwest::Client::new();

    // 1. Ida y vuelta sin streaming: texto y argumentos de herramienta.
    let respuesta = cliente
        .post(format!("{}/v1/messages", proceso.url))
        .header("content-type", "application/json")
        .body(
            json!({
                "model": "claude",
                "max_tokens": 64,
                "messages": [{"role": "user", "content": "escribe a maria@example.com"}]
            })
            .to_string(),
        )
        .send()
        .await
        .unwrap();

    assert_eq!(respuesta.status(), StatusCode::OK);
    let cuerpo = respuesta.text().await.unwrap();
    assert!(
        cuerpo.contains("maria@example.com"),
        "el cliente debe recibir el dato real: {cuerpo}"
    );
    assert!(!cuerpo.contains("<<EMAIL"));

    {
        let cuerpos = upstream.cuerpos.lock().await;
        let enviado = &cuerpos[0];
        assert!(
            enviado.contains("<<EMAIL_1>>"),
            "el upstream debe recibir el seudónimo: {enviado}"
        );
        assert!(
            !enviado.contains("maria@example.com"),
            "el upstream no debe recibir el dato real"
        );
    }

    // 2. Streaming: el seudónimo llega partido en trozos de 13 bytes.
    let respuesta = cliente
        .post(format!("{}/v1/messages", proceso.url))
        .header("content-type", "application/json")
        .body(
            json!({
                "model": "claude",
                "max_tokens": 64,
                "stream": true,
                "messages": [{"role": "user", "content": "escribe a maria@example.com"}]
            })
            .to_string(),
        )
        .send()
        .await
        .unwrap();

    assert_eq!(respuesta.status(), StatusCode::OK);
    let cuerpo = respuesta.text().await.unwrap();
    assert!(
        cuerpo.contains("maria@example.com"),
        "el stream restaurado debe contener el dato real: {cuerpo}"
    );
    assert!(!cuerpo.contains("<<EMAIL"));

    // 3. Secreto: se bloquea y no se reenvía nada.
    let antes = upstream.cuerpos.lock().await.len();
    let respuesta = cliente
        .post(format!("{}/v1/messages", proceso.url))
        .header("content-type", "application/json")
        .body(
            json!({
                "model": "claude",
                "max_tokens": 64,
                "messages": [{"role": "user", "content": "api key sk-abcdefghijklmnopqrstuvwx"}]
            })
            .to_string(),
        )
        .send()
        .await
        .unwrap();

    assert_eq!(respuesta.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        upstream.cuerpos.lock().await.len(),
        antes,
        "un secreto bloqueado no debe llegar al upstream"
    );
}
