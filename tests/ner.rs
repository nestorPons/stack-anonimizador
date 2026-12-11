//! Prueba con el modelo NER real.
//!
//! Necesita `NER_MODEL_DIR` apuntando a una carpeta con `modelo.onnx`,
//! `tokenizer.json` y `config.json` (ver `scripts/descargar-modelo-ner.sh`).
//! Si no está, la prueba se omite.

#![cfg(feature = "ner")]

use std::path::Path;
use std::time::Duration;

use stack_anonimizador::config::Config;
use stack_anonimizador::detect::{detect_all, Detectores, Kind};
use stack_anonimizador::pseudonym::anonimizar;
use stack_anonimizador::session::AlmacenSesiones;

fn config_ner(dir: &str) -> Config {
    let texto = format!(
        r#"
[ner]
activo = true
modelo = "{dir}/modelo.onnx"
tokenizer = "{dir}/tokenizer.json"
configuracion = "{dir}/config.json"
umbral = 0.3
max_tokens = 128
etiquetas = ["PER"]
"#
    );
    let cfg: Config = toml::from_str(&texto).unwrap();
    cfg.validate().unwrap();
    cfg
}

#[test]
fn detecta_y_anonimiza_un_nombre_con_el_modelo_real() {
    let dir = std::env::var("NER_MODEL_DIR").unwrap_or_else(|_| "/tmp/opencode/ner-model".into());
    if !Path::new(&dir).join("modelo.onnx").exists() {
        eprintln!("NER_MODEL_DIR sin modelo; prueba omitida");
        return;
    }

    let cfg = config_ner(&dir);
    let detectores = Detectores::cargar(&cfg).unwrap();

    let texto = "Llama a Maria Lopez y confirma la cita.";
    let spans = detect_all(texto, &cfg, &detectores).unwrap();
    let nombre = spans
        .iter()
        .find(|s| s.kind == Kind::PersonaNombre)
        .expect("debe detectar el nombre");
    assert_eq!(&texto[nombre.start..nombre.end], "Maria Lopez");

    let mut almacen = AlmacenSesiones::new(Duration::from_secs(60));
    let sesion = almacen.obtener_o_crear("prueba");
    let salida = anonimizar(texto, &cfg, &detectores, sesion).unwrap();
    assert!(!salida.contains("Maria Lopez"));
    assert!(salida.contains("<<PERSONA_1>>"));
}

#[test]
fn el_texto_largo_se_procesa_por_ventanas() {
    let dir = std::env::var("NER_MODEL_DIR").unwrap_or_else(|_| "/tmp/opencode/ner-model".into());
    if !Path::new(&dir).join("modelo.onnx").exists() {
        eprintln!("NER_MODEL_DIR sin modelo; prueba omitida");
        return;
    }

    let cfg = config_ner(&dir);
    let detectores = Detectores::cargar(&cfg).unwrap();

    let relleno = "texto neutro sin datos personales. ".repeat(40);
    let texto = format!("{relleno}Al final aparece Maria Lopez.");
    let spans = detect_all(&texto, &cfg, &detectores).unwrap();
    assert!(spans.iter().any(|s| s.kind == Kind::PersonaNombre));
}
