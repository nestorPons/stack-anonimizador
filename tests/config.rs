use std::path::Path;

use stack_anonimizador::config::{Accion, Config, ModoSeudonimo};

#[test]
fn el_ejemplo_del_repositorio_es_valido() {
    let config = Config::load(Path::new("config.example.toml")).unwrap();
    assert_eq!(config.servidor.puerto, 8787);
    assert_eq!(config.tipos.secreto, Accion::Bloquear);
    assert_eq!(config.seudonimos.modo, ModoSeudonimo::Etiqueta);
}

#[test]
fn claves_por_defecto_si_faltan_secciones() {
    let config: Config = toml::from_str("").unwrap();
    assert_eq!(config.servidor.puerto, 8787);
    assert_eq!(config.sesion.ttl_horas, 8);
    assert_eq!(config.tipos.email, Accion::Seudonimo);
    assert_eq!(config.tipos.empresa, Accion::Pasar);
    config.validate().unwrap();
}

#[test]
fn clave_desconocida_en_tipos_es_error() {
    let resultado: Result<Config, _> =
        toml::from_str("[tipos]\nemail = \"seudonimo\"\nemeil = \"pasar\"\n");
    assert!(resultado.is_err());
}

#[test]
fn accion_invalida_es_error() {
    let resultado: Result<Config, _> = toml::from_str("[tipos]\nemail = \"inventada\"\n");
    assert!(resultado.is_err());
}

#[test]
fn secreto_pasar_es_error_de_arranque() {
    let config: Config = toml::from_str("[tipos]\nsecreto = \"pasar\"\n").unwrap();
    let err = config.validate().unwrap_err().to_string();
    assert!(err.contains("secreto"));
}

#[test]
fn modo_realista_es_valido() {
    let config: Config = toml::from_str("[seudonimos]\nmodo = \"realista\"\n").unwrap();
    config.validate().unwrap();
    assert_eq!(config.seudonimos.modo, ModoSeudonimo::Realista);
}

#[test]
fn upstream_invalido_es_error() {
    let config: Config = toml::from_str("[servidor]\nupstream = \"ftp://ejemplo.com\"\n").unwrap();
    assert!(config.validate().is_err());
}

#[test]
fn tamano_de_body_en_bytes() {
    let config = Config::default();
    assert_eq!(config.max_body_bytes(), 32 * 1024 * 1024);
}
