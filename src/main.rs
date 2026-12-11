use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use stack_anonimizador::config::Config;
use stack_anonimizador::proxy::{build_router, iniciar_barrido, AppState};

const VERSION: &str = include_str!("../VERSION");

#[tokio::main]
async fn main() -> ExitCode {
    if pide_version() {
        println!("anonimizador {}", VERSION.trim());
        return ExitCode::SUCCESS;
    }

    let ruta = match ruta_config() {
        Ok(ruta) => ruta,
        Err(msg) => {
            eprintln!("{msg}");
            eprintln!("uso: anonimizador --config <ruta/config.toml>");
            return ExitCode::from(2);
        }
    };

    let config = match Config::load(&ruta) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("configuración no válida: {err}");
            return ExitCode::FAILURE;
        }
    };

    let state = match AppState::new(config) {
        Ok(state) => Arc::new(state),
        Err(err) => {
            eprintln!("no se pudo inicializar el cliente HTTP: {err}");
            return ExitCode::FAILURE;
        }
    };

    let puerto = state.config.servidor.puerto;
    let proveedor = state.config.servidor.proveedor.as_str();
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], puerto));

    iniciar_barrido(&state);

    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("no se pudo escuchar en 127.0.0.1:{puerto}: {err}");
            return ExitCode::FAILURE;
        }
    };

    eprintln!(
        "anonimizador {} escuchando en http://{addr} (proveedor: {proveedor})",
        VERSION.trim()
    );

    let servicio = axum::serve(listener, build_router(state)).with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    });

    if let Err(err) = servicio.await {
        eprintln!("el servidor terminó con error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn pide_version() -> bool {
    std::env::args()
        .skip(1)
        .any(|arg| arg == "--version" || arg == "-V")
}

fn ruta_config() -> Result<PathBuf, String> {
    let mut ruta = PathBuf::from("config.toml");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if let Some(valor) = arg.strip_prefix("--config=") {
            if valor.is_empty() {
                return Err("--config necesita una ruta".to_string());
            }
            ruta = PathBuf::from(valor);
        } else if arg == "--config" {
            let valor = args
                .next()
                .ok_or_else(|| "--config necesita una ruta".to_string())?;
            ruta = PathBuf::from(valor);
        } else {
            return Err(format!("argumento desconocido: {arg}"));
        }
    }
    Ok(ruta)
}
